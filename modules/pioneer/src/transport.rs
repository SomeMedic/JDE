//! One pinned SSH transport per connection. All local listeners and PTYs belong to it.
use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
};
use russh::{
    Channel, ChannelMsg, ChannelWriteHalf, client,
    keys::{HashAlg, PrivateKeyWithHashAlg, PublicKeyOrCertificate},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    net::Ipv4Addr,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    net::TcpListener,
    sync::{mpsc, oneshot},
    task::{JoinHandle, JoinSet},
    time::timeout,
};

const CONNECT: Duration = Duration::from_secs(15);
const REQUEST: Duration = Duration::from_secs(8);
const MAX_SHELLS: usize = 8;
const MAX_FORWARDS: usize = 16;

pub type Client = client::Handle<Handler>;
type SessionChannel = Channel<client::Msg>;

pub enum Handler {
    Observe(Option<oneshot::Sender<String>>),
    Pinned(String),
}

impl client::Handler for Handler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let fingerprint = key.public_key().fingerprint(HashAlg::Sha256).to_string();
        match self {
            Self::Observe(sender) => {
                if let Some(sender) = sender.take() {
                    let _ = sender.send(fingerprint);
                }
                // Probing always rejects the connection. Only a subsequent pinned
                // connection can reach authentication, including on first use.
                Ok(false)
            }
            Self::Pinned(expected) => Ok(fingerprint == *expected),
        }
    }
}

fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 255
        && host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_' | b':' | b'%'))
}

fn valid_pin(pin: &str) -> bool {
    pin.strip_prefix("SHA256:").is_some_and(|hash| {
        hash.len() == 43 && STANDARD_NO_PAD.decode(hash).is_ok_and(|b| b.len() == 32)
    })
}

async fn connect(host: &str, port: u16, handler: Handler) -> Result<Client, String> {
    if !valid_host(host) || port == 0 {
        return Err("invalid_connection".into());
    }
    let mut config = client::Config::default();
    config.keepalive_interval = Some(Duration::from_secs(15));
    config.keepalive_max = 3;
    config.nodelay = true;
    config.max_channels = 96;
    timeout(
        CONNECT,
        client::connect(Arc::new(config), (host, port), handler),
    )
    .await
    .map_err(|_| "ssh_connection_timeout")?
    .map_err(|err| match err {
        russh::Error::UnknownKey => "ssh_host_key_changed".into(),
        _ => "ssh_connection_failed".into(),
    })
}

pub async fn probe(host: &str, port: u16) -> Result<String, String> {
    let (tx, mut rx) = oneshot::channel();
    let result = connect(host, port, Handler::Observe(Some(tx))).await;
    rx.try_recv().map_err(|_| {
        result
            .err()
            .unwrap_or_else(|| "ssh_connection_failed".into())
    })
}

pub async fn login(
    host: &str,
    port: u16,
    user: &str,
    pin: &str,
    password: &str,
    key: &str,
) -> Result<Arc<Client>, String> {
    if !valid_pin(pin) {
        return Err("invalid_ssh_host_key".into());
    }
    if user.is_empty()
        || user.len() > 256
        || user.chars().any(char::is_control)
        || (key.is_empty() && password.is_empty())
        || password.len() > 8192
        || key.len() > 128 * 1024
    {
        return Err("invalid_connection".into());
    }
    let mut client = connect(host, port, Handler::Pinned(pin.to_owned())).await?;
    let authenticate = async {
        let auth = if key.is_empty() {
            client.authenticate_password(user, password).await
        } else {
            let phrase = (!password.is_empty()).then_some(password);
            let key = russh::keys::decode_secret_key(key, phrase)
                .map_err(|_| "invalid_ssh_private_key")?;
            // Skip the server extension wait for non-RSA keys. For RSA the
            // library interprets None as SHA-1, so always select SHA-2.
            let hash = if key.algorithm().is_rsa() {
                Some(
                    client
                        .best_supported_rsa_hash()
                        .await
                        .map_err(|_| "ssh_authentication_failed")?
                        .flatten()
                        .unwrap_or(HashAlg::Sha512),
                )
            } else {
                None
            };
            client
                .authenticate_publickey(user, PrivateKeyWithHashAlg::new(Arc::new(key), hash))
                .await
        }
        .map_err(|_| "ssh_authentication_failed")?;
        if !auth.success() {
            return Err("ssh_authentication_failed".to_string());
        }
        Ok(Arc::new(client))
    };
    timeout(CONNECT, authenticate)
        .await
        .map_err(|_| "ssh_connection_timeout")?
}

