//! Socket.IO protocol v5. Event names and acknowledgements are scoped to one
//! namespace. Binary attachments follow the packet header in separate frames.
mod engine;

use super::{MAX_PAYLOAD, Result, Session, TICK, binary_body, text, websocket::object_or_empty};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use engine::Engine;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::Message;
use url::Url;

#[derive(Default)]
struct Acks {
    next_id: u64,
    outstanding: BTreeMap<u64, String>,
}

pub(super) async fn run(req: &Value, url: Url, session: &mut Session<'_>) -> Result<Value> {
    let opts = &req["options"];
    let namespace = match text(opts, "namespace")? {
        "" | "/" => String::new(),
        name if name.starts_with('/')
            && !name.contains(',')
            && name.len() <= 512
            && !name.chars().any(char::is_control) =>
        {
            format!("{name},")
        }
        _ => return Err("Invalid Socket.IO namespace".into()),
    };
    let auth = object_or_empty(opts, "auth")?;
    for key in ["binary", "ack"] {
        if !opts[key].is_null() && !opts[key].is_boolean() {
            return Err(format!("{key} must be a boolean"));
        }
    }
    if !text(opts, "event")?.is_empty() {
        validate_name(text(opts, "event")?)?;
    }
    let listen = text(opts, "listen")?;
    if listen.len() > 8192 {
        return Err("Socket.IO event list exceeds 8 KiB".into());
    }
    let names = listen
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<BTreeSet<_>>();
    for name in &names {
        validate_name(name)?;
    }
    let (mut engine, headers) = Engine::open(req, url).await?;
    let mut acks = Acks::default();
    let mut opened = false;
    let mut ready = false;
    let mut pending: Option<Incoming> = None;
    let mut timer = tokio::time::interval(TICK);
    let mut heartbeat = None;
    let mut deadline = Instant::now();
    loop {
        let packet = tokio::select! {
            _ = tokio::time::sleep_until(deadline), if heartbeat.is_some() => {
                return Err("Engine.IO heartbeat timed out".into());
            }
            _ = timer.tick(), if ready => {
                if let Ok(command) = session.input.try_recv() {
                    match text(&command,"action")? {
                        "finish" => break,
                        "send" => acks.send(&mut engine,&namespace,&command,opts).await?,
                        _ => return Err("Unsupported Socket.IO command".into()),
                    }
                }
                continue;
            }
            packet = engine.next() => packet?,
        };
        let incoming = match packet {
            Message::Close(_) if ready && pending.is_none() => {
                ready = false;
                break;
            }
            Message::Binary(bytes) => {
                let mut incoming = pending.take().ok_or("Unexpected Socket.IO attachment")?;
                incoming.add(bytes.to_vec())?;
                incoming
            }
            Message::Text(data) => {
                if let Some(ping) = data.strip_prefix('2').filter(|_| opened) {
                    if let Some(window) = heartbeat {
                        deadline = Instant::now() + window;
                    }
                    engine.send(format!("3{ping}"), None).await?;
                    continue;
                }
                if opened && data == "6" {
                    continue;
                }
                if let Some(open) = data.strip_prefix('0').filter(|_| !opened) {
                    heartbeat = engine.handshake(open)?;
                    if let Some(window) = heartbeat {
                        deadline = Instant::now() + window;
                    }
                    engine.send(format!("40{namespace}{auth}"), None).await?;
                    opened = true;
                    continue;
                }
                if let Some(ack) = data
                    .strip_prefix("40")
                    .and_then(|packet| packet.strip_prefix(&namespace))
                    .filter(|_| opened && !ready)
                {
                    if !serde_json::from_str::<Value>(ack)
                        .is_ok_and(|value| value["sid"].is_string())
                    {
                        return Err("Invalid Socket.IO connection acknowledgement".into());
                    }
                    ready = true;
                    session.connected(match engine.name() {
                        "polling" => "Socket.IO · HTTP polling",
                        _ => "Socket.IO · WebSocket",
                    });
                    if !text(req, "body")?.is_empty() {
                        acks.send(&mut engine, &namespace, req, opts).await?;
                    }
                    continue;
                }
                if data.starts_with("44") {
                    return Err("Socket.IO namespace or authentication refused".into());
                }
                if !ready || pending.is_some() {
                    return Err("Unexpected Socket.IO packet".into());
                }
                if data == "1" || data == format!("41{namespace}") {
                    ready = false;
                    break;
                }
                Incoming::parse(&data, &namespace, &mut acks)?
            }
            _ => return Err("Socket.IO disconnected before completing a packet".into()),
        };
        if incoming.files.len() < incoming.expected {
            pending = Some(incoming);
            continue;
        }
        if !incoming.ack && !names.is_empty() && !names.contains(incoming.event.as_str()) {
            continue;
        }
        let (bytes, binary) = incoming.payload()?;
        if !incoming.ack
            && let Some(id) = incoming.id
        {
            engine.send(format!("43{namespace}{id}[]"), None).await?;
        }
        let mut meta = if incoming.ack {
            json!({"event":format!("ACK · {}", incoming.event),"ackFor":incoming.event})
        } else {
            json!({"event":incoming.event})
        };
        if let Some(id) = incoming.id {
            meta["ackId"] = json!(id);
        }
        if session.message(&bytes, binary, meta)? {
            break;
        }
    }
    if ready {
        let _ = tokio::time::timeout(Duration::from_millis(300), engine.close(&namespace)).await;
    }
    let status = if engine.name() == "polling" { 200 } else { 101 };
    let mut reply = session.reply(status, "Closed", headers);
    reply["transport"] = json!(engine.name());
    reply["pendingAcks"] = json!(acks.outstanding.len());
    Ok(reply)
}

