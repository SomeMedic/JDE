//! Buran uses an explicitly shared, live SSH session. No shell, Docker socket,
//! connection token or credentials are exposed to the other module.
use crate::{Reply, Request, Sender, response, transport::Client};
use russh::ChannelMsg;
use serde_json::{Value, json};
use std::{collections::HashSet, time::Duration};
use tokio::{
    sync::{mpsc, watch},
    time::timeout,
};

const EXPIRED: &str = "docker_expired";
const FAILED: &str = "docker_failed";
const INVALID: &str = "invalid_request";
const LIMIT: &str = "limit_exceeded";
const LIST: &str = "ps --all --no-trunc --format '[{{json .ID}},{{json .Names}},{{json .Image}},{{json .State}},{{json .Status}}]'";
const MAX_BYTES: usize = 160 * 1024;
const MAX_ROWS: usize = 512;

pub struct Share {
    active: watch::Sender<String>,
    tx: mpsc::Sender<Request>,
    last: u64,
}

pub struct Worker {
    active: watch::Receiver<String>,
    rx: mpsc::Receiver<Request>,
}

pub fn channel() -> (Share, Worker) {
    let (active, changes) = watch::channel(String::new());
    let (tx, rx) = mpsc::channel(1);
    (
        Share {
            active,
            tx,
            last: 0,
        },
        Worker {
            active: changes,
            rx,
        },
    )
}

fn hex(text: &str, len: usize) -> bool {
    text.len() == len && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

impl Share {
    pub fn dispatch(&mut self, req: Request) -> Result<Option<Value>, String> {
        let grant = req.args["grant"]
            .as_str()
            .filter(|s| hex(s, 32))
            .ok_or(INVALID)?;
        if req.op == "docker_share" {
            if !self.active.borrow().is_empty() {
                return Err("session_busy".into());
            }
            self.active.send(grant.to_owned()).map_err(|_| EXPIRED)?;
            self.last = 0;
            return Ok(Some(Value::Null));
        }
        if grant != self.active.borrow().as_str() {
            return Err(EXPIRED.into());
        }
        if req.op == "docker_revoke" {
            self.active.send(String::new()).map_err(|_| EXPIRED)?;
            return Ok(Some(Value::Null));
        }
        let seq = req.args["id"]
            .as_u64()
            .filter(|id| *id > self.last)
            .ok_or(INVALID)?;
        // A dropped reply must not cause a second mutation.
        self.last = seq;
        self.tx.try_send(req).map_err(|e| match e {
            mpsc::error::TrySendError::Full(_) => "session_busy",
            mpsc::error::TrySendError::Closed(_) => EXPIRED,
        })?;
        Ok(None)
    }
}

impl Worker {
    pub async fn run(mut self, client: &Client, out: &Sender) {
        let mut listed = HashSet::new();
        while let Some(req) = self.rx.recv().await {
            let valid = {
                let grant = self.active.borrow_and_update();
                if grant.has_changed() {
                    listed.clear();
                }
                req.args["grant"] == grant.as_str()
            };
            let result = if valid {
                execute(client, &mut self.active, &req.args, &mut listed).await
            } else {
                Err(EXPIRED.into())
            };
            if out.send(response(&req.id, result)).await.is_err() {
                break;
            }
        }
    }
}

// Pin the remote Unix socket even if the SSH account has a different default
// Docker context. Only an exact, previously listed container ID reaches exec.
fn command(op: &str, id: &str, listed: &HashSet<String>) -> Result<String, String> {
    let args = match op {
        "list" if id.is_empty() => LIST.to_owned(),
        "logs" | "start" | "stop" | "restart" | "pause" | "unpause"
            if hex(id, 64) && listed.contains(id) =>
        {
            if op == "logs" {
                format!("logs --tail 100 {id}")
            } else {
                format!("{op} {id}")
            }
        }
        _ => return Err(INVALID.into()),
    };
    Ok(format!("docker --host unix:///var/run/docker.sock {args}"))
}

async fn execute(
    client: &Client,
    active: &mut watch::Receiver<String>,
    args: &Value,
    listed: &mut HashSet<String>,
) -> Reply {
    let op = args["op"].as_str().ok_or(INVALID)?;
    let cmd = command(op, args["container"].as_str().ok_or(INVALID)?, listed)?;
    if op == "list" {
        listed.clear();
    }
    let mut channel = timeout(Duration::from_secs(5), client.channel_open_session())
        .await
        .map_err(|_| "docker_timeout")?
        .map_err(|_| FAILED)?;
    let task = async {
        channel.exec(true, cmd).await.map_err(|_| FAILED)?;
        channel.eof().await.map_err(|_| FAILED)?;
        let mut bytes = Vec::new();
        let mut status = None;
        while let Some(msg) = channel.wait().await {
            match msg {
                ChannelMsg::ExitStatus { exit_status } => status = Some(exit_status),
                ChannelMsg::ExtendedData { .. } if op != "logs" => {}
                ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. } => {
                    if data.len() + bytes.len() > MAX_BYTES {
                        return Err(LIMIT.to_owned());
                    }
                    bytes.extend_from_slice(&data);
                }
                ChannelMsg::ExitSignal { .. } | ChannelMsg::Failure => return Err(FAILED.into()),
                ChannelMsg::Close => break,
                // OpenSSH may send exit-status after EOF.
                _ => {}
            }
        }
        match status {
            Some(0) => decode(op, &bytes, listed),
            Some(127) => Err("docker_missing".into()),
            _ => Err(FAILED.into()),
        }
    };
    let result = tokio::select! {
        biased;
        _ = active.changed() => Err(EXPIRED.into()),
        result = timeout(Duration::from_secs(20), task) =>
            result.unwrap_or_else(|_| Err("docker_timeout".into())),
    };
    if result.as_ref().is_err_and(|e| e == EXPIRED) {
        listed.clear();
    }
    let _ = timeout(Duration::from_secs(1), channel.close()).await;
    result
}