struct Shell {
    writer: ChannelWriteHalf<client::Msg>,
    reader: JoinHandle<()>,
}

struct Forward {
    description: Value,
    task: JoinHandle<()>,
}

pub struct Live {
    client: Arc<Client>,
    events: mpsc::Sender<Value>,
    shells: BTreeMap<String, Shell>,
    forwards: BTreeMap<String, Forward>,
}

impl Drop for Live {
    fn drop(&mut self) {
        for shell in self.shells.values() {
            shell.reader.abort();
        }
        for forward in self.forwards.values() {
            forward.task.abort();
        }
    }
}

fn id(args: &Value) -> Result<&str, String> {
    args["id"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 96 && !s.chars().any(char::is_control))
        .ok_or_else(|| "invalid_request".into())
}

fn dimensions(args: &Value) -> Result<(u32, u32), String> {
    let dimension = |v: &Value| {
        v.as_u64()
            .filter(|n| (1..=1024).contains(n))
            .map(|n| n as u32)
            .ok_or("invalid_request")
    };
    Ok((dimension(&args["cols"])?, dimension(&args["rows"])?))
}

fn port(value: &Value) -> Result<u16, String> {
    value
        .as_u64()
        .and_then(|v| u16::try_from(v).ok())
        .ok_or_else(|| "invalid_request".into())
}

impl Live {
    pub fn new(client: Arc<Client>, events: mpsc::Sender<Value>) -> Self {
        Self {
            client,
            events,
            shells: BTreeMap::new(),
            forwards: BTreeMap::new(),
        }
    }

    pub async fn run(&mut self, op: &str, args: &Value) -> Result<Value, String> {
        if self.client.is_closed() {
            return Err("ssh_disconnected".into());
        }
        self.shells.retain(|_, s| !s.reader.is_finished());
        self.forwards.retain(|_, f| !f.task.is_finished());
        match op {
            "shell_open" => {
                let id = id(args)?;
                let (cols, rows) = dimensions(args)?;
                if self.shells.contains_key(id) || self.shells.len() >= MAX_SHELLS {
                    return Err("limit_exceeded".into());
                }
                let channel = open_shell(
                    &self.client,
                    cols,
                    rows,
                    args["cwd"].as_str().unwrap_or_default(),
                )
                .await?;
                let (reader, writer) = channel.split();
                let reader = tokio::spawn(relay_output(reader, self.events.clone(), id.to_owned()));
                self.shells.insert(id.to_owned(), Shell { writer, reader });
                Ok(json!({"id":id}))
            }
            "shell_input" | "shell_resize" => {
                let id = id(args)?;
                let shell = self.shells.get(id).ok_or("shell_missing")?;
                let result = if op == "shell_input" {
                    let data = args["data"]
                        .as_str()
                        .filter(|d| d.len() <= 96 * 1024)
                        .ok_or("invalid_request")?;
                    let bytes = STANDARD.decode(data).map_err(|_| "invalid_request")?;
                    timeout(REQUEST, shell.writer.data_bytes(bytes)).await
                } else {
                    let (cols, rows) = dimensions(args)?;
                    timeout(REQUEST, shell.writer.window_change(cols, rows, 0, 0)).await
                };
                result
                    .map_err(|_| "shell_failed")?
                    .map_err(|_| "shell_failed")?;
                Ok(Value::Null)
            }
            "shell_close" => {
                if let Some(shell) = self.shells.remove(id(args)?) {
                    shell.reader.abort();
                    let _ = timeout(Duration::from_secs(1), shell.writer.close()).await;
                }
                Ok(Value::Null)
            }
            "forward_start" => {
                let id = id(args)?;
                if self.forwards.len() >= MAX_FORWARDS || self.forwards.contains_key(id) {
                    return Err("limit_exceeded".into());
                }
                let host = args["host"]
                    .as_str()
                    .filter(|s| valid_host(s))
                    .ok_or("invalid_request")?;
                let target = port(&args["port"])?;
                if target == 0 {
                    return Err("invalid_request".into());
                }
                let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port(&args["localPort"])?))
                    .await
                    .map_err(|_| "forward_failed")?;
                let local = listener.local_addr().map_err(|_| "forward_failed")?.port();
                let description = json!({"id":id,"host":host,"port":target,"localPort":local});
                let task = tokio::spawn(forward(
                    self.client.clone(),
                    listener,
                    host.to_owned(),
                    target,
                ));
                self.forwards.insert(
                    id.to_owned(),
                    Forward {
                        description: description.clone(),
                        task,
                    },
                );
                Ok(description)
            }
            "forward_stop" => {
                let task = self
                    .forwards
                    .remove(id(args)?)
                    .ok_or("forward_missing")?
                    .task;
                task.abort();
                let _ = task.await;
                Ok(Value::Null)
            }
            "forwards" => Ok(Value::Array(
                self.forwards
                    .values()
                    .map(|f| f.description.clone())
                    .collect(),
            )),
            _ => Err("invalid_request".into()),
        }
    }
}

