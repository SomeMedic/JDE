//! Explicit Kafka partition reads. Never join a group or commit an offset.
//! Use Rust codecs and cap broker responses as well as decoded records.
use super::{MAX_PAYLOAD, Result, Session, binary_body, number, text, tls, topic};
use base64::{Engine, engine::general_purpose::STANDARD};
use rskafka::{
    BackoffConfig,
    chrono::DateTime,
    client::{
        ClientBuilder, Credentials, SaslConfig,
        error::Error,
        partition::{Compression, OffsetAt, PartitionClient, UnknownTopicHandling},
    },
    record::Record,
};
use serde_json::{Value, json};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use url::Url;

mod schema;

fn valid_topic(topic: &str) -> bool {
    (1..=249).contains(&topic.len())
        && !matches!(topic, "." | "..")
        && topic
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
}

pub(super) async fn run(req: &Value, url: Url, session: &mut Session<'_>) -> Result<Value> {
    let opts = &req["options"];
    let secure = match url.scheme() {
        "kafka" => false,
        "kafkas" => true,
        _ => return Err("Expected a kafka:// or kafkas:// URL".into()),
    };
    if !matches!(url.path(), "" | "/") || url.query().is_some() {
        return Err("Set the Kafka topic and parameters in options".into());
    }
    let produce = match text(req, "method")?.to_ascii_uppercase().as_str() {
        "PRODUCE" => true,
        "CONSUME" => false,
        // The picker never needs broker metadata, credentials or a network connection.
        "SCHEMA" => {
            let mut reply = session.reply(200, "AsyncAPI", json!({}));
            schema::preview(req, &mut reply)?;
            return Ok(reply);
        }
        _ => return Err("Expected PRODUCE or CONSUME".into()),
    };
    let topic = topic(opts)?;
    if !valid_topic(topic) {
        return Err("Invalid Kafka topic".into());
    }
    let compression = match text(opts, "compression")? {
        "" | "none" => Compression::NoCompression,
        "gzip" => Compression::Gzip,
        "snappy" => Compression::Snappy,
        _ => return Err("Kafka compression must be none, gzip or snappy".into()),
    };
    let partition = number(opts, "partition", 0, i32::MAX as u64)? as i32;
    let client_id = match text(opts, "clientId")? {
        "" => "jde-orbit",
        name if name.len() <= 255 && !name.chars().any(char::is_control) => name,
        _ => return Err("Invalid Kafka client ID".into()),
    };
    let host = url.host_str().ok_or("Missing broker address")?;
    let port = url.port().unwrap_or(if secure { 9093 } else { 9092 });
    let mut builder = ClientBuilder::new(vec![format!("{host}:{port}")])
        .client_id(client_id)
        .max_message_size(2 * MAX_PAYLOAD)
        .backoff_config(BackoffConfig {
            // Sending the same Produce twice after a lost response can duplicate it.
            deadline: Some(Duration::ZERO),
            ..Default::default()
        });
    if secure {
        builder = builder.tls_config(tls(opts)?);
    }
    let username = text(opts, "username")?;
    let password = text(opts, "password")?;
    let mechanism = text(opts, "sasl")?;
    if !username.is_empty() || !password.is_empty() || !mechanism.is_empty() {
        if !secure {
            return Err("Kafka SASL requires kafkas://".into());
        }
        if username.is_empty()
            || password.is_empty()
            || username.len() > 4096
            || password.len() > 4096
            || username.contains('\0')
            || password.contains('\0')
        {
            return Err("Invalid Kafka credentials".into());
        }
        let credentials = Credentials::new(username.into(), password.into());
        builder = builder.sasl_config(match mechanism {
            "" | "PLAIN" => SaslConfig::Plain(credentials),
            "SCRAM-SHA-256" => SaslConfig::ScramSha256(credentials),
            "SCRAM-SHA-512" => SaslConfig::ScramSha512(credentials),
            _ => return Err("Expected PLAIN, SCRAM-SHA-256 or SCRAM-SHA-512".into()),
        });
    }
    let start = if produce {
        None
    } else {
        start_offset(&opts["offset"])?
    };
    // A Produce metadata request can auto-create a topic. Validate the entire
    // outbound record, including binary fields, before contacting the broker.
    let initial_record = produce.then(|| record_for(req, opts)).transpose()?;
    let schema = schema::link(opts, topic);
    let validation = initial_record
        .as_ref()
        .and_then(|record| schema::check(&schema, record.value.as_deref()));
    let client = builder.build().await.map_err(kafka_error)?;
    // rskafka may request metadata for an unknown topic with auto-create
    // enabled. A read should never initiate creation after a typo.
    if !produce
        && !client
            .list_topics()
            .await
            .map_err(kafka_error)?
            .iter()
            .any(|item| item.name == topic && item.partitions.contains(&partition))
    {
        return Err("Missing or inaccessible Kafka topic or partition".into());
    }
    let part = client
        .partition_client(topic, partition, UnknownTopicHandling::Error)
        .await
        .map_err(kafka_error)?;
    if let Some(record) = initial_record {
        session.connected("Kafka");
        let offset = send(&part, record, compression).await?;
        let mut reply = session.reply(200, "Acknowledged", json!({}));
        if let Some(result) = validation {
            reply["schemaValidation"] = result;
        }
        reply["topic"] = json!(topic);
        reply["partition"] = json!(partition);
        reply["offset"] = json!(offset);
        reply["body"] = json!(format!("Offset {offset}"));
        reply["bytes"] = json!(reply["body"].as_str().unwrap_or_default().len());
        return Ok(reply);
    }

    let mut offset = if let Some(offset) = start {
        offset
    } else {
        let at = if opts["offset"] == "earliest" {
            OffsetAt::Earliest
        } else {
            OffsetAt::Latest
        };
        part.get_offset(at).await.map_err(kafka_error)?
    };
    session.connected("Kafka");
    loop {
        if let Ok(command) = session.input.try_recv() {
            match text(&command, "action")? {
                "finish" => return Ok(session.reply(200, "Disconnected", json!({}))),
                "send" => {
                    let target = text(&command, "topic")?;
                    if !target.is_empty() && target != topic {
                        return Err("A Kafka session is bound to one topic and partition".into());
                    }
                    let record = record_for(&command, opts)?;
                    let validation = schema::check(&schema, record.value.as_deref());
                    let sent_offset = send(&part, record, compression).await?;
                    if let Some(result) = validation {
                        // Keep outbound status separate from the incoming message count.
                        (session.emit)(json!({"kind":"message", "direction":"out", "topic":topic,
                            "offset":sent_offset, "body":format!("Offset {sent_offset}"),
                            "schemaValidation":result}));
                    }
                }
                _ => return Err("Unsupported Kafka command".into()),
            }
        }
        let (records, watermark) = part
            .fetch_records(offset, 1..MAX_PAYLOAD as i32, 150)
            .await
            .map_err(kafka_error)?;
        if records.len() > super::MAX_MESSAGES as usize {
            return Err("Kafka batch exceeds the message limit".into());
        }
        for entry in records {
            offset = entry.offset.checked_add(1).ok_or("Invalid broker offset")?;
            let record = entry.record;
            if record.approximate_size() > MAX_PAYLOAD {
                return Err("Incoming Kafka record exceeds 256 KiB".into());
            }
            let mut meta = json!({
                "topic":topic, "partition":partition, "offset":entry.offset, "highWatermark":watermark,
                "timestamp":record.timestamp.timestamp_millis(), "tombstone":record.value.is_none(),
            });
            if let Some(result) = schema::check(&schema, record.value.as_deref()) {
                meta["schemaValidation"] = result;
            }
            if let Some(key) = &record.key {
                if let Ok(key) = std::str::from_utf8(key) {
                    meta["key"] = json!(key);
                } else {
                    meta["key"] = json!(STANDARD.encode(key));
                    meta["keyEncoding"] = json!("base64");
                }
            }
            if !record.headers.is_empty() {
                let mut headers = json!({});
                for (key, value) in record.headers {
                    headers[key] = json!(STANDARD.encode(value));
                }
                meta["recordHeadersBase64"] = headers;
            }
            if session.message(record.value.as_deref().unwrap_or_default(), false, meta)? {
                return Ok(session.reply(200, "Disconnected", json!({})));
            }
        }
    }
}

