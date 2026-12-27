//! Translate Voyager JSON to bounded MQTT properties. MQTT UTF-8 fields and
//! binary properties carry u16 lengths even if the whole packet can be larger.
use super::{MAX_PACKET, MAX_PAYLOAD, Result, binary_body, number, text};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use rumqttc::v5::mqttbytes::v5::{ConnectProperties, LastWillProperties, PublishProperties};
use serde_json::{Value, json};

pub(super) fn payload(body: &str, format: &str, binary: bool) -> Result<Vec<u8>> {
    if body.len() > MAX_PAYLOAD {
        return Err("Payload exceeds 256 KiB".into());
    }
    match format {
        "" => binary_body(body, binary),
        "text" => binary_body(body, false),
        "json" => {
            serde_json::from_str::<Value>(body).map_err(|_| "Invalid JSON payload")?;
            binary_body(body, false)
        }
        "hex" => hex::decode(body.split_ascii_whitespace().collect::<String>())
            .map_err(|_| "Invalid hexadecimal payload".into()),
        "base64" => binary_body(body, true),
        _ => Err("Invalid MQTT payload format".into()),
    }
}

fn object(v: &Value, allowed: &[&str]) -> Result<()> {
    if v.is_null() {
        return Ok(());
    }
    let map = v
        .as_object()
        .ok_or("Expected MQTT properties as a JSON object")?;
    if map.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(format!(
            "Expected MQTT properties from {}",
            allowed.join(", ")
        ));
    }
    Ok(())
}

fn checked(s: &str) -> Result<String> {
    if s.len() > u16::MAX as usize || s.contains('\0') {
        return Err("MQTT property is too long or contains NUL".into());
    }
    Ok(s.to_owned())
}

fn property(v: &Value, key: &str) -> Result<Option<String>> {
    (!v[key].is_null())
        .then(|| checked(text(v, key)?))
        .transpose()
}

fn users(v: &Value) -> Result<Vec<(String, String)>> {
    let mut pairs = Vec::new();
    let mut bytes = 0;
    let mut add = |key: &str, val: &Value| -> Result<()> {
        let value = val.as_str().ok_or("Expected string MQTT user property")?;
        bytes += 5 + key.len() + value.len();
        if bytes > 32 * 1024 || pairs.len() >= 256 {
            return Err("MQTT user properties exceed 256 entries or 32 KiB".into());
        }
        pairs.push((checked(key)?, checked(value)?));
        Ok(())
    };
    match &v["userProperties"] {
        Value::Null => {}
        Value::Object(map) => {
            for (key, val) in map {
                add(key, val)?;
            }
        }
        Value::Array(values) => {
            for pair in values {
                let Some([Value::String(key), val]) = pair.as_array().map(Vec::as_slice) else {
                    return Err("Expected [key, value] pairs for MQTT user properties".into());
                };
                add(key, val)?;
            }
        }
        _ => return Err("Invalid MQTT user properties".into()),
    }
    Ok(pairs)
}

fn optional<T: TryFrom<u64>>(v: &Value, key: &str, min: u64, max: u64) -> Result<Option<T>> {
    if v[key].is_null() {
        return Ok(None);
    }
    let n = number(v, key, 0, max)?;
    if n < min {
        return Err(format!("{key} must be at least {min}"));
    }
    Ok(Some(T::try_from(n).map_err(|_| format!("Invalid {key}"))?))
}

pub(super) fn connect(v: &Value) -> Result<ConnectProperties> {
    object(
        v,
        &[
            "sessionExpiryInterval",
            "receiveMaximum",
            "maximumPacketSize",
            "topicAliasMaximum",
            "requestResponseInformation",
            "requestProblemInformation",
            "userProperties",
        ],
    )?;
    let mut p = ConnectProperties::new();
    p.session_expiry_interval = optional(v, "sessionExpiryInterval", 0, u32::MAX.into())?;
    p.receive_maximum = optional(v, "receiveMaximum", 1, u16::MAX.into())?;
    p.max_packet_size =
        Some(optional(v, "maximumPacketSize", 1, MAX_PACKET as u64)?.unwrap_or(MAX_PACKET as u32));
    p.topic_alias_max = optional(v, "topicAliasMaximum", 0, u16::MAX.into())?;
    p.request_response_info = optional(v, "requestResponseInformation", 0, 1)?;
    p.request_problem_info = optional(v, "requestProblemInformation", 0, 1)?;
    p.user_properties = users(v)?;
    Ok(p)
}

pub(super) fn publish(v: &Value, body: &[u8]) -> Result<PublishProperties> {
    object(
        v,
        &[
            "responseTopic",
            "correlationData",
            "payloadFormatIndicator",
            "messageExpiryInterval",
            "topicAlias",
            "userProperties",
            "contentType",
        ],
    )?;
    let response_topic = property(v, "responseTopic")?;
    if response_topic
        .as_ref()
        .is_some_and(|t| t.is_empty() || !rumqttc::valid_topic(t))
    {
        return Err("Invalid MQTT response topic".into());
    }
    let data = property(v, "correlationData")?
        .map(|s| {
            STANDARD
                .decode(s)
                .map_err(|_| "Expected base64 correlationData")
        })
        .transpose()?;
    let payload_format_indicator = optional(v, "payloadFormatIndicator", 0, 1)?;
    if payload_format_indicator == Some(1) && std::str::from_utf8(body).is_err() {
        return Err("MQTT payloadFormatIndicator 1 requires UTF-8".into());
    }
    Ok(PublishProperties {
        payload_format_indicator,
        response_topic,
        correlation_data: data.map(Into::into),
        message_expiry_interval: optional(v, "messageExpiryInterval", 0, u32::MAX.into())?,
        topic_alias: optional(v, "topicAlias", 1, u16::MAX.into())?,
        user_properties: users(v)?,
        content_type: property(v, "contentType")?,
        ..Default::default()
    })
}

pub(super) fn will(v: &Value, body: &[u8]) -> Result<LastWillProperties> {
    let p = publish(&v["properties"], body)?;
    if p.topic_alias.is_some() {
        return Err("MQTT topicAlias is not valid on a Last Will".into());
    }
    Ok(LastWillProperties {
        delay_interval: optional(v, "delayInterval", 0, u32::MAX.into())?,
        payload_format_indicator: p.payload_format_indicator,
        message_expiry_interval: p.message_expiry_interval,
        content_type: p.content_type,
        response_topic: p.response_topic,
        correlation_data: p.correlation_data,
        user_properties: p.user_properties,
    })
}

pub(super) fn received(p: PublishProperties) -> Value {
    let mut v = json!({
        "payloadFormatIndicator":p.payload_format_indicator,
        "messageExpiryInterval":p.message_expiry_interval,
        "topicAlias":p.topic_alias,"contentType":p.content_type,
        "responseTopic":p.response_topic,
        "correlationData":p.correlation_data.map(|bytes| STANDARD.encode(bytes)),
        "userProperties":p.user_properties, "subscriptionIdentifiers":p.subscription_identifiers,
    });
    if let Some(fields) = v.as_object_mut() {
        fields.retain(|_, val| !val.is_null() && !val.as_array().is_some_and(Vec::is_empty));
    }
    v
}