// A separate task per accepted connection prevents one slow destination from
// holding up the listener. Dropping this JoinSet cancels every active relay.
async fn forward(client: Arc<Client>, listener: TcpListener, host: String, port: u16) {
    let mut sockets = JoinSet::new();
    while !client.is_closed() {
        tokio::select! {
            _ = sockets.join_next(), if !sockets.is_empty() => {},
            _ = tokio::time::sleep(Duration::from_secs(1)) => {},
            incoming = listener.accept(), if sockets.len() < 8 => {
                let Ok((mut socket, peer)) = incoming else { break };
                let client = client.clone();
                let host = host.clone();
                sockets.spawn(async move {
                    let open = client.channel_open_direct_tcpip(host, u32::from(port), "127.0.0.1", u32::from(peer.port()));
                    if let Ok(Ok(channel)) = timeout(REQUEST, open).await {
                        let mut stream = channel.into_stream();
                        let _ = tokio::io::copy_bidirectional(&mut stream, &mut socket).await;
                    }
                });
            }
        }
    }
}

fn shell_command(path: &str) -> Result<String, String> {
    if !path.starts_with('/') || path.chars().any(char::is_control) || path.len() > 4096 {
        return Err("invalid_request".into());
    }
    let path = path.replace('\'', "'\\''");
    Ok(format!("cd '{path}' && exec \"$SHELL\" -i"))
}

async fn accepted(channel: &mut SessionChannel) -> Result<(), String> {
    while let Some(msg) = channel.wait().await {
        match msg {
            ChannelMsg::Success => return Ok(()),
            ChannelMsg::WindowAdjusted { .. } | ChannelMsg::XonXoff { .. } => continue,
            _ => break,
        }
    }
    Err("shell_failed".into())
}

async fn open_shell(
    client: &Client,
    cols: u32,
    rows: u32,
    cwd: &str,
) -> Result<SessionChannel, String> {
    let mut channel = timeout(REQUEST, client.channel_open_session())
        .await
        .map_err(|_| "shell_failed")?
        .map_err(|_| "shell_failed")?;
    let start = timeout(REQUEST, async {
        channel
            .request_pty(true, "xterm-256color", cols, rows, 0, 0, &[])
            .await
            .map_err(|_| "shell_failed")?;
        accepted(&mut channel).await?;
        if cwd.is_empty() {
            channel.request_shell(true).await
        } else {
            channel.exec(true, shell_command(cwd)?).await
        }
        .map_err(|_| "shell_failed")?;
        accepted(&mut channel).await
    })
    .await
    .unwrap_or_else(|_| Err("shell_failed".into()));
    if let Err(error) = start {
        let _ = timeout(Duration::from_secs(1), channel.close()).await;
        return Err(error);
    }
    Ok(channel)
}

async fn relay_output(mut reader: russh::ChannelReadHalf, events: mpsc::Sender<Value>, id: String) {
    while let Some(msg) = reader.wait().await {
        match msg {
            ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. } => {
                for part in data.chunks(32 * 1024) {
                    let event = json!({"kind":"output","id":id,"data":STANDARD.encode(part)});
                    if events.send(event).await.is_err() {
                        return;
                    }
                }
            }
            ChannelMsg::Eof | ChannelMsg::Close => break,
            _ => {}
        }
    }
    let _ = events.send(json!({"kind":"exit","id":id})).await;
}