fn start_offset(value: &Value) -> Result<Option<i64>> {
    if value.is_null() || value == "earliest" || value == "latest" {
        return Ok(None);
    }
    value
        .as_i64()
        .or_else(|| value.as_str()?.parse().ok())
        .filter(|offset| *offset >= 0)
        .map(Some)
        .ok_or_else(|| "Expected earliest, latest or a non-negative offset".into())
}

fn record_for(command: &Value, opts: &Value) -> Result<Record> {
    let key = if command["key"].is_null() {
        text(opts, "key")?
    } else {
        text(command, "key")?
    };
    let binary = command["binary"]
        .as_bool()
        .unwrap_or(opts["binary"] == true);
    let key_binary = command["keyBinary"]
        .as_bool()
        .unwrap_or(opts["keyBinary"] == true);
    let mut record = Record {
        key: (!key.is_empty())
            .then(|| binary_body(key, key_binary))
            .transpose()?,
        value: Some(binary_body(text(command, "body")?, binary)?),
        headers: Default::default(),
        timestamp: DateTime::from_timestamp_millis(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|_| "Invalid clock")?
                .as_millis() as i64,
        )
        .ok_or("Invalid timestamp")?,
    };
    if !opts["recordHeaders"].is_null() {
        let headers = opts["recordHeaders"]
            .as_object()
            .ok_or("Expected a Kafka recordHeaders object")?;
        for (key, value) in headers {
            record.headers.insert(
                key.clone(),
                value
                    .as_str()
                    .ok_or("Expected Kafka text headers")?
                    .as_bytes()
                    .to_vec(),
            );
        }
    }
    if record.approximate_size() > MAX_PAYLOAD {
        return Err("Kafka record exceeds 256 KiB".into());
    }
    Ok(record)
}

async fn send(part: &PartitionClient, record: Record, compression: Compression) -> Result<i64> {
    part.produce(vec![record], compression)
        .await
        .map_err(kafka_error)?
        .first()
        .copied()
        .ok_or_else(|| "Kafka did not acknowledge the record".into())
}

fn kafka_error(err: Error) -> String {
    match err {
        Error::ServerError { protocol_error, .. } => {
            format!("Kafka broker error ({protocol_error})")
        }
        Error::InvalidResponse(_) => "Invalid Kafka response".into(),
        Error::Request(_) => {
            "Kafka request failed (check broker version and record compression)".into()
        }
        _ => "Kafka connection or authentication failed".into(),
    }
}