fn decode(op: &str, bytes: &[u8], listed: &mut HashSet<String>) -> Reply {
    if op == "logs" {
        let logs = String::from_utf8_lossy(bytes);
        let result = json!({"logs": logs});
        if result.to_string().len() > 200 * 1024 {
            return Err(LIMIT.into());
        }
        return Ok(result);
    }
    if op != "list" {
        return Ok(json!({}));
    }
    let mut rows = Vec::new();
    let mut ids = HashSet::new();
    for line in std::str::from_utf8(bytes).map_err(|_| FAILED)?.lines() {
        let [id, name, image, state, status]: [String; 5] =
            serde_json::from_str(line).map_err(|_| FAILED)?;
        if !hex(&id, 64)
            || !ids.insert(id.clone())
            || [&name, &image, &state, &status]
                .iter()
                .any(|s| s.len() > 512 || s.chars().any(char::is_control))
        {
            return Err(FAILED.into());
        }
        if rows.len() >= MAX_ROWS {
            return Err(LIMIT.into());
        }
        rows.push(json!({"id":id, "name":name, "image":image, "state":state, "status":status}));
    }
    *listed = ids;
    Ok(json!({"containers":rows}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{env, fs, path::Path};

    fn request(op: &str, grant: &str, seq: u64) -> Request {
        Request {
            id: "local".into(),
            op: op.into(),
            args: json!({"grant":grant,"id":seq,"op":"list","container":""}),
        }
    }

    #[tokio::test]
    async fn revoked_grants_and_duplicate_mutations_are_rejected() {
        let (mut share, mut worker) = channel();
        let token = "b".repeat(32);
        assert!(share.dispatch(request("docker", &token, 1)).is_err());
        assert!(share.dispatch(request("docker_share", "", 0)).is_err());
        share.dispatch(request("docker_share", &token, 0)).unwrap();
        assert!(
            share
                .dispatch(request("docker", &"c".repeat(32), 1))
                .is_err()
        );
        share.dispatch(request("docker", &token, 1)).unwrap();
        let queued = worker.rx.recv().await.unwrap();
        assert!(share.dispatch(request("docker", &token, 1)).is_err());
        share.dispatch(request("docker_revoke", &token, 0)).unwrap();
        assert_ne!(queued.args["grant"], worker.active.borrow().as_str());
        assert!(share.dispatch(request("docker", &token, 2)).is_err());
        share
            .dispatch(request("docker_share", &"d".repeat(32), 0))
            .unwrap();
        assert!(share.dispatch(request("docker_revoke", &token, 0)).is_err());
    }

    #[test]
    fn restrict_remote_commands_and_results() {
        let id = "a".repeat(64);
        let mut listed = HashSet::new();
        assert!(command("stop", &id, &listed).is_err());
        let row = json!([id, "gateway", "web:1", "running", "Up 1m"]).to_string();
        let list = decode("list", row.as_bytes(), &mut listed).unwrap();
        assert_eq!(list["containers"][0]["id"], id);
        for op in ["start", "stop", "restart", "pause", "unpause", "logs"] {
            let cmd = command(op, &id, &listed).unwrap();
            assert!(cmd.starts_with("docker --host unix:///var/run/docker.sock "));
            assert!(cmd.ends_with(&id));
        }
        for (op, cid) in [
            ("rm", &*id),
            ("stop;date", &*id),
            ("list", &*id),
            ("stop", ""),
            ("logs", "--all"),
            ("logs", "abc"),
        ] {
            assert!(command(op, cid, &listed).is_err());
        }
        for bad in [
            "missing",
            "[]",
            &format!("{row}\n{row}"),
            &json!(["abcdef", "gateway", "test", "running", "ok"]).to_string(),
        ] {
            assert!(decode("list", bad.as_bytes(), &mut listed).is_err());
        }
        assert!(decode("logs", &[0; 40 * 1024], &mut listed).is_err());
        assert!(decode("list", &[], &mut listed).is_ok());
        assert!(listed.is_empty());
    }

    #[tokio::test]
    #[ignore = "requires a disposable sshd from tests/isolated.py"]
    async fn remote_docker_over_pinned_ssh() {
        let dir = env::var("PIONEER_FIXTURE").expect("run through tests/isolated.py");
        let root = Path::new(&dir);
        assert!(
            root.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("jde-pioneer-")
        );
        let client = crate::transport::login(
            "127.0.0.1",
            env::var("PIONEER_FIXTURE_PORT").unwrap().parse().unwrap(),
            &env::var("PIONEER_FIXTURE_USER").unwrap(),
            &env::var("PIONEER_FIXTURE_PIN").unwrap(),
            "",
            &fs::read_to_string(root.join("client")).unwrap(),
        )
        .await
        .unwrap();
        let (mut share, worker) = channel();
        let (out, mut replies) = mpsc::channel(1);
        let job = tokio::spawn(async move { worker.run(&client, &out).await });
        let token = "e".repeat(32);
        share.dispatch(request("docker_share", &token, 0)).unwrap();
        let cid = "a".repeat(64);
        for (n, op) in ["list", "logs", "pause", "restart"].iter().enumerate() {
            let mut req = request("docker", &token, (n + 1) as u64);
            req.args["op"] = json!(op);
            if *op != "list" {
                req.args["container"] = json!(cid);
            }
            share.dispatch(req).unwrap();
            let reply = timeout(Duration::from_secs(8), replies.recv())
                .await
                .unwrap()
                .unwrap();
            assert_eq!(reply["ok"], *op != "restart", "{reply}");
            match *op {
                "list" => assert_eq!(reply["result"]["containers"][0]["id"], cid),
                "logs" => {
                    let logs = reply["result"]["logs"].as_str().unwrap();
                    assert!(logs.contains("hello") && logs.contains("warning"));
                }
                "restart" => assert_eq!(reply["error"], FAILED),
                _ => {}
            }
        }
        drop(share);
        job.await.unwrap();
    }
}