// The command never contains user input. Avoid sourcing os-release, starting
// monitoring daemons, probing unrelated mounts or enumerating process names.
const METRICS: &str = r#"
export LC_ALL=C
printf 'hostname=%s\n' "$(uname -n)"
printf 'disk=%s\n' "$(df -Pk / | awk 'NR==2 {gsub(/%/,"",$5); print $5}')"
case "$(uname -s)" in
  Linux)
    os=$(sed -n 's/^PRETTY_NAME=//p' /etc/os-release 2>/dev/null | head -n 1 | tr -d '"')
    printf 'os=%s\n' "${os:-Linux}"
    awk '{print "uptime=" int($1)}' /proc/uptime
    awk 'NR==1 && $1=="cpu" {printf "total=%.0f\nidle=%.0f\n",$2+$3+$4+$5+$6+$7+$8+$9,$5+$6}' /proc/stat
    awk '/^MemTotal:/ {t=$2} /^MemAvailable:/ {a=$2} END {if(t && a!="") printf "ram=%.0f\nused=%.0f\n",t*1024,(t-a)*1024}' /proc/meminfo
    awk 'NR>2 && $1!="lo:" {sum+=$2+$10} END {if(NR>=3) printf "network=%.0f\n",sum}' /proc/net/dev
    ;;
  Darwin)
    printf 'os=macOS %s\n' "$(sw_vers -productVersion)"
    sysctl -n kern.boottime | awk -v now="$(date +%s)" '{print "uptime=" now-$4}'
    top -l 1 -n 0 | awk '/^CPU usage:/ {gsub(/%/,"",$7); if($7!="") print "cpu=" 100-$7}'
    vm_stat | awk -v t="$(sysctl -n hw.memsize)" 'NR==1 {p=$8} /^Pages (free|inactive|speculative):/ {a+=$3} END {if(p>0 && t>0) printf "ram=%.0f\nused=%.0f\n",t,t-a*p}'
    netstat -ibn | awk '$3 ~ /^<Link/ && $1 !~ /^lo/ {sum+=$7+$10;n++} END {if(n) printf "network=%.0f\n",sum}'
    ;;
  *) printf 'os=%s\n' "$(uname -sr)" ;;
esac
"#;

async fn read_stats(client: &Client) -> Result<(String, u64), String> {
    let start = Instant::now();
    let mut channel = timeout(REQUEST, client.channel_open_session())
        .await
        .map_err(|_| "stats_unavailable")?
        .map_err(|_| "stats_unavailable")?;
    let latency = start.elapsed().as_millis() as u64;
    let read = timeout(REQUEST, async {
        channel
            .exec(true, "sh -s")
            .await
            .map_err(|_| "stats_unavailable")?;
        accepted(&mut channel)
            .await
            .map_err(|_| "stats_unavailable")?;
        channel
            .data(METRICS.as_bytes())
            .await
            .map_err(|_| "stats_unavailable")?;
        channel.eof().await.map_err(|_| "stats_unavailable")?;
        let mut data = Vec::new();
        while let Some(msg) = channel.wait().await {
            match msg {
                ChannelMsg::Data { data: chunk } => {
                    if data.len() + chunk.len() > 8192 {
                        return Err("limit_exceeded".into());
                    }
                    data.extend_from_slice(&chunk);
                }
                ChannelMsg::Failure | ChannelMsg::ExitSignal { .. } => {
                    return Err("stats_unavailable".into());
                }
                ChannelMsg::Close | ChannelMsg::Eof => break,
                _ => {}
            }
        }
        Ok((String::from_utf8_lossy(&data).into_owned(), latency))
    })
    .await
    .unwrap_or_else(|_| Err("stats_unavailable".into()));
    let _ = timeout(Duration::from_secs(1), channel.close()).await;
    read
}

#[derive(Default)]
pub struct Samples {
    cpu: Option<(u64, u64)>,
    network: Option<(Instant, u64)>,
}

impl Samples {
    pub async fn sample(&mut self, client: &Client) -> Result<Value, String> {
        let (report, latency) = read_stats(client).await?;
        self.parse(&report, latency, Instant::now())
    }

