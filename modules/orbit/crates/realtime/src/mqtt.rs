//! MQTT 3.1.1 and MQTT 5.0. Drive rumqttc continuously while accepting interactive commands.
//! A one-shot publish completes only after the QoS-specific handshake.
use super::{MAX_PAYLOAD, Result, Session, TICK, binary_body, number, text, tls, topic};
use rumqttc::v5::{
    self,
    mqttbytes::{self, v5 as packet},
};
use rumqttc::{
    AsyncClient, Event, EventLoop, Incoming, MqttOptions, Outgoing, QoS, SubscribeReasonCode,
    TlsConfiguration, Transport, valid_filter, valid_topic,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use url::Url;

mod props;

const MAX_PACKET: usize = MAX_PAYLOAD + 8192;

enum Client {
    V4(AsyncClient),
    V5(v5::AsyncClient),
}
enum Driver {
    V4(Box<EventLoop>),
    V5(Box<v5::EventLoop>),
}
enum Signal {
    Connected,
    Offline,
    Outgoing(Outgoing),
    PubAck(u16),
    PubComp(u16),
    Subscribed,
    Message {
        id: u16,
        qos: u8,
        payload: Vec<u8>,
        meta: Value,
    },
    Other,
}
fn quality(opts: &Value, fallback: QoS) -> Result<QoS> {
    Ok(match number(opts, "qos", fallback as u64, 2)? {
        0 => QoS::AtMostOnce,
        1 => QoS::AtLeastOnce,
        _ => QoS::ExactlyOnce,
    })
}

fn v5_quality(qos: QoS) -> mqttbytes::QoS {
    match qos {
        QoS::AtMostOnce => mqttbytes::QoS::AtMostOnce,
        QoS::AtLeastOnce => mqttbytes::QoS::AtLeastOnce,
        QoS::ExactlyOnce => mqttbytes::QoS::ExactlyOnce,
    }
}

pub(super) async fn run(req: &Value, url: Url, session: &mut Session<'_>) -> Result<Value> {
    let opts = &req["options"];
    let secure = match url.scheme() {
        "mqtt" => false,
        "mqtts" => true,
        _ => return Err("Expected an mqtt:// or mqtts:// URL".into()),
    };
    if !matches!(url.path(), "" | "/") || url.query().is_some() {
        return Err("Set the MQTT topic and parameters in options".into());
    }
    let method = text(req, "method")?.to_ascii_uppercase();
    let publish = match method.as_str() {
        "PUBLISH" => true,
        "CONNECT" | "SUBSCRIBE" => false,
        _ => return Err("Expected CONNECT, SUBSCRIBE or PUBLISH".into()),
    };
    let default_topic = if method == "CONNECT" && text(opts, "topic")?.is_empty() {
        ""
    } else {
        topic(opts)?
    };
    let qos = quality(opts, QoS::AtMostOnce)?;
    let id = client_id(opts)?;
    let (mut client, mut driver) = configure(opts, &url, secure, &id)?;
    let auto_reconnect = opts["autoReconnect"] == true;
    let mut subscriptions = BTreeMap::new();
    if publish {
        enqueue(&client, default_topic, qos, req, opts)?;
    } else if method == "SUBSCRIBE" {
        subscribe(&client, default_topic, qos)?;
        subscriptions.insert(default_topic.to_owned(), qos);
    }
    if !matches!(poll(&mut driver).await?, Signal::Connected) {
        return Err("Missing MQTT CONNACK".into());
    }
    if publish {
        session.connected("MQTT");
        let mut sent = None;
        loop {
            match poll(&mut driver).await? {
                Signal::Outgoing(Outgoing::Publish(0)) if qos == QoS::AtMostOnce => break,
                Signal::Outgoing(Outgoing::Publish(id)) => sent = Some(id),
                Signal::PubAck(id) if sent == Some(id) && qos == QoS::AtLeastOnce => {
                    break;
                }
                Signal::PubComp(id) if sent == Some(id) && qos == QoS::ExactlyOnce => {
                    break;
                }
                _ => {}
            }
        }
        disconnect(&client, &mut driver).await?;
        let mut reply = session.reply(
            200,
            if sent.is_none() {
                "Sent"
            } else {
                "Acknowledged"
            },
            json!({}),
        );
        reply["topic"] = json!(default_topic);
        reply["qos"] = json!(qos as u8);
        return Ok(reply);
    }

    let mut subscribed = method == "CONNECT";
    let mut closing = false;
    if subscribed {
        session.connected("MQTT");
    }
    let mut completing = None;
    let mut timer = tokio::time::interval(TICK);
    loop {
        // Keep the poll future alive across input ticks. Dropping it in the
        // middle of writing an MQTT packet could truncate the packet.
        let event = {
            let next = poll_transport(&mut driver);
            tokio::pin!(next);
            loop {
                tokio::select! {
                    event = &mut next => break event?,
                    _ = timer.tick(), if subscribed && !closing && completing.is_none() => {
                        if let Ok(command) = session.input.try_recv() {
                            match text(&command, "action")? {
                                "finish" => {
                                    client.disconnect()?;
                                    closing = true;
                                }
                                "send" => {
                                    let target = if text(&command, "topic")?.is_empty() { default_topic } else { topic(&command)? };
                                    enqueue(&client, target, quality(&command, qos)?, &command, opts)?;
                                }
                                "subscribe" => {
                                    let filter = topic(&command)?;
                                    let quality = quality(&command,qos)?;
                                    if auto_reconnect {
                                        if subscriptions.len() >= 64 && !subscriptions.contains_key(filter) {
                                            return Err("MQTT automatic reconnect supports up to 64 active topics".into());
                                        }
                                        subscriptions.insert(filter.to_owned(),quality);
                                    }
                                    subscribe(&client,filter,quality)?;
                                }
                                "unsubscribe" => {
                                    let filter = topic(&command)?;
                                    if !valid_filter(filter) { return Err("Invalid MQTT filter".into()); }
                                    client.unsubscribe(filter)?;
                                    subscriptions.remove(filter);
                                }
                                _ => return Err("Unsupported MQTT command".into()),
                            }
                        }
                    }
                }
            }
        };
        match event {
            Signal::Offline if auto_reconnect && !closing && completing.is_none() => {
                session.connected("MQTT · reconnecting");
                let Some(connection) = reconnect(opts, &url, secure, &id, session).await? else {
                    return Ok(session.reply(200, "Disconnected", json!({})));
                };
                (client, driver) = connection;
                subscribed = subscriptions.is_empty();
                if subscribed {
                    session.connected("MQTT");
                } else {
                    client.restore(&subscriptions)?;
                }
            }
            Signal::Offline => return Err("MQTT connection lost".into()),
            Signal::Subscribed if !subscribed => {
                session.connected("MQTT");
                subscribed = true;
            }
            Signal::Message {
                id,
                qos,
                payload,
                meta,
            } if completing.is_none() => {
                if session.message(&payload, false, meta)? {
                    if qos == 2 {
                        completing = Some(id);
                    } else {
                        break;
                    }
                }
            }
            Signal::Outgoing(Outgoing::PubComp(id)) if completing == Some(id) => break,
            Signal::Outgoing(Outgoing::Disconnect) => {
                return Ok(session.reply(200, "Disconnected", json!({})));
            }
            _ => {}
        }
    }
    disconnect(&client, &mut driver).await?;
    Ok(session.reply(200, "Disconnected", json!({})))
}

// A fresh driver prevents rumqttc from retransmitting unconfirmed publishes.
// Only the explicit subscription list is restored. The outer request deadline
// and cancellation still apply while waiting for the broker to come back.
async fn reconnect(
    opts: &Value,
    url: &Url,
    secure: bool,
    id: &str,
    session: &Session<'_>,
) -> Result<Option<(Client, Driver)>> {
    let retry = async {
        for attempt in 0..5 {
            tokio::time::sleep(Duration::from_millis(200 << attempt)).await;
            let (client, mut driver) = configure(opts, url, secure, id)?;
            match poll_transport(&mut driver).await? {
                Signal::Connected => return Ok(Some((client, driver))),
                Signal::Offline => continue,
                _ => return Err("Missing MQTT CONNACK".into()),
            }
        }
        Err("MQTT reconnect attempts exhausted".into())
    };
    tokio::pin!(retry);
    let mut timer = tokio::time::interval(TICK);
    loop {
        tokio::select! {
            biased;
            _ = timer.tick() => {
                if let Ok(command) = session.input.try_recv() {
                    if command["action"] == "finish" {return Ok(None);}
                    return Err("MQTT command not sent while disconnected".into());
                }
            }
            res = &mut retry => return res,
        }
    }
}

fn client_id(opts: &Value) -> Result<String> {
    let clean = opts["cleanSession"].as_bool().unwrap_or(true);
    let id = match text(opts, "clientId")? {
        "" if !clean => return Err("A persistent MQTT session requires a client ID".into()),
        "" => format!(
            "orbit{:x}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ),
        name if name.len() <= 1024 && !name.chars().any(char::is_control) => name.to_owned(),
        _ => return Err("Invalid MQTT client ID".into()),
    };
    Ok(id)
}

fn configure(opts: &Value, url: &Url, secure: bool, id: &str) -> Result<(Client, Driver)> {
    let v5 = match text(opts, "mqttVersion")? {
        "5" | "5.0" => true,
        // Existing collections predate the version selector.
        "" | "3.1.1" => false,
        _ => return Err("Expected MQTT 3.1.1 or 5.0".into()),
    };
    let clean = opts["cleanSession"].as_bool().unwrap_or(true);
    let host = url
        .host_str()
        .ok_or("Missing broker address")?
        .trim_matches(['[', ']']);
    let port = url.port().unwrap_or(if secure { 8883 } else { 1883 });
    let keep = Duration::from_secs(number(opts, "keepAlive", 60, u16::MAX.into())?);
    if v5 && keep.as_secs() < 5 {
        // rumqttc's MQTT 5 setter panics on smaller values.
        return Err("MQTT 5 keepAlive must be at least 5 seconds".into());
    }
    let transport = if secure {
        Transport::tls_with_config(TlsConfiguration::Rustls(tls(opts)?))
    } else {
        Transport::Tcp
    };
    let username = text(opts, "username")?;
    let password = text(opts, "password")?;
    if (username.is_empty() && !password.is_empty())
        || username.contains('\0')
        || username.len() > 4096
        || password.len() > 4096
    {
        return Err("Invalid MQTT credentials".into());
    }
    let will = &opts["mqttWill"];
    let will_data = if will.is_null() {
        None
    } else {
        let target = topic(will)?;
        if !valid_topic(target) {
            return Err("Invalid MQTT Last Will topic".into());
        }
        let body = props::payload(text(will, "body")?, text(will, "mqttFormat")?, false)?;
        if body.len() > u16::MAX as usize {
            return Err("MQTT Last Will payload exceeds 65535 bytes".into());
        }
        Some((
            target,
            body,
            quality(will, QoS::AtMostOnce)?,
            will["retain"] == true,
        ))
    };
    if v5 {
        let mut config = v5::MqttOptions::new(id, host, port);
        config
            .set_clean_start(clean)
            .set_keep_alive(keep)
            .set_transport(transport)
            .set_connect_properties(props::connect(&opts["mqttConnectProperties"])?);
        if !username.is_empty() {
            config.set_credentials(username, password);
        }
        if let Some((target, body, qos, retain)) = will_data {
            let properties = props::will(will, &body)?;
            config.set_last_will(packet::LastWill::new(
                target,
                body,
                v5_quality(qos),
                retain,
                Some(properties),
            ));
        }
        let (client, driver) = v5::AsyncClient::new(config, 16);
        Ok((Client::V5(client), Driver::V5(Box::new(driver))))
    } else {
        if !opts["mqttConnectProperties"].is_null()
            || !opts["mqttProperties"].is_null()
            || !will["properties"].is_null()
            || !will["delayInterval"].is_null()
        {
            return Err("MQTT properties require version 5".into());
        }
        let mut config = MqttOptions::new(id, host, port);
        config
            .set_clean_session(clean)
            .set_keep_alive(keep)
            .set_transport(transport)
            .set_max_packet_size(MAX_PACKET, MAX_PACKET);
        if !username.is_empty() {
            config.set_credentials(username, password);
        }
        if let Some((target, body, qos, retain)) = will_data {
            config.set_last_will(rumqttc::LastWill::new(target, body, qos, retain));
        }
        let (client, driver) = AsyncClient::new(config, 16);
        Ok((Client::V4(client), Driver::V4(Box::new(driver))))
    }
}

fn enqueue(client: &Client, target: &str, qos: QoS, command: &Value, opts: &Value) -> Result<()> {
    if target.is_empty() || !valid_topic(target) {
        return Err("Cannot publish to an empty or wildcard topic".into());
    }
    let binary = command["binary"]
        .as_bool()
        .unwrap_or(opts["binary"] == true);
    let format = if command["mqttFormat"].is_null() {
        text(opts, "mqttFormat")?
    } else {
        text(command, "mqttFormat")?
    };
    let payload = props::payload(text(command, "body")?, format, binary)?;
    let retain = command["retain"]
        .as_bool()
        .unwrap_or(opts["retain"] == true);
    let properties = command
        .get("mqttProperties")
        .unwrap_or(&opts["mqttProperties"]);
    let failed = match client {
        Client::V4(c) => {
            if !properties.is_null() {
                return Err("MQTT properties require version 5".into());
            }
            c.try_publish(target, qos, retain, payload).is_err()
        }
        Client::V5(c) => {
            let p = props::publish(properties, &payload)?;
            c.try_publish_with_properties(target, v5_quality(qos), retain, payload, p)
                .is_err()
        }
    };
    if failed {
        return Err("MQTT publish queue full".into());
    }
    Ok(())
}

fn subscribe(client: &Client, filter: &str, qos: QoS) -> Result<()> {
    if !valid_filter(filter) {
        return Err("Invalid MQTT filter".into());
    }
    let failed = match client {
        Client::V4(c) => c.try_subscribe(filter, qos).is_err(),
        Client::V5(c) => c.try_subscribe(filter, v5_quality(qos)).is_err(),
    };
    if failed {
        return Err("MQTT subscribe queue full".into());
    }
    Ok(())
}

impl Client {
    fn restore(&self, filters: &BTreeMap<String, QoS>) -> Result<()> {
        let failed = match self {
            Self::V4(c) => c
                .try_subscribe_many(
                    filters
                        .iter()
                        .map(|(name, &qos)| rumqttc::SubscribeFilter::new(name.clone(), qos)),
                )
                .is_err(),
            Self::V5(c) => c
                .try_subscribe_many(
                    filters
                        .iter()
                        .map(|(name, &qos)| packet::Filter::new(name.clone(), v5_quality(qos))),
                )
                .is_err(),
        };
        if failed {
            return Err("Cannot restore MQTT subscriptions".into());
        }
        Ok(())
    }

    fn unsubscribe(&self, filter: &str) -> Result<()> {
        let failed = match self {
            Self::V4(c) => c.try_unsubscribe(filter).is_err(),
            Self::V5(c) => c.try_unsubscribe(filter).is_err(),
        };
        if failed {
            return Err("MQTT unsubscribe queue full".into());
        }
        Ok(())
    }
    fn disconnect(&self) -> Result<()> {
        let failed = match self {
            Self::V4(c) => c.try_disconnect().is_err(),
            Self::V5(c) => c.try_disconnect().is_err(),
        };
        if failed {
            return Err("MQTT disconnect queue full".into());
        }
        Ok(())
    }
}

async fn poll(driver: &mut Driver) -> Result<Signal> {
    match poll_transport(driver).await? {
        Signal::Offline => Err("MQTT connection lost".into()),
        event => Ok(event),
    }
}

async fn poll_transport(driver: &mut Driver) -> Result<Signal> {
    use rumqttc::{ConnectionError as Error, StateError};
    let driver = match driver {
        Driver::V4(driver) => driver,
        Driver::V5(driver) => return poll_v5(driver).await,
    };
    let event = match driver.poll().await {
        Ok(event) => event,
        Err(Error::ConnectionRefused(code)) => {
            return Err(format!("MQTT connection refused ({code:?})"));
        }
        Err(
            Error::NetworkTimeout
            | Error::FlushTimeout
            | Error::Io(_)
            | Error::MqttState(
                StateError::Io(_) | StateError::ConnectionAborted | StateError::AwaitPingResp,
            ),
        ) => return Ok(Signal::Offline),
        Err(_) => return Err("MQTT transport or protocol error".into()),
    };
    Ok(match event {
        Event::Outgoing(event) => Signal::Outgoing(event),
        Event::Incoming(Incoming::ConnAck(_)) => Signal::Connected,
        Event::Incoming(Incoming::SubAck(ack)) => {
            if ack.return_codes.is_empty()
                || !ack
                    .return_codes
                    .iter()
                    .all(|result| matches!(result, SubscribeReasonCode::Success(_)))
            {
                return Err("MQTT subscription refused".into());
            }
            Signal::Subscribed
        }
        Event::Incoming(Incoming::PubAck(ack)) => Signal::PubAck(ack.pkid),
        Event::Incoming(Incoming::PubComp(ack)) => Signal::PubComp(ack.pkid),
        Event::Incoming(Incoming::Publish(p)) => Signal::Message {
            id: p.pkid,
            qos: p.qos as u8,
            payload: p.payload.to_vec(),
            meta: json!({"topic":p.topic,"qos":p.qos as u8,"retain":p.retain,"dup":p.dup}),
        },
        _ => Signal::Other,
    })
}

async fn poll_v5(driver: &mut v5::EventLoop) -> Result<Signal> {
    use v5::{ConnectionError as Error, Event, Incoming, StateError};
    let event = match driver.poll().await {
        Ok(event) => event,
        Err(Error::ConnectionRefused(code)) => {
            return Err(format!("MQTT connection refused ({code:?})"));
        }
        Err(Error::MqttState(StateError::InvalidAlias { alias, max })) => {
            return Err(format!(
                "MQTT topic alias {alias} exceeds broker maximum {max}"
            ));
        }
        Err(
            Error::Timeout(_)
            | Error::Io(_)
            | Error::MqttState(
                StateError::Io(_) | StateError::ConnectionAborted | StateError::AwaitPingResp,
            ),
        ) => return Ok(Signal::Offline),
        Err(_) => return Err("MQTT 5 transport or protocol error".into()),
    };
    Ok(match event {
        Event::Outgoing(event) => Signal::Outgoing(event),
        Event::Incoming(Incoming::ConnAck(_)) => Signal::Connected,
        Event::Incoming(Incoming::SubAck(ack)) => {
            if ack.return_codes.is_empty()
                || !ack
                    .return_codes
                    .iter()
                    .all(|result| matches!(result, packet::SubscribeReasonCode::Success(_)))
            {
                return Err(format!(
                    "MQTT subscription refused ({:?})",
                    ack.return_codes
                ));
            }
            Signal::Subscribed
        }
        Event::Incoming(Incoming::UnsubAck(ack))
            if !matches!(
                ack.reasons.as_slice(),
                [packet::UnsubAckReason::Success | packet::UnsubAckReason::NoSubscriptionExisted]
            ) =>
        {
            return Err(format!("MQTT unsubscribe refused ({:?})", ack.reasons));
        }
        Event::Incoming(Incoming::PubAck(ack)) => {
            if !matches!(
                ack.reason,
                packet::PubAckReason::Success | packet::PubAckReason::NoMatchingSubscribers
            ) {
                return Err(format!("MQTT publish refused ({:?})", ack.reason));
            }
            Signal::PubAck(ack.pkid)
        }
        Event::Incoming(Incoming::PubRec(ack))
            if !matches!(
                ack.reason,
                packet::PubRecReason::Success | packet::PubRecReason::NoMatchingSubscribers
            ) =>
        {
            return Err(format!("MQTT publish refused ({:?})", ack.reason));
        }
        Event::Incoming(Incoming::PubComp(ack)) => {
            if ack.reason != packet::PubCompReason::Success {
                return Err(format!("MQTT publish failed ({:?})", ack.reason));
            }
            Signal::PubComp(ack.pkid)
        }
        Event::Incoming(Incoming::Publish(p)) => {
            let topic = std::str::from_utf8(&p.topic).map_err(|_| "Invalid MQTT topic encoding")?;
            let mut meta = json!({"topic":topic,"qos":p.qos as u8,"retain":p.retain,"dup":p.dup});
            if let Some(properties) = p.properties {
                meta["mqttProperties"] = props::received(properties);
            }
            Signal::Message {
                id: p.pkid,
                qos: p.qos as u8,
                payload: p.payload.to_vec(),
                meta,
            }
        }
        _ => Signal::Other,
    })
}

async fn disconnect(client: &Client, driver: &mut Driver) -> Result<()> {
    client.disconnect()?;
    while !matches!(poll(driver).await?, Signal::Outgoing(Outgoing::Disconnect)) {}
    Ok(())
}
