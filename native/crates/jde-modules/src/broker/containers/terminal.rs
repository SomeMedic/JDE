//! Docker Engine exec on a host-approved Unix socket. An invocation owns its PTYs.
//! The module gets an opaque handle, never a raw Engine endpoint or exec ID.
use crate::broker::{INVALID, LIMIT, Reply};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

const MAX_SHELLS: usize = 8;
const MAX_DATA: usize = 32 * 1024;
const MAX_QUEUED: usize = 4 * MAX_DATA;
const MAX_HEADER: u64 = 16 * 1024;
const MAX_BODY: usize = 4096;
const TIMEOUT: Duration = Duration::from_secs(4);
const FAILED: &str = "shell_failed";
const MISSING: &str = "shell_missing";

#[derive(Default)]
pub(crate) struct Terminals {
    sessions: BTreeMap<String, Pty>,
}

struct Pty {
    socket: PathBuf,
    exec: String,
    stream: BufReader<UnixStream>,
    pending: VecDeque<u8>,
}

impl Drop for Pty {
    fn drop(&mut self) {
        let _ = self.stream.get_ref().shutdown(Shutdown::Both);
    }
}

impl Pty {
    // A large paste can fill the kernel send buffer. Preserve byte order and let
    // the next poll drain it instead of blocking other operations on this broker.
    fn flush_input(&mut self) -> io::Result<()> {
        while !self.pending.is_empty() {
            match self.stream.get_mut().write(self.pending.as_slices().0) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(n) => {
                    self.pending.drain(..n);
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
}

impl Terminals {
    pub(crate) fn handle(&mut self, socket: &Path, op: &str, args: &Value) -> Reply<Value> {
        if op == "shell_open" {
            return self.open(socket, args);
        }
        let id = args["session"].as_str().ok_or(INVALID)?;
        let pty = self
            .sessions
            .get_mut(id)
            .filter(|p| p.socket == socket)
            .ok_or(MISSING)?;
        match op {
            "shell_read" => {
                let write_failed = pty.flush_input().is_err();
                let mut bytes = [0; MAX_DATA];
                // Always drain the buffered prompt/final output, even after stdin closes.
                match pty.stream.read(&mut bytes) {
                    Ok(n) if n > 0 => {
                        return Ok(json!({
                            "data": STANDARD.encode(&bytes[..n]), "closed": false
                        }));
                    }
                    Err(e)
                        if !write_failed
                            && matches!(
                                e.kind(),
                                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                            ) =>
                    {
                        return Ok(json!({"data": "", "closed": false}));
                    }
                    _ => {}
                }
                self.sessions.remove(id);
                return Ok(json!({"data": "", "closed": true}));
            }
            "shell_input" => {
                let encoded = args["data"].as_str().ok_or(INVALID)?;
                if encoded.len() > MAX_DATA.div_ceil(3) * 4 {
                    return Err(LIMIT.into());
                }
                let bytes = STANDARD.decode(encoded).map_err(|_| INVALID)?;
                if bytes.len() > MAX_DATA || pty.pending.len() + bytes.len() > MAX_QUEUED {
                    return Err(LIMIT.into());
                }
                pty.pending.extend(bytes);
                if pty.flush_input().is_err() {
                    self.sessions.remove(id);
                    return Err(FAILED.into());
                }
            }
            "shell_resize" => {
                let [rows, cols] = size(args)?;
                let path = format!("/exec/{}/resize?h={rows}&w={cols}", pty.exec);
                post(socket, &path, None, false)?;
            }
            "shell_close" => {
                self.sessions.remove(id);
            }
            _ => return Err(INVALID.into()),
        }
        Ok(Value::Null)
    }

    fn open(&mut self, socket: &Path, args: &Value) -> Reply<Value> {
        if self.sessions.len() >= MAX_SHELLS {
            return Err(LIMIT.into());
        }
        let id = engine_id(&args["id"]).ok_or(INVALID)?;
        let shell = match args.get("shell") {
            None => "/bin/sh",
            Some(v) => v.as_str().ok_or(INVALID)?,
        };
        if !matches!(
            shell,
            "/bin/sh" | "/bin/bash" | "/bin/ash" | "/bin/zsh" | "/bin/dash"
        ) {
            return Err(INVALID.into());
        }
        let dimensions = size(args)?;
        let mut random = [0; 16];
        getrandom::fill(&mut random).map_err(|_| FAILED)?;
        let session = format!("{:032x}", u128::from_be_bytes(random));
        let create = json!({
            "Cmd": [shell], "Env": ["TERM=xterm-256color"],
            "AttachStdin": true, "AttachStdout": true, "AttachStderr": true,
            "Tty": true, "ConsoleSize": dimensions, "Privileged": false,
        });
        let created = post(
            socket,
            &format!("/containers/{id}/exec"),
            Some(create),
            false,
        )?;
        let exec = created.exec_id()?;
        let start = json!({"Tty": true, "Detach": false, "ConsoleSize": dimensions});
        let stream = post(socket, &format!("/exec/{exec}/start"), Some(start), true)?.stream;
        stream.get_ref().set_nonblocking(true).map_err(|_| FAILED)?;
        self.sessions.insert(
            session.clone(),
            Pty {
                socket: socket.to_owned(),
                exec,
                stream,
                pending: VecDeque::new(),
            },
        );
        Ok(json!({"session": session}))
    }
}

fn engine_id(value: &Value) -> Option<&str> {
    value
        .as_str()
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn size(args: &Value) -> Reply<[u64; 2]> {
    let dimension = |key: &str| {
        args[key]
            .as_u64()
            .filter(|n| (1..=1024).contains(n))
            .ok_or(INVALID)
    };
    Ok([dimension("rows")?, dimension("cols")?])
}

struct Response {
    stream: BufReader<UnixStream>,
    length: Option<usize>,
}

impl Response {
    fn exec_id(mut self) -> Reply<String> {
        let mut bytes = Vec::new();
        match self.length {
            Some(n) if n > MAX_BODY => return Err(FAILED.into()),
            Some(n) => {
                bytes.resize(n, 0);
                self.stream.read_exact(&mut bytes).map_err(|_| FAILED)?;
            }
            None => {
                self.stream
                    .take(MAX_BODY as u64 + 1)
                    .read_to_end(&mut bytes)
                    .map_err(|_| FAILED)?;
                if bytes.len() > MAX_BODY {
                    return Err(FAILED.into());
                }
            }
        }
        let body: Value = serde_json::from_slice(&bytes).map_err(|_| FAILED)?;
        Ok(engine_id(&body["Id"]).ok_or(FAILED)?.to_owned())
    }
}

// Only the three fixed exec routes above reach this function. Moby returns a
// small JSON object on create and switches to an unframed duplex stream on start.
fn post(socket: &Path, path: &str, body: Option<Value>, upgrade: bool) -> Reply<Response> {
    let mut stream = UnixStream::connect(socket).map_err(|_| "engine_unavailable")?;
    stream.set_read_timeout(Some(TIMEOUT)).map_err(|_| FAILED)?;
    stream
        .set_write_timeout(Some(TIMEOUT))
        .map_err(|_| FAILED)?;
    let connection = if upgrade {
        "Upgrade\r\nUpgrade: tcp"
    } else {
        "close"
    };
    let body = body.map(|json| json.to_string()).unwrap_or_default();
    let request = format!(
        "POST /v1.44{path} HTTP/1.1\r\nHost: localhost\r\nConnection: {connection}\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).map_err(|_| FAILED)?;
    response(stream, upgrade)
}

fn response(stream: UnixStream, upgrade: bool) -> Reply<Response> {
    // Keep the BufReader after switching protocols. The first terminal bytes
    // can arrive in the same read as the HTTP status line and headers.
    let mut stream = BufReader::new(stream);
    let mut header = stream.by_ref().take(MAX_HEADER);
    let mut line = String::new();
    header.read_line(&mut line).map_err(|_| FAILED)?;
    let mut parts = line.split_ascii_whitespace();
    if !matches!(parts.next(), Some("HTTP/1.0" | "HTTP/1.1")) {
        return Err(FAILED.into());
    }
    let status: u16 = parts.next().ok_or(FAILED)?.parse().map_err(|_| FAILED)?;
    let mut tcp = false;
    let mut raw = false;
    let mut length = None;
    loop {
        line.clear();
        header.read_line(&mut line).map_err(|_| FAILED)?;
        if line == "\r\n" {
            break;
        }
        let (name, value) = line.split_once(':').ok_or(FAILED)?;
        let value = value.trim();
        if name.eq_ignore_ascii_case("Upgrade") {
            tcp = value.eq_ignore_ascii_case("tcp");
        } else if name.eq_ignore_ascii_case("Content-Type") {
            raw = value.eq_ignore_ascii_case("application/vnd.docker.raw-stream");
        } else if name.eq_ignore_ascii_case("Content-Length") {
            if length.is_some() {
                return Err(FAILED.into());
            }
            length = Some(value.parse().map_err(|_| FAILED)?);
        } else if name.eq_ignore_ascii_case("Transfer-Encoding") {
            // Never forward HTTP framing or an HTTP error body as a terminal.
            return Err(FAILED.into());
        }
    }
    let accepted = if upgrade {
        (status == 101 && tcp) || (status == 200 && raw)
    } else {
        matches!(status, 200 | 201 | 204)
    };
    if !accepted {
        return Err(FAILED.into());
    }
    Ok(Response { stream, length })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;
    use std::thread;

    fn request(listener: &UnixListener, path: &str, upgrade: bool) -> (UnixStream, Value) {
        let (stream, _) = listener.accept().unwrap();
        stream.set_read_timeout(Some(TIMEOUT)).unwrap();
        let mut reader = BufReader::new(stream);
        let mut lines = reader.by_ref().lines();
        let route = lines.next().unwrap().unwrap();
        assert_eq!(route, format!("POST /v1.44{path} HTTP/1.1"));
        let fields: Vec<_> = lines
            .map(Result::unwrap)
            .take_while(|line| !line.is_empty())
            .collect();
        assert_eq!(fields.iter().any(|s| s == "Upgrade: tcp"), upgrade);
        let len = fields
            .iter()
            .find_map(|s| s.strip_prefix("Content-Length: "))
            .unwrap()
            .parse::<usize>()
            .unwrap();
        let mut bytes = vec![0; len];
        reader.read_exact(&mut bytes).unwrap();
        let body = if len == 0 {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap()
        };
        (reader.into_inner(), body)
    }

    #[test]
    fn engine_exec_preserves_initial_prompt_binary_input_and_dimensions() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("engine");
        let listener = UnixListener::bind(&socket).unwrap();
        let engine = thread::spawn(move || {
            let id = "a".repeat(64);
            let exec = "b".repeat(64);
            let (mut create, body) = request(&listener, &format!("/containers/{id}/exec"), false);
            assert_eq!(body["Cmd"], json!(["/bin/sh"]));
            assert_eq!(body["ConsoleSize"], json!([24, 80]));
            for key in ["AttachStdin", "AttachStdout", "AttachStderr", "Tty"] {
                assert_eq!(body[key], true);
            }
            assert_eq!(body["Privileged"], false);
            let bytes = json!({"Id": exec}).to_string();
            write!(
                create,
                "HTTP/1.1 201 Created\r\nContent-Length: {}\r\n\r\n{bytes}",
                bytes.len()
            )
            .unwrap();
            drop(create);

            let (mut stream, body) = request(&listener, &format!("/exec/{exec}/start"), true);
            assert_eq!(
                body,
                json!({"Tty":true, "Detach":false, "ConsoleSize":[24,80]})
            );
            stream
                .write_all(
                    b"HTTP/1.1 101 UPGRADED\r\nConnection: Upgrade\r\nUpgrade: tcp\r\n\r\n$ ",
                )
                .unwrap();
            let mut input = [0; 3];
            stream.read_exact(&mut input).unwrap();
            assert_eq!(input, [0, 0xff, b'\r']);
            let (mut resize, _) =
                request(&listener, &format!("/exec/{exec}/resize?h=42&w=91"), false);
            resize
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
                .unwrap();
            stream.write_all(b"\x1b[0m").unwrap();
        });

        let mut shells = Terminals::default();
        let open = json!({"id":"a".repeat(64),"rows":24,"cols":80});
        let mut args = shells.handle(&socket, "shell_open", &open).unwrap();
        assert_ne!(args["session"], "b".repeat(64));
        assert_eq!(
            shells
                .handle(&dir.path().join("other"), "shell_read", &args)
                .unwrap_err(),
            MISSING
        );
        let read = |shells: &mut Terminals, args: &Value, expected: &[u8], closed: bool| {
            let deadline = std::time::Instant::now() + TIMEOUT;
            let mut data = Vec::new();
            loop {
                let reply = shells.handle(&socket, "shell_read", args).unwrap();
                data.extend(STANDARD.decode(reply["data"].as_str().unwrap()).unwrap());
                if reply["closed"] == true || (!closed && data.len() >= expected.len()) {
                    assert_eq!(reply["closed"], closed);
                    assert_eq!(data, expected);
                    break;
                }
                assert!(std::time::Instant::now() < deadline);
                thread::sleep(Duration::from_millis(1));
            }
        };
        read(&mut shells, &args, b"$ ", false);
        assert_eq!(
            shells.handle(&socket, "shell_read", &args).unwrap(),
            json!({"data":"","closed":false})
        );
        args["data"] = json!(STANDARD.encode([0, 0xff, b'\r']));
        shells.handle(&socket, "shell_input", &args).unwrap();
        args["rows"] = json!(42);
        args["cols"] = json!(91);
        shells.handle(&socket, "shell_resize", &args).unwrap();
        read(&mut shells, &args, b"\x1b[0m", true);
        assert!(shells.sessions.is_empty());
        engine.join().unwrap();
    }

    #[test]
    fn invalid_container_shell_and_dimensions_never_reach_the_engine() {
        let mut shells = Terminals::default();
        for (field, value) in [
            ("id", json!("a".repeat(63))),
            ("id", json!(format!("{}?", "0".repeat(63)))),
            ("shell", json!("/bin/sh -c echo")),
            ("shell", Value::Null),
            ("cols", json!(1025)),
            ("rows", json!(0)),
        ] {
            let mut args = json!({"id":"a".repeat(64), "rows":24, "cols":80});
            args[field] = value;
            assert_eq!(
                shells
                    .handle(Path::new("/unused"), "shell_open", &args)
                    .unwrap_err(),
                INVALID
            );
        }
    }

    fn reply(bytes: &[u8], upgrade: bool) -> Reply<Response> {
        let (mut peer, stream) = UnixStream::pair().unwrap();
        peer.set_write_timeout(Some(TIMEOUT)).unwrap();
        stream.set_read_timeout(Some(TIMEOUT)).unwrap();
        // The oversized header can exceed the macOS Unix socket send buffer.
        thread::scope(|scope| {
            scope.spawn(move || {
                // A rejected response may close the connection before the last byte.
                let _ = peer.write_all(bytes);
            });
            response(stream, upgrade)
        })
    }

    #[test]
    fn malformed_or_oversized_replies_do_not_open_a_terminal() {
        for head in [
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\r\n",
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n",
            "HTTP/1.1 500 Error\r\nContent-Type: application/vnd.docker.raw-stream\r\n\r\n",
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: tcp\r\n",
        ] {
            assert!(reply(head.as_bytes(), true).is_err());
        }
        let big = format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: tcp\r\nX: {}\r\n\r\n",
            "a".repeat(MAX_HEADER as usize)
        );
        assert!(reply(big.as_bytes(), true).is_err());
        assert!(
            reply(
                b"HTTP/1.1 201 Created\r\nContent-Length: 4097\r\n\r\n",
                false
            )
            .unwrap()
            .exec_id()
            .is_err()
        );
        assert!(
            reply(b"HTTP/1.1 201 Created\r\n\r\n{\"Id\":\"../bad\"}", false)
                .unwrap()
                .exec_id()
                .is_err()
        );
    }

    #[test]
    fn input_limits_and_session_cleanup_are_local_to_the_invocation() {
        let socket = Path::new("/unused");
        let mut shells = Terminals::default();
        let mut peers = Vec::new();
        for i in 0..MAX_SHELLS {
            let (stream, peer) = UnixStream::pair().unwrap();
            stream.set_nonblocking(true).unwrap();
            peer.set_read_timeout(Some(TIMEOUT)).unwrap();
            peers.push(peer);
            shells.sessions.insert(
                i.to_string(),
                Pty {
                    socket: socket.to_owned(),
                    exec: "e".repeat(64),
                    stream: BufReader::new(stream),
                    pending: VecDeque::new(),
                },
            );
        }
        assert_eq!(
            shells.handle(socket, "shell_open", &json!({})).unwrap_err(),
            LIMIT
        );
        let mut args = json!({"session":"0","data":"!"});
        assert_eq!(
            shells.handle(socket, "shell_input", &args).unwrap_err(),
            INVALID
        );
        args["data"] = json!(STANDARD.encode(vec![0; MAX_DATA + 1]));
        assert_eq!(
            shells.handle(socket, "shell_input", &args).unwrap_err(),
            LIMIT
        );
        // Simulate a paste waiting on a previously full kernel send buffer.
        let waiting = &mut shells.sessions.get_mut("0").unwrap().pending;
        waiting.resize(MAX_QUEUED, 1);
        args["data"] = json!(STANDARD.encode([2, 3]));
        assert_eq!(
            shells.handle(socket, "shell_input", &args).unwrap_err(),
            LIMIT
        );
        shells.sessions.get_mut("0").unwrap().pending.truncate(1);
        shells.handle(socket, "shell_input", &args).unwrap();
        let mut ordered = [0; 3];
        peers[0].read_exact(&mut ordered).unwrap();
        assert_eq!(ordered, [1, 2, 3]);
        shells.handle(socket, "shell_close", &args).unwrap();
        assert_eq!(peers[0].read(&mut [0]).unwrap(), 0);
        assert_eq!(
            shells.handle(socket, "shell_read", &args).unwrap_err(),
            MISSING
        );
        drop(shells);
        assert_eq!(peers[1].read(&mut [0]).unwrap(), 0);
    }
}