    fn parse(&mut self, text: &str, latency: u64, at: Instant) -> Result<Value, String> {
        let fields: BTreeMap<_, _> = text
            .lines()
            .filter_map(|line| line.split_once('='))
            .collect();
        let number = |name: &str| fields.get(name).and_then(|s| s.parse::<u64>().ok());
        let label = |name: &str| {
            fields
                .get(name)
                .filter(|s| s.len() <= 256 && !s.chars().any(char::is_control))
                .copied()
                .unwrap_or_default()
        };
        if label("os").is_empty() && label("hostname").is_empty() {
            return Err("stats_unavailable".into());
        }
        let cpu = if let (Some(total), Some(idle)) = (number("total"), number("idle")) {
            self.cpu.replace((total, idle)).and_then(|(old, old_idle)| {
                let ticks = total.checked_sub(old)?;
                let rest = idle.checked_sub(old_idle)?;
                percent(ticks.checked_sub(rest)?, ticks)
            })
        } else {
            fields
                .get("cpu")
                .and_then(|s| s.parse::<f64>().ok())
                .filter(|n| (0.0..=100.0).contains(n))
        };
        let network = number("network").and_then(|bytes| {
            let (last, before) = self.network.replace((at, bytes))?;
            let elapsed = at.checked_duration_since(last)?.as_secs_f64();
            let transferred = bytes.checked_sub(before)?;
            (elapsed > 0.0).then(|| (transferred as f64 / elapsed).round())
        });
        let memory = number("used")
            .zip(number("ram"))
            .and_then(|(used, total)| percent(used, total));
        let uptime = number("uptime")
            .map(|s| format!("{}d {:02}:{:02}", s / 86400, s / 3600 % 24, s / 60 % 60))
            .unwrap_or_default();
        Ok(json!({
            "os":label("os"), "hostname":label("hostname"), "latency":latency, "uptime":uptime,
            "cpu":cpu, "memory":memory, "memoryUsed":number("used"), "memoryTotal":number("ram"),
            "network":network, "disk":number("disk").filter(|n| *n<=100)
        }))
    }
}

fn percent(part: u64, total: u64) -> Option<f64> {
    (total > 0 && part <= total).then(|| (1000.0 * part as f64 / total as f64).round() / 10.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_pin_is_exact_and_required_before_login() {
        let hash = STANDARD_NO_PAD.encode([42u8; 32]);
        assert!(valid_pin(&format!("SHA256:{hash}")));
        assert!(!valid_pin(&format!("SHA256:{hash}=")));
        assert!(!valid_pin(&hash));
        assert!(!valid_pin("SHA256:"));
        assert!(!valid_pin(
            "SHA256:!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!"
        ));
    }

    #[tokio::test]
    async fn invalid_login_does_not_dial() {
        assert_eq!(
            login("localhost", 22, "user", "", "password", "")
                .await
                .err()
                .as_deref(),
            Some("invalid_ssh_host_key")
        );
        assert_eq!(
            probe("", 22).await.err().as_deref(),
            Some("invalid_connection")
        );
    }

    #[test]
    fn only_absolute_quoted_directories_enter_the_pty() {
        assert_eq!(
            shell_command("/home/a'b; $x").unwrap(),
            "cd '/home/a'\\''b; $x' && exec \"$SHELL\" -i"
        );
        assert!(shell_command("relative").is_err());
        assert!(shell_command("/home/x\ny").is_err());
        assert!(shell_command("/\0").is_err());
    }

    #[test]
    fn inputs_are_bounded() {
        assert_eq!(dimensions(&json!({"cols":80,"rows":24})).unwrap(), (80, 24));
        for n in [json!(0), json!(-1), json!(1025), json!(1.5), Value::Null] {
            assert!(dimensions(&json!({"cols":n,"rows":24})).is_err());
        }
        assert!(id(&json!({"id":"x".repeat(97)})).is_err());
        assert!(!valid_host("ssh://host"));
        assert!(valid_host("::1"));
        assert!(port(&json!(65536)).is_err());
        assert!(port(&json!(-1)).is_err());
        assert_eq!(port(&json!(0)).unwrap(), 0);
    }

    #[test]
    fn usage_uses_real_deltas_and_discards_resets() {
        let mut samples = Samples::default();
        let now = Instant::now();
        let first = samples
            .parse(
                "os=Linux\ntotal=10\nidle=5\nnetwork=50\nram=100\nused=20\ndisk=120",
                8,
                now,
            )
            .unwrap();
        assert!(first["cpu"].is_null() && first["network"].is_null() && first["disk"].is_null());
        assert_eq!(first["memory"], 20.0);
        let next = samples
            .parse(
                "os=Linux\ntotal=110\nidle=85\nnetwork=1050",
                9,
                now + Duration::from_secs(2),
            )
            .unwrap();
        assert_eq!(next["cpu"], 20.0);
        assert_eq!(next["network"], 500.0);
        let reset = samples
            .parse(
                "os=Linux\ntotal=12\nidle=1\nnetwork=0",
                9,
                now + Duration::from_secs(3),
            )
            .unwrap();
        assert!(reset["cpu"].is_null() && reset["network"].is_null());
        assert!(samples.parse("motd", 0, now).is_err());
    }
}