fn validate_name(name: &str) -> Result<()> {
    if name.is_empty() || name.len() > 512 || name.chars().any(char::is_control) {
        return Err("Expected a Socket.IO event name up to 512 bytes".into());
    }
    Ok(())
}

impl Acks {
    async fn send(
        &mut self,
        engine: &mut Engine,
        namespace: &str,
        command: &Value,
        opts: &Value,
    ) -> Result<()> {
        let event = match text(command, "event")? {
            "" => match text(opts, "event")? {
                "" => "message",
                name => name,
            },
            name => name,
        };
        validate_name(event)?;
        let body = text(command, "body")?;
        if body.len() > MAX_PAYLOAD {
            return Err("Payload exceeds 256 KiB".into());
        }
        let id = if command["ack"].as_bool().unwrap_or(opts["ack"] == true) {
            if self.outstanding.len() >= 64 {
                return Err("Too many outstanding Socket.IO acknowledgements".into());
            }
            self.next_id += 1;
            self.outstanding.insert(self.next_id, event.to_owned());
            self.next_id.to_string()
        } else {
            String::new()
        };
        let (kind, argument, file) = if command["binary"]
            .as_bool()
            .unwrap_or(opts["binary"] == true)
        {
            (
                "451-",
                json!({"_placeholder":true,"num":0}),
                Some(binary_body(body, true)?),
            )
        } else {
            (
                "42",
                serde_json::from_str(body).unwrap_or_else(|_| json!(body)),
                None,
            )
        };
        engine
            .send(
                format!("{kind}{namespace}{id}{}", json!([event, argument])),
                file,
            )
            .await
    }
}

struct Incoming {
    event: String,
    ack: bool,
    id: Option<u64>,
    args: Vec<Value>,
    expected: usize,
    files: Vec<Vec<u8>>,
    size: usize,
}

impl Incoming {
    fn parse(packet: &str, namespace: &str, acks: &mut Acks) -> Result<Self> {
        let (ack, packet, expected) = match packet.as_bytes() {
            [b'4', kind @ (b'2' | b'3'), ..] => (*kind == b'3', &packet[2..], 0),
            [b'4', kind @ (b'5' | b'6'), ..] => {
                let (count, packet) = packet[2..]
                    .split_once('-')
                    .ok_or("Missing attachment count")?;
                let count = count
                    .parse::<usize>()
                    .ok()
                    .filter(|n| (1..=16).contains(n))
                    .ok_or("Expected 1 to 16 Socket.IO attachments")?;
                (*kind == b'6', packet, count)
            }
            _ => return Err("Expected a Socket.IO event or acknowledgement".into()),
        };
        let data = packet
            .strip_prefix(namespace)
            .ok_or("Wrong Socket.IO namespace")?;
        let body = data.trim_start_matches(|c: char| c.is_ascii_digit());
        let id = &data[..data.len() - body.len()];
        let id = if id.is_empty() {
            None
        } else {
            Some(
                id.parse::<u64>()
                    .map_err(|_| "Invalid Socket.IO acknowledgement ID")?,
            )
        };
        let mut args: Vec<Value> =
            serde_json::from_str(body).map_err(|_| "Invalid Socket.IO event")?;
        let event = if ack {
            let id = id.ok_or("Missing Socket.IO acknowledgement ID")?;
            acks.outstanding
                .remove(&id)
                .ok_or("Unknown Socket.IO acknowledgement ID")?
        } else {
            let name = args
                .first()
                .and_then(Value::as_str)
                .ok_or("Missing Socket.IO event name")?;
            validate_name(name)?;
            let name = name.to_owned();
            args.remove(0);
            name
        };
        Ok(Self {
            event,
            ack,
            id,
            args,
            expected,
            files: Vec::new(),
            size: body.len(),
        })
    }

    fn add(&mut self, file: Vec<u8>) -> Result<()> {
        self.size += file.len();
        if self.size > MAX_PAYLOAD {
            return Err("Socket.IO attachment limit exceeded".into());
        }
        self.files.push(file);
        Ok(())
    }

    fn payload(&self) -> Result<(Vec<u8>, bool)> {
        if let [file] = self.files.as_slice()
            && let [arg] = self.args.as_slice()
            && arg["_placeholder"] == true
            && arg["num"] == 0
        {
            return Ok((file.clone(), true));
        }
        let mut values = self.args.clone();
        if !self.files.is_empty() {
            // Each file can be referenced once. Repeating an attachment index
            // must not amplify a small event into an arbitrarily large value.
            let mut files: Vec<_> = self.files.iter().map(Some).collect();
            for value in &mut values {
                replace_files(value, &mut files)?;
            }
            if files.iter().any(Option::is_some) {
                return Err("Unused Socket.IO attachment".into());
            }
        }
        let body = match values.as_slice() {
            [] => String::new(),
            [Value::String(value)] => value.clone(),
            [value] => value.to_string(),
            _ => Value::Array(values).to_string(),
        };
        Ok((body.into_bytes(), false))
    }
}

fn replace_files(value: &mut Value, files: &mut [Option<&Vec<u8>>]) -> Result<()> {
    match value {
        Value::Object(object) if object.get("_placeholder") == Some(&Value::Bool(true)) => {
            let bytes = object
                .get("num")
                .and_then(Value::as_u64)
                .and_then(|i| usize::try_from(i).ok())
                .and_then(|i| files.get_mut(i))
                .and_then(Option::take)
                .ok_or("Invalid Socket.IO attachment index")?;
            *value = json!({"encoding":"base64","data":STANDARD.encode(bytes)});
        }
        Value::Object(object) => {
            for item in object.values_mut() {
                replace_files(item, files)?;
            }
        }
        Value::Array(items) => {
            for item in items {
                replace_files(item, files)?;
            }
        }
        _ => {}
    }
    Ok(())
}
