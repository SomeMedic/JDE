//! Local listeners act as independent peers. No credentials or external services.
use super::*;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;
use std::thread;
use tokio_tungstenite::tungstenite::{
    Message, accept, accept_hdr,
    handshake::server::{Request, Response},
};

fn listener() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    listener.set_nonblocking(true).unwrap();
    (listener, addr)
}

fn client(listener: &TcpListener) -> TcpStream {
    let start = Instant::now();
    loop {
        if let Ok((stream, _)) = listener.accept() {
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            stream
                .set_write_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            return stream;
        }
        assert!(
            start.elapsed() < Duration::from_secs(3),
            "missing connection"
        );
        thread::sleep(Duration::from_millis(2));
    }
}

fn request(mut req: Value, commands: &[Value]) -> (Result<Value>, Vec<Value>) {
    if req["timeoutMs"].is_null() {
        req["timeoutMs"] = json!(2500);
    }
    let (sender, receiver) = mpsc::channel();
    for command in commands {
        sender.send(command.clone()).unwrap();
    }
    let mut events = Vec::new();
    let reply = run(&req, &AtomicBool::new(false), &receiver, &mut |event| {
        events.push(event)
    });
    (reply, events)
}

#[test]
fn websocket_headers_subprotocol_initial_text_and_live_binary() {
    let (listener, addr) = listener();
    let peer = thread::spawn(move || {
        let mut ws = accept_hdr(
            client(&listener),
            |req: &Request, mut response: Response| {
                assert_eq!(req.uri().query(), Some("item=42"));
                assert_eq!(req.headers()["x-orbit-test"], "yes");
                assert_eq!(req.headers()["sec-websocket-protocol"], "chat");
                response
                    .headers_mut()
                    .insert("sec-websocket-protocol", "chat".parse().unwrap());
                Ok(response)
            },
        )
        .unwrap();
        assert_eq!(ws.read().unwrap(), Message::text("hello"));
        assert_eq!(ws.read().unwrap(), Message::binary(vec![0, 255]));
        ws.send(Message::Ping("ping".into())).unwrap();
        assert_eq!(ws.read().unwrap(), Message::Pong("ping".into()));
        ws.send(Message::binary(vec![0, 255])).unwrap();
        assert!(ws.read().unwrap().is_close());
    });
    let (reply, events) = request(
        json!({
            "protocol":"ws", "url":format!("ws://{addr}/?item=42"),
            "headers":{"X-Orbit-Test":"yes"}, "body":"hello",
            "options":{"subprotocol":"chat","maxMessages":1}
        }),
        &[json!({"action":"send","body":"AP8=","binary":true})],
    );
    peer.join().unwrap();
    let reply = reply.unwrap();
    assert_eq!(reply["status"], 101);
    assert_eq!(reply["headers"]["sec-websocket-protocol"], "chat");
    assert_eq!(reply["body"], "AP8=");
    assert_eq!(reply["bytes"], 2);
    assert_eq!(events[0]["kind"], "connected");
    assert_eq!(events[1]["encoding"], "base64");
}

#[test]
fn websocket_finish_issues_close() {
    let (listener, addr) = listener();
    let peer = thread::spawn(move || {
        let mut ws = accept(client(&listener)).unwrap();
        assert!(ws.read().unwrap().is_close());
    });
    let (reply, _) = request(
        json!({"protocol":"ws","url":format!("ws://{addr}")}),
        &[json!({"action":"finish"})],
    );
    peer.join().unwrap();
    assert_eq!(reply.unwrap()["messages"], 0);
}

#[test]
fn graphql_uses_ack_ping_operation_variables_and_completion() {
    let (listener, addr) = listener();
    let peer = thread::spawn(move || {
        let mut ws = accept_hdr(
            client(&listener),
            |req: &Request, mut response: Response| {
                let protocol = &req.headers()["sec-websocket-protocol"];
                assert_eq!(protocol, "graphql-transport-ws");
                response
                    .headers_mut()
                    .insert("sec-websocket-protocol", protocol.clone());
                Ok(response)
            },
        )
        .unwrap();
        let data =
            |message: Message| serde_json::from_slice::<Value>(&message.into_data()).unwrap();
        assert_eq!(
            data(ws.read().unwrap()),
            json!({"type":"connection_init","payload":{"client":"test"}})
        );
        ws.send(Message::text(r#"{"type":"ping"}"#)).unwrap();
        assert_eq!(data(ws.read().unwrap()), json!({"type":"pong"}));
        ws.send(Message::text(r#"{"type":"connection_ack"}"#))
            .unwrap();
        let subscribe = data(ws.read().unwrap());
        assert_eq!(
            subscribe,
            json!({"type":"subscribe","id":"1","payload":{
                "query":"subscription Test { count }","operationName":"Test","variables":{"n":5}
            }})
        );
        ws.send(Message::text(
            r#"{"type":"next","id":"1","payload":{"data":{"count":5}}}"#,
        ))
        .unwrap();
        assert_eq!(
            data(ws.read().unwrap()),
            json!({"type":"complete","id":"1"})
        );
    });
    let (reply, events) = request(
        json!({
            "protocol":"graphql-ws","url":format!("http://{addr}/graphql"),
            "body":"subscription Test { count }",
            "options":{"maxMessages":1,"operationName":"Test","variables":{"n":5},"connectionParams":{"client":"test"}}
        }),
        &[],
    );
    peer.join().unwrap();
    assert_eq!(reply.unwrap()["body"], r#"{"data":{"count":5}}"#);
    assert_eq!(events.len(), 2);
}

#[test]
fn socketio_engine_handshake_namespace_heartbeat_events_and_ack() {
    let (listener, addr) = listener();
    let peer = thread::spawn(move || {
        let mut ws = accept_hdr(client(&listener), |req: &Request, response: Response| {
            assert_eq!(req.uri().path(), "/socket.io/");
            assert_eq!(req.uri().query(), Some("a=1&EIO=4&transport=websocket"));
            Ok(response)
        })
        .unwrap();
        ws.send(Message::text(
            r#"0{"sid":"engine","pingInterval":25000,"pingTimeout":20000,"upgrades":[]}"#,
        ))
        .unwrap();
        assert_eq!(
            ws.read().unwrap(),
            Message::text(r#"40/chat,{"user":"test"}"#)
        );
        ws.send(Message::text(r#"40/chat,{"sid":"socket"}"#))
            .unwrap();
        assert_eq!(
            ws.read().unwrap(),
            Message::text(r#"42/chat,["hello",{"n":1}]"#)
        );
        ws.send(Message::text("2")).unwrap();
        assert_eq!(ws.read().unwrap(), Message::text("3"));
        ws.send(Message::text(r#"42/chat,7["reply","ok"]"#))
            .unwrap();
        assert_eq!(ws.read().unwrap(), Message::text("43/chat,7[]"));
        assert_eq!(ws.read().unwrap(), Message::text("41/chat,"));
    });
    let (reply, events) = request(
        json!({
            "protocol":"socketio","url":format!("http://{addr}/?a=1"),"body":r#"{"n":1}"#,
            "options":{"namespace":"/chat","event":"hello","auth":{"user":"test"},"maxMessages":1}
        }),
        &[],
    );
    peer.join().unwrap();
    assert_eq!(reply.unwrap()["body"], "ok");
    assert_eq!(events[1]["event"], "reply");
}

#[test]
fn cancellation_and_timeout_interrupt_incomplete_handshakes() {
    for cancel in [false, true] {
        let (listener, addr) = listener();
        let flag = Arc::new(AtomicBool::new(false));
        let peer_flag = flag.clone();
        let peer = thread::spawn(move || {
            let mut socket = client(&listener);
            if cancel {
                peer_flag.store(true, Ordering::Release);
            }
            let _ = socket.read_to_end(&mut Vec::new());
        });
        let start = Instant::now();
        let error = run(
            &json!({"protocol":"ws","url":format!("ws://{addr}"),
            "timeoutMs":if cancel {5000} else {200}}),
            &flag,
            &mpsc::channel().1,
            &mut |_| unreachable!(),
        )
        .unwrap_err();
        peer.join().unwrap();
        assert!(start.elapsed() < Duration::from_secs(2));
        assert_eq!(
            error,
            if cancel {
                "Cancelled"
            } else {
                "Request timed out"
            }
        );
    }
}

#[test]
fn rejects_bad_options_urls_headers_and_oversized_frames_before_connecting() {
    for (req, expected) in [
        (
            json!({"protocol":"ws","url":"ws://user@example.test/"}),
            "credentials",
        ),
        (
            json!({"protocol":"ws","url":"ws://example.test/","headers":{"Host":"other"}}),
            "Reserved",
        ),
        (
            json!({"protocol":"ws","url":"wss://example.test","body":"x".repeat(MAX_PAYLOAD+1)}),
            "256 KiB",
        ),
        (
            json!({"protocol":"ws","url":"wss://example.test","options":{"caCert":"not a CA"}}),
            "PEM",
        ),
        (
            json!({"protocol":"ws","url":"wss://example.test","options":{"maxMessages":-1}}),
            "maxMessages",
        ),
        (
            json!({"protocol":"mqtt","url":"mqtt://example.test","method":"SUBSCRIBE","options":{"topic":"bad/#/filter"}}),
            "filter",
        ),
        (
            json!({"protocol":"mqtt","url":"mqtt://example.test","method":"PUBLISH","options":{"topic":"abc","qos":3}}),
            "qos",
        ),
        (
            json!({"protocol":"kafka","url":"kafka://example.test","method":"PRODUCE","options":{"topic":"events"},"headers":{"Authorization":"inherited"}}),
            "HTTP headers",
        ),
        (
            json!({"protocol":"kafka","url":"kafka://example.test","method":"PRODUCE","options":{"topic":"events","compression":"other"}}),
            "compression",
        ),
        (
            json!({"protocol":"kafka","url":"kafka://example.test","method":"PRODUCE","options":{"topic":"events","keyBinary":true,"key":"!"}}),
            "base64",
        ),
        (
            json!({"protocol":"socketio","url":"ws://example.test","options":{"socketTransport":"other"}}),
            "polling",
        ),
        (
            json!({"protocol":"socketio","url":"ws://example.test?sid=foreign"}),
            "sid",
        ),
        (
            json!({"protocol":"kafka","url":"kafka://example.test","method":"CONSUME","options":{"topic":"events","offset":"-1"}}),
            "offset",
        ),
        (
            json!({"protocol":"kafka","url":"kafka://example.test","method":"PRODUCE","options":{"topic":"events","username":"user"}}),
            "kafkas",
        ),
    ] {
        let (reply, events) = request(req, &[]);
        assert!(events.is_empty());
        let error = reply.unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}

fn mqtt_read(stream: &mut impl Read, expected: u8) -> Vec<u8> {
    let mut header = [0; 2];
    stream.read_exact(&mut header).unwrap();
    assert_eq!(header[0], expected);
    assert!(header[1] < 128);
    let mut payload = vec![0; header[1] as usize];
    stream.read_exact(&mut payload).unwrap();
    payload
}

fn mqtt_connect(listener: &TcpListener) -> TcpStream {
    let mut stream = client(listener);
    let packet = mqtt_read(&mut stream, 0x10);
    assert_eq!(&packet[..7], b"\0\x04MQTT\x04");
    stream.write_all(&[0x20, 2, 0, 0]).unwrap();
    stream
}

#[test]
fn mqtt_v5_connect_will_publish_properties_and_qos_handshakes() {
    for qos in 0..=2 {
        let (listener, addr) = listener();
        let peer = thread::spawn(move || {
            let mut stream = client(&listener);
            let connect = mqtt_read(&mut stream, 0x10);
            assert_eq!(&connect[..10], b"\0\x04MQTT\x05\x2c\0\x14");
            assert!(connect.windows(5).any(|p| p == b"\x11\0\0\0\x1e"));
            assert!(connect.ends_with(b"\x05\x18\0\0\0\x04\0\x01w\0\x03bye"));
            stream.write_all(&[0x20, 3, 0, 0, 0]).unwrap();
            let publish = mqtt_read(&mut stream, 0x31 | (qos << 1));
            assert_eq!(&publish[..3], b"\0\x01a");
            let properties = &publish[if qos == 0 { 3 } else { 5 }..];
            assert_eq!(
                &properties[1..],
                b"\x02\0\0\0\x1e\x08\0\x01b\x09\0\x01\xff\x26\0\x01k\0\x01v\0\xff"
            );
            assert_eq!(usize::from(properties[0]), properties.len() - 3);
            if qos == 1 {
                stream
                    .write_all(&[0x40, 2, publish[3], publish[4]])
                    .unwrap();
            } else if qos == 2 {
                stream
                    .write_all(&[0x50, 2, publish[3], publish[4]])
                    .unwrap();
                assert_eq!(&mqtt_read(&mut stream, 0x62)[..2], &publish[3..5]);
                stream
                    .write_all(&[0x70, 2, publish[3], publish[4]])
                    .unwrap();
            }
            mqtt_read(&mut stream, 0xe0);
        });
        let (reply, _) = request(
            json!({"protocol":"mqtt","method":"PUBLISH","url":format!("mqtt://{addr}"),
            "body":"00 ff","options":{"topic":"a","qos":qos,"retain":true,"mqttFormat":"hex",
            "clientId":"orbit","cleanSession":false,"keepAlive":20,"mqttVersion":"5",
            "mqttWill":{"topic":"w","body":"bye","retain":true,"qos":1,"delayInterval":4},
            "mqttConnectProperties":{"sessionExpiryInterval":30},
            "mqttProperties":{"messageExpiryInterval":30,"userProperties":{"k":"v"},
            "responseTopic":"b","correlationData":"/w=="}}}),
            &[],
        );
        peer.join().unwrap();
        assert_eq!(
            reply.unwrap()["statusText"],
            if qos == 0 { "Sent" } else { "Acknowledged" }
        );
    }
}

#[test]
fn mqtt_v5_interactive_publish_and_incoming_metadata() {
    let (listener, addr) = listener();
    let peer = thread::spawn(move || {
        let mut stream = client(&listener);
        assert_eq!(&mqtt_read(&mut stream, 0x10)[..7], b"\0\x04MQTT\x05");
        stream.write_all(&[0x20, 3, 0, 0, 0]).unwrap();
        let sub = mqtt_read(&mut stream, 0x82);
        assert_eq!(&sub[2..], b"\0\0\x01a\0");
        stream.write_all(&[0x90, 4, sub[0], sub[1], 0, 0]).unwrap();
        let publish = mqtt_read(&mut stream, 0x33);
        assert_eq!(&publish[5..], b"\x02\x01\x01hi");
        stream
            .write_all(&[0x40, 2, publish[3], publish[4]])
            .unwrap();
        stream
            .write_all(b"\x31\x11\0\x01a\x0b\x09\0\x01\xff\x26\0\x01k\0\x01vhi")
            .unwrap();
        mqtt_read(&mut stream, 0xe0);
    });
    let (reply, events) = request(
        json!({"protocol":"mqtt","method":"SUBSCRIBE","url":format!("mqtt://{addr}"),
        "options":{"topic":"a","mqttVersion":"5","maxMessages":1}}),
        &[
            json!({"action":"send","topic":"b","body":"aGk=","mqttFormat":"base64",
          "qos":1,"retain":true,"mqttProperties":{"payloadFormatIndicator":1}}),
        ],
    );
    peer.join().unwrap();
    let reply = reply.unwrap();
    assert_eq!(reply["body"], "hi");
    assert_eq!(events[1]["mqttProperties"]["correlationData"], "/w==");
    assert_eq!(
        reply["mqttProperties"]["userProperties"],
        json!([["k", "v"]])
    );
}

#[test]
fn mqtt_v5_negative_puback_is_not_a_success() {
    let (listener, addr) = listener();
    let peer = thread::spawn(move || {
        let mut stream = client(&listener);
        mqtt_read(&mut stream, 0x10);
        stream.write_all(&[0x20, 3, 0, 0, 0]).unwrap();
        let publish = mqtt_read(&mut stream, 0x32);
        stream
            .write_all(&[0x40, 4, publish[3], publish[4], 0x87, 0])
            .unwrap();
        // Keep the connection alive until the peer processes the refusal.
        assert_eq!(stream.read(&mut [0]).unwrap(), 0);
    });
    let (reply, _) = request(
        json!({"protocol":"mqtt","method":"PUBLISH","url":format!("mqtt://{addr}"),
        "options":{"topic":"a","mqttVersion":"5","qos":1}}),
        &[],
    );
    peer.join().unwrap();
    let error = reply.unwrap_err();
    assert!(error.contains("NotAuthorized"), "{error}");
}

#[test]
fn mqtt_reconnect_restores_subscriptions_without_replaying_messages() {
    let (listener, addr) = listener();
    let peer = thread::spawn(move || {
        let mut stream = mqtt_connect(&listener);
        for filter in [b"\x00\x01a\x00", b"\x00\x01b\x01"] {
            let sub = mqtt_read(&mut stream, 0x82);
            assert_eq!(&sub[2..], filter);
            stream.write_all(&[0x90, 3, sub[0], sub[1], 0]).unwrap();
        }
        let sent = mqtt_read(&mut stream, 0x32);
        assert!(sent.ends_with(b"once"));
        drop(stream); // No PUBACK, delivery remains unknown.
        let mut stream = mqtt_connect(&listener);
        let sub = mqtt_read(&mut stream, 0x82);
        assert_eq!(&sub[2..], b"\0\x01a\0\0\x01b\x01");
        stream.write_all(&[0x90, 4, sub[0], sub[1], 0, 1]).unwrap();
        stream.write_all(b"\x30\x05\0\x01bhi").unwrap();
        mqtt_read(&mut stream, 0xe0);
    });
    let (reply, events) = request(
        json!({"protocol":"mqtt","method":"SUBSCRIBE","url":format!("mqtt://{addr}"),
        "options":{"topic":"a","autoReconnect":true,"maxMessages":1}}),
        &[
            json!({"action":"subscribe","topic":"b","qos":1}),
            json!({"action":"send","topic":"a","qos":1,"body":"once"}),
        ],
    );
    peer.join().unwrap();
    assert_eq!(reply.unwrap()["body"], "hi");
    assert!(events.iter().any(|e| e["body"] == "MQTT · reconnecting"));
}

#[test]
fn mqtt_reconnect_is_opt_in_and_stops_on_finish() {
    for auto in [false, true] {
        let (listener, addr) = listener();
        let peer = thread::spawn(move || {
            let mut stream = mqtt_connect(&listener);
            mqtt_read(&mut stream, 0x30);
        });
        let (reply, _) = request(
            json!({"protocol":"mqtt","method":"CONNECT","url":format!("mqtt://{addr}"),
            "options":{"autoReconnect":auto}}),
            &[
                json!({"action":"send","topic":"a","body":"hello"}),
                json!({"action":"finish"}),
            ],
        );
        peer.join().unwrap();
        if auto {
            assert_eq!(reply.unwrap()["statusText"], "Disconnected");
        } else {
            assert!(reply.unwrap_err().contains("connection lost"));
        }
    }
}

#[test]
fn mqtt_rejects_invalid_formats_and_properties_before_connecting() {
    for (options, reason) in [
        (json!({"mqttVersion":"5","keepAlive":4}), "keepAlive"),
        (
            json!({"mqttVersion":"3.1.1","mqttProperties":{"topicAlias":1}}),
            "version 5",
        ),
        (
            json!({"mqttVersion":"5","mqttProperties":{"topicAlias":0}}),
            "topicAlias",
        ),
        (
            json!({"mqttVersion":"5","mqttProperties":{"correlationData":"&"}}),
            "base64",
        ),
        (
            json!({"mqttVersion":"5","mqttProperties":{"responseTopic":"a/+"}}),
            "response topic",
        ),
        (
            json!({"mqttVersion":"5","mqttConnectProperties":{"receiveMaximum":0}}),
            "receiveMaximum",
        ),
        (
            json!({"mqttVersion":"5","mqttWill":{"topic":"#"}}),
            "Last Will",
        ),
        (json!({"mqttVersion":"5","mqttFormat":"json"}), "JSON"),
        (json!({"mqttVersion":"5","mqttFormat":"hex"}), "hexadecimal"),
        (json!({"mqttVersion":"5","cleanSession":false}), "client ID"),
    ] {
        let mut req = json!({"protocol":"mqtt","method":"PUBLISH","url":"mqtt://127.0.0.1:1",
            "options":options,"body":"not-json"});
        req["options"]["topic"] = json!("a");
        let (reply, events) = request(req, &[]);
        let error = reply.unwrap_err();
        assert!(error.contains(reason), "{error}");
        assert!(events.is_empty());
    }
}

#[test]
fn mqtt_publish_waits_for_each_qos_handshake() {
    for qos in 0..=2 {
        let (listener, addr) = listener();
        let peer = thread::spawn(move || {
            let mut stream = mqtt_connect(&listener);
            let publish = mqtt_read(&mut stream, 0x31 | (qos << 1));
            assert_eq!(&publish[..3], b"\0\x01a");
            assert!(publish.ends_with(b"hello"));
            if qos == 1 {
                stream
                    .write_all(&[0x40, 2, publish[3], publish[4]])
                    .unwrap();
            } else if qos == 2 {
                stream
                    .write_all(&[0x50, 2, publish[3], publish[4]])
                    .unwrap();
                assert_eq!(mqtt_read(&mut stream, 0x62), &publish[3..5]);
                stream
                    .write_all(&[0x70, 2, publish[3], publish[4]])
                    .unwrap();
            }
            assert!(mqtt_read(&mut stream, 0xe0).is_empty());
        });
        let (reply, _) = request(
            json!({"protocol":"mqtt","method":"PUBLISH","url":format!("mqtt://{addr}"),
            "body":"hello","options":{"topic":"a","qos":qos,"retain":true}}),
            &[],
        );
        peer.join().unwrap();
        assert_eq!(
            reply.unwrap()["statusText"],
            if qos == 0 { "Sent" } else { "Acknowledged" }
        );
    }
}

#[test]
fn mqtt_live_subscribe_publish_unsubscribe_receive_binary() {
    let (listener, addr) = listener();
    let peer = thread::spawn(move || {
        let mut stream = mqtt_connect(&listener);
        for expected in [b"\x00\x01a\x00", b"\x00\x01b\x00"] {
            let sub = mqtt_read(&mut stream, 0x82);
            assert_eq!(&sub[2..], expected);
            stream.write_all(&[0x90, 3, sub[0], sub[1], 0]).unwrap();
        }
        assert_eq!(mqtt_read(&mut stream, 0x30), b"\0\x01bhi");
        let unsub = mqtt_read(&mut stream, 0xa2);
        assert_eq!(&unsub[2..], b"\0\x01b");
        stream
            .write_all(&[0xb0, 2, unsub[0], unsub[1], 0x30, 5, 0, 1, b'a', 255, 0])
            .unwrap();
        assert!(mqtt_read(&mut stream, 0xe0).is_empty());
    });
    let (reply, events) = request(
        json!({"protocol":"mqtt","method":"SUBSCRIBE","url":format!("mqtt://{addr}"),
        "options":{"topic":"a","maxMessages":1}}),
        &[
            json!({"action":"subscribe","topic":"b"}),
            json!({"action":"send","topic":"b","body":"hi"}),
            json!({"action":"unsubscribe","topic":"b"}),
        ],
    );
    peer.join().unwrap();
    assert_eq!(reply.unwrap()["body"], "/wA=");
    assert_eq!(events[1]["topic"], "a");
}

// Minimal single-partition Kafka peer. Respond to ApiVersions v3, Metadata v0,
// Produce v3 and Fetch v4. Return the actual record batch written by the client
// to validate checksum, headers, key, payload, offset and timestamp together.
fn kafka_read(stream: &mut impl Read, api: i16, version: i16) -> Vec<u8> {
    let mut size = [0; 4];
    stream.read_exact(&mut size).unwrap();
    let size = u32::from_be_bytes(size) as usize;
    assert!((8..8192).contains(&size));
    let mut message = vec![0; size];
    stream.read_exact(&mut message).unwrap();
    assert_eq!(&message[..2], &api.to_be_bytes());
    assert_eq!(&message[2..4], &version.to_be_bytes());
    message
}

fn kafka_reply(stream: &mut impl Write, request: &[u8], data: &[u8]) {
    stream
        .write_all(&((data.len() + 4) as u32).to_be_bytes())
        .unwrap();
    stream.write_all(&request[4..8]).unwrap();
    stream.write_all(data).unwrap();
}

fn kafka_partition(listener: &TcpListener, consume: bool) -> TcpStream {
    let mut metadata = vec![];
    metadata.extend_from_slice(&1_i32.to_be_bytes()); // broker count
    metadata.extend_from_slice(&1_i32.to_be_bytes()); // broker ID
    metadata.extend_from_slice(b"\0\x09127.0.0.1");
    metadata.extend_from_slice(&i32::from(listener.local_addr().unwrap().port()).to_be_bytes());
    metadata.extend_from_slice(&1_i32.to_be_bytes()); // topic count
    metadata.extend_from_slice(b"\0\0\0\x04demo");
    metadata.extend_from_slice(&1_i32.to_be_bytes()); // partition count
    metadata.extend_from_slice(&0_i16.to_be_bytes()); // no error
    for value in [0_i32, 1, 1, 1, 1, 1] {
        // partition 0, leader 1, replica 1, in-sync replica 1
        metadata.extend_from_slice(&value.to_be_bytes());
    }
    let connect = || {
        let mut stream = client(listener);
        stream.set_nodelay(true).unwrap();
        let versions = kafka_read(&mut stream, 18, 3);
        let mut response = vec![0, 0, 4];
        for (api, version) in [(0, 3), (1, 4), (3, 0)] {
            response.extend_from_slice(&[0, api, 0, version, 0, version, 0]);
        }
        response.extend_from_slice(&[0; 5]); // throttle and tagged fields
        kafka_reply(&mut stream, &versions, &response);
        let req = kafka_read(&mut stream, 3, 0);
        kafka_reply(&mut stream, &req, &metadata);
        stream
    };
    let mut bootstrap = connect();
    if consume {
        let list = kafka_read(&mut bootstrap, 3, 0);
        // Preflight asks for the list of existing topics, never for a new name.
        assert!(!list.windows(4).any(|w| w == b"demo"));
        kafka_reply(&mut bootstrap, &list, &metadata);
    }
    connect()
}

#[test]
fn kafka_produce_and_read_the_same_record_without_a_consumer_group() {
    for (codec, attributes) in [("none", 0), ("gzip", 1), ("snappy", 2)] {
        let (listener, addr) = listener();
        let peer = thread::spawn(move || {
            let mut producer = kafka_partition(&listener, false);
            let produce = kafka_read(&mut producer, 0, 3);
            assert_eq!(&produce[10..16], b"custom");
            let topic = produce.windows(6).position(|w| w == b"\0\x04demo").unwrap();
            let batch = &produce[topic + 6 + 8..];
            assert_eq!(
                u32::from_be_bytes(batch[..4].try_into().unwrap()) as usize,
                batch.len() - 4
            );
            // Bytes after the 4-byte length, batch offsets, magic and checksum.
            assert_eq!(batch[26] & 7, attributes);
            let mut partition = vec![
                0, 0, 0, 1, 0, 4, b'd', b'e', b'm', b'o', 0, 0, 0, 1, 0, 0, 0, 0, 0, 0,
            ];
            let mut ack = partition.clone();
            ack.extend_from_slice(&0_i64.to_be_bytes());
            ack.extend_from_slice(&(-1_i64).to_be_bytes());
            ack.extend_from_slice(&0_i32.to_be_bytes());
            kafka_reply(&mut producer, &produce, &ack);

            let mut consumer = kafka_partition(&listener, true);
            let fetch = kafka_read(&mut consumer, 1, 4);
            let mut data = vec![0; 4]; // throttle
            data.append(&mut partition);
            data.extend_from_slice(&1_i64.to_be_bytes()); // high watermark
            data.extend_from_slice(&1_i64.to_be_bytes()); // last stable
            data.extend_from_slice(&0_i32.to_be_bytes()); // aborted transactions
            data.extend_from_slice(batch);
            kafka_reply(&mut consumer, &fetch, &data);
        });
        // A bad payload or a stale link must not block Produce or Fetch.
        let schema = |ty: &str| {
            json!({"asyncapi":"3.0.0","channels":{"events":{"address":"demo",
            "messages":{"post":{"payload":{"type":ty}}}}}})
            .to_string()
        };
        let (send_schema, read_schema, sent, received) = match codec {
            "gzip" => (schema("integer"), schema("string"), "valid", "invalid"),
            "snappy" => (schema("string"), schema("integer"), "invalid", "valid"),
            _ => (String::new(), "stale".into(), "", "unvalidated"),
        };
        let (reply, _) = request(
            json!({"protocol":"kafka","url":format!("kafka://{addr}"),
        "method":"PRODUCE","options":{"compression":codec,"clientId":"custom","topic":"demo","key":if codec=="gzip" {"AP8="} else {"key"},"keyBinary":codec=="gzip","recordHeaders":{"marker":"yes"},"asyncApi":send_schema},"body":"123"}),
            &[],
        );
        let reply = reply.unwrap();
        assert_eq!(reply["offset"], 0);
        assert_eq!(
            reply["schemaValidation"]["status"]
                .as_str()
                .unwrap_or_default(),
            sent
        );
        let (reply, events) = request(
            json!({"protocol":"kafka","url":format!("kafka://{addr}"),
        "method":"CONSUME","options":{"topic":"demo","offset":0,"maxMessages":1,"asyncApi":read_schema}}),
            &[],
        );
        peer.join().unwrap();
        let reply = reply.unwrap();
        assert_eq!(reply["body"], "123");
        assert_eq!(reply["schemaValidation"]["status"], received);
        assert_eq!(events[1]["schemaValidation"]["status"], received);
        if codec == "gzip" {
            assert_eq!(reply["key"], "AP8=");
            assert_eq!(reply["keyEncoding"], "base64");
        } else {
            assert_eq!(reply["key"], "key");
        }
        assert_eq!(reply["recordHeadersBase64"]["marker"], "eWVz");
        assert_eq!(events[1]["offset"], 0);
        assert_eq!(events[1]["highWatermark"], 1);
    }
}

#[test]
fn mqtt_refused_subscription_does_not_report_success() {
    let (listener, addr) = listener();
    let peer = thread::spawn(move || {
        let mut stream = mqtt_connect(&listener);
        let sub = mqtt_read(&mut stream, 0x82);
        stream.write_all(&[0x90, 3, sub[0], sub[1], 0x80]).unwrap();
        let _ = stream.read(&mut [0]);
    });
    let (reply, events) = request(
        json!({"protocol":"mqtt","url":format!("mqtt://{addr}"),
        "method":"SUBSCRIBE","options":{"topic":"private"}}),
        &[],
    );
    peer.join().unwrap();
    assert_eq!(reply.unwrap_err(), "MQTT subscription refused");
    assert!(events.is_empty());
}

#[test]
fn graphql_reports_operation_errors_as_errors_and_preserves_payload() {
    let (listener, addr) = listener();
    let peer = thread::spawn(move || {
        let mut ws = accept_hdr(
            client(&listener),
            |req: &Request, mut response: Response| {
                let protocol = &req.headers()["sec-websocket-protocol"];
                response
                    .headers_mut()
                    .insert("sec-websocket-protocol", protocol.clone());
                Ok(response)
            },
        )
        .unwrap();
        assert!(ws.read().unwrap().is_text());
        ws.send(Message::text(r#"{"type":"connection_ack"}"#))
            .unwrap();
        assert!(ws.read().unwrap().is_text());
        ws.send(Message::text(
            r#"{"type":"error","id":"1","payload":[{"message":"unknown field"}]}"#,
        ))
        .unwrap();
        assert!(ws.read().unwrap().is_close());
    });
    let (reply, _) = request(
        json!({"protocol":"graphql-ws","url":format!("ws://{addr}"),
        "body":r#"{"query":"subscription { missing }"}"#}),
        &[],
    );
    peer.join().unwrap();
    let reply = reply.unwrap();
    assert_eq!(reply["status"], 400);
    assert_eq!(reply["body"], r#"[{"message":"unknown field"}]"#);
}

#[test]
fn escaped_or_oversized_messages_never_reach_the_view() {
    let (_sender, input) = mpsc::channel();
    let cancel = AtomicBool::new(false);
    let mut session = Session {
        input: &input,
        cancel: &cancel,
        emit: &mut |_| unreachable!(),
        start: Instant::now(),
        count: 0,
        limit: 0,
        bytes: 0,
        last: json!({}),
    };
    assert!(
        session
            .message(&vec![0; MAX_PAYLOAD + 1], true, json!({}))
            .is_err()
    );
    assert!(
        session
            .message(&vec![0; MAX_PAYLOAD], false, json!({}))
            .is_err()
    );
    session.bytes = MAX_TOTAL;
    assert!(session.message(b"small", false, json!({})).is_err());
    session.bytes = 0;
    session.count = MAX_MESSAGES;
    assert!(session.message(b"small", false, json!({})).is_err());
}

// The disposable test key stays in memory. OpenSSL writes the PEM pair down
// a local pipe. No network service, on-disk key or platform trust change.
#[cfg(unix)]
#[test]
#[ignore = "requires OpenSSL 3 with /dev/stdout"]
fn tls_checks_trust_and_transmits_broker_authentication_inside_tls() {
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject};
    use rustls::{ServerConfig, ServerConnection, StreamOwned};

    let output = std::process::Command::new("openssl")
        .args([
            "req",
            "-x509",
            "-newkey",
            "ec",
            "-pkeyopt",
            "ec_paramgen_curve:prime256v1",
            "-nodes",
            "-subj",
            "/CN=Orbit",
            "-addext",
            "subjectAltName=IP:127.0.0.1",
            "-addext",
            "basicConstraints=critical,CA:FALSE",
            "-days",
            "1",
            "-keyout",
            "/dev/stdout",
        ])
        .output()
        .unwrap();
    assert!(output.status.success());
    let cert = CertificateDer::from_pem_slice(&output.stdout).unwrap();
    let key = PrivateKeyDer::from_pem_slice(&output.stdout).unwrap();
    let pem = std::str::from_utf8(&output.stdout).unwrap();
    let ca = &pem[pem.find("-----BEGIN CERTIFICATE-----").unwrap()..];
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let config = Arc::new(
        ServerConfig::builder_with_provider(Arc::new(provider))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![cert], key)
            .unwrap(),
    );
    for scheme in ["unknown-ca", "wss", "https", "mqtts", "kafkas"] {
        let (listener, addr) = listener();
        let config = config.clone();
        let peer = thread::spawn(move || {
            let mut socket =
                StreamOwned::new(ServerConnection::new(config).unwrap(), client(&listener));
            match scheme {
                "unknown-ca" => {
                    let mut byte = [0];
                    assert!(socket.read_exact(&mut byte).is_err());
                }
                "wss" => {
                    let mut ws = accept(socket).unwrap();
                    ws.send(Message::text("trusted")).unwrap();
                    assert!(ws.read().unwrap().is_close());
                }
                "https" => {
                    let mut request = Vec::new();
                    while !request.ends_with(b"\r\n\r\n") {
                        assert!(request.len() < 8192);
                        let mut byte = [0];
                        socket.read_exact(&mut byte).unwrap();
                        request.push(byte[0]);
                    }
                    let headers = String::from_utf8(request).unwrap().to_lowercase();
                    assert!(headers.contains("authorization: probe"));
                    assert!(headers.contains("transport=polling"));
                    socket
                        .write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n")
                        .unwrap();
                    socket.flush().unwrap();
                }
                "mqtts" => {
                    let connect = mqtt_read(&mut socket, 0x10);
                    assert!(connect.ends_with(b"\x00\x04demo\x00\x05probe"));
                    socket.write_all(&[0x20, 2, 0, 0]).unwrap();
                    let _ = mqtt_read(&mut socket, 0x30);
                    let _ = mqtt_read(&mut socket, 0xe0);
                }
                "kafkas" => {
                    let versions = kafka_read(&mut socket, 18, 3);
                    kafka_reply(
                        &mut socket,
                        &versions,
                        &[
                            0, 0, 3, 0, 17, 0, 1, 0, 1, 0, 0, 36, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
                        ],
                    );
                    let handshake = kafka_read(&mut socket, 17, 1);
                    assert!(handshake.ends_with(b"PLAIN"));
                    kafka_reply(&mut socket, &handshake, b"\0\0\0\0\0\x01\0\x05PLAIN");
                    let auth = kafka_read(&mut socket, 36, 0);
                    assert!(auth.ends_with(b"\0demo\0probe"));
                    kafka_reply(&mut socket, &auth, &[0, 58, 255, 255, 0, 0, 0, 0]); // rejected
                }
                _ => unreachable!(),
            }
        });
        let req = match scheme {
            "unknown-ca" => json!({"protocol":"ws","url":format!("wss://{addr}")}),
            "wss" => {
                json!({"protocol":"ws","url":format!("wss://{addr}"),"options":{"caCert":ca,"maxMessages":1}})
            }
            "https" => json!({"protocol":"socketio","url":format!("wss://{addr}"),
                "headers":{"Authorization":"probe"},"options":{"caCert":ca,"socketTransport":"polling"}}),
            "mqtts" => json!({"protocol":"mqtt","url":format!("mqtts://{addr}"),"method":"PUBLISH",
                "options":{"caCert":ca,"username":"demo","password":"probe","topic":"a"}}),
            _ => json!({"protocol":"kafka","url":format!("kafkas://{addr}"),"method":"PRODUCE",
                "options":{"caCert":ca,"username":"demo","password":"probe","topic":"a"}}),
        };
        let (reply, events) = request(req, &[]);
        peer.join().unwrap();
        match scheme {
            "wss" => assert_eq!(reply.unwrap()["body"], "trusted"),
            "https" => assert_eq!(
                reply.unwrap_err(),
                "Socket.IO polling refused (403 Forbidden)"
            ),
            "mqtts" => assert_eq!(reply.unwrap()["status"], 200),
            _ => {
                let error = reply.unwrap_err();
                assert!(!error.contains("probe"));
                assert!(events.is_empty());
            }
        }
    }
}

#[test]
fn mqtt_completes_qos_two_before_disconnect_at_the_message_limit() {
    let (listener, addr) = listener();
    let peer = thread::spawn(move || {
        let mut stream = mqtt_connect(&listener);
        let sub = mqtt_read(&mut stream, 0x82);
        stream.write_all(&[0x90, 3, sub[0], sub[1], 2]).unwrap();
        stream
            .write_all(&[0x34, 6, 0, 1, b'a', 0, 28, b'v'])
            .unwrap();
        assert_eq!(mqtt_read(&mut stream, 0x50), [0, 28]);
        stream.write_all(&[0x62, 2, 0, 28]).unwrap();
        assert_eq!(mqtt_read(&mut stream, 0x70), [0, 28]);
        assert!(mqtt_read(&mut stream, 0xe0).is_empty());
    });
    let (reply, _) = request(
        json!({"protocol":"mqtt","url":format!("mqtt://{addr}"),
        "method":"SUBSCRIBE","options":{"topic":"a","qos":2,"maxMessages":1}}),
        &[],
    );
    peer.join().unwrap();
    let reply = reply.unwrap();
    assert_eq!(reply["body"], "v");
    assert_eq!(reply["qos"], 2);
}

fn with_webhook(
    mut request: Value,
    client: impl FnOnce(std::net::SocketAddr, &mpsc::Sender<Value>, &AtomicBool),
) -> (Result<Value>, Vec<Value>) {
    let (sender, receiver) = mpsc::channel();
    let (output, events) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    request["protocol"] = json!("webhook");
    request["timeoutMs"] = json!(4000);
    let server = thread::spawn(move || {
        run(&request, &flag, &receiver, &mut |event| {
            output.send(event).unwrap()
        })
    });
    let event = events.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(event["kind"], "connected");
    let url = Url::parse(event["url"].as_str().unwrap()).unwrap();
    assert_eq!(url.host_str(), Some("127.0.0.1"));
    assert!(url.port().unwrap() >= 1024);
    let address = std::net::SocketAddr::from(([127, 0, 0, 1], url.port().unwrap()));
    client(address, &sender, &cancel);
    let result = server.join().unwrap();
    assert!(TcpStream::connect_timeout(&address, Duration::from_millis(100)).is_err());
    (result, events.try_iter().collect())
}

fn send_http(addr: std::net::SocketAddr, request: &str) -> String {
    let mut socket = TcpStream::connect_timeout(&addr, Duration::from_secs(1)).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    socket.write_all(request.as_bytes()).unwrap();
    let mut response = String::new();
    socket.read_to_string(&mut response).unwrap();
    response
}

#[test]
fn webhook_rejects_nonlocal_endpoints_privileged_ports_and_missing_secrets_before_listening() {
    for url in [
        "http://0.0.0.0:0/",
        "http://[::]:0/",
        "http://127.0.0.2:4000/",
        "https://localhost:5000/",
        "http://localhost:80/",
        "http://localhost:443/",
        "http://localhost/",
        "http://localhost:0/path?token=x",
        "http://localhost.example.test:5000/",
        "http://127.1:5000/",
        "http://user@localhost:5000/",
    ] {
        let (reply, events) = request(json!({"protocol":"webhook","url":url,"timeoutMs":40}), &[]);
        assert!(reply.is_err() && events.is_empty(), "{url}");
    }
    for options in [
        json!({"requireSignature":true}),
        json!({"signatureHeader":"bad header"}),
        json!({"responseStatus":100}),
        json!({"responseStatus":204}),
    ] {
        let (reply, events) = request(
            json!({"protocol":"webhook","url":"http://localhost:0/",
            "body":"response", "options":options,"timeoutMs":40}),
            &[],
        );
        assert!(reply.is_err() && events.is_empty());
    }
}

#[test]
fn webhook_checks_hmac_on_chunked_bytes_and_redacts_authentication_before_emitting() {
    // RFC 4231 test case 1. This is a public test vector.
    let tag = "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7";
    let (reply, events) = with_webhook(
        json!({
            "url":"http://localhost:0/inbox","body":"accepted","options":{
                "maxMessages":1,"responseStatus":202,"hmacSecret":"\u{b}".repeat(20)
            }
        }),
        |addr, _, _| {
            let header = format!("POST /inbox HTTP/1.1\r\nHost: {addr}\r\n");
            for (bad, body) in [
                (String::new(), "Hi There"),
                ("X-Hub-Signature-256: sha256=abcd\r\n".into(), "Hi There"),
                (
                    format!("X-Hub-Signature-256: sha256={tag}\r\n"),
                    "Hi There!",
                ),
                (
                    format!("X-Hub-Signature-256: {tag}\r\nX-Hub-Signature-256: {tag}\r\n"),
                    "Hi There",
                ),
            ] {
                let response = send_http(
                    addr,
                    &format!("{header}{bad}Content-Length: {}\r\n\r\n{body}", body.len()),
                );
                assert!(response.starts_with("HTTP/1.1 401"), "{response}");
            }
            let signed = format!(
                "{header}X-Hub-Signature-256: sha256={tag}\r\nAuthorization: private-value\r\nCookie: sid=private-value\r\nX-Private: private-value\r\nContent-Type: text/plain\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nHi \r\n5\r\nThere\r\n0\r\n\r\n"
            );
            let response = send_http(addr, &signed);
            assert!(response.starts_with("HTTP/1.1 202"));
            assert!(response.ends_with("\r\n\r\naccepted"));
        },
    );
    let reply = reply.unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["body"], "Hi There");
    assert_eq!(events[0]["signatureVerified"], true);
    assert_eq!(events[0]["headers"]["content-type"], "text/plain");
    assert_eq!(reply["responseStatus"], 202);
    for header in [
        "x-hub-signature-256",
        "authorization",
        "cookie",
        "x-private",
    ] {
        assert_eq!(events[0]["headers"][header], "[redacted]");
        assert_eq!(reply["headers"][header], "[redacted]");
    }
    assert!(!reply.to_string().contains("private-value"));
}

#[test]
fn webhook_rejects_wrong_authority_path_method_and_size_then_finishes() {
    let (reply, events) = with_webhook(
        json!({"url":"http://127.0.0.1:0/hook","method":"PUT"}),
        |addr, sender, _| {
            for (status, head) in [
                (403, "PUT /hook HTTP/1.1\r\nHost: example.test".to_owned()),
                (
                    403,
                    format!("PUT /hook HTTP/1.1\r\nHost: {addr}\r\nOrigin: https://example.test"),
                ),
                (404, format!("PUT /different HTTP/1.1\r\nHost: {addr}")),
                (405, format!("GET /hook HTTP/1.1\r\nHost: {addr}")),
                (
                    413,
                    format!(
                        "PUT /hook HTTP/1.1\r\nHost: {addr}\r\nContent-Length: {}",
                        MAX_PAYLOAD + 1
                    ),
                ),
                (
                    200,
                    format!(
                        "PUT /hook?token=hidden HTTP/1.1\r\nHost: localhost:{}\r\nContent-Length: 0",
                        addr.port()
                    ),
                ),
            ] {
                let response = send_http(addr, &format!("{head}\r\n\r\n"));
                assert!(
                    response.starts_with(&format!("HTTP/1.1 {status}")),
                    "{response}"
                );
            }
            sender.send(json!({"action":"finish"})).unwrap();
        },
    );
    assert_eq!(reply.unwrap()["messages"], 1);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["path"], "/hook");
    assert_eq!(events[0]["signatureVerified"], false);
    assert!(!events[0].to_string().contains("hidden"));
}

#[test]
fn webhook_cancel_releases_the_listener_with_an_incomplete_request() {
    let start = Instant::now();
    let (reply, events) = with_webhook(
        json!({"url":"http://127.0.0.1:0/hook"}),
        |addr, _, cancel| {
            let mut stream = TcpStream::connect(addr).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(1)))
                .unwrap();
            stream
                .write_all(
                    format!("POST /hook HTTP/1.1\r\nHost: {addr}\r\nContent-Length: 2\r\n\r\nx")
                        .as_bytes(),
                )
                .unwrap();
            cancel.store(true, Ordering::Release);
            let _ = stream.read(&mut [0]);
        },
    );
    assert_eq!(reply.unwrap_err(), "Cancelled");
    assert!(events.is_empty());
    assert!(start.elapsed() < Duration::from_secs(2));
}

fn socketio_http(listener: &TcpListener, transport: &str, body: Option<&str>) -> TcpStream {
    let mut socket = client(listener);
    let mut header = Vec::new();
    while !header.ends_with(b"\r\n\r\n") {
        assert!(header.len() < 8192);
        let mut byte = [0];
        socket.read_exact(&mut byte).unwrap();
        header.push(byte[0]);
    }
    let header = String::from_utf8(header).unwrap();
    let method = if body.is_some() { "POST" } else { "GET" };
    assert_eq!(
        header.lines().next().unwrap(),
        format!("{method} /socket.io/?item=42&EIO=4&transport={transport} HTTP/1.1")
    );
    let header = header.to_lowercase();
    assert!(header.contains("x-orbit-test: yes"));
    if let Some(expected) = body {
        assert!(header.contains("content-type: text/plain"));
        assert!(header.contains(&format!("content-length: {}\r\n", expected.len())));
        let mut bytes = vec![0; expected.len()];
        socket.read_exact(&mut bytes).unwrap();
        assert_eq!(bytes, expected.as_bytes());
    }
    socket
}

fn socketio_response(mut socket: TcpStream, status: &str, data: &str) {
    write!(socket,"HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{data}",data.len()).unwrap();
}

#[test]
fn socketio_retries_only_the_upgrade_with_polling_and_filters_named_events() {
    let (listener, addr) = listener();
    let peer = thread::spawn(move || {
        let open = |transport| socketio_http(&listener, transport, None);
        socketio_response(open("websocket"), "400 Bad Request", "");
        socketio_response(
            open("polling"),
            "200 OK",
            r#"0{"sid":"engine","maxPayload":4096}"#,
        );
        let url = "polling&sid=engine";
        let post = |body: &str| {
            socketio_response(socketio_http(&listener, url, Some(body)), "200 OK", "ok")
        };
        post(r#"40/chat,{"user":"demo"}"#);
        socketio_response(open(url), "200 OK", r#"40/chat,{"sid":"client"}"#);
        post(r#"42/chat,1["open",{"n":1}]"#);
        let frames = [
            "2",
            r#"42/chat,["hidden",false]"#,
            r#"43/chat,1["accepted"]"#,
            r#"42/chat,6["message","text"]"#,
        ]
        .join("\x1e");
        socketio_response(open(url), "200 OK", &frames);
        post("3");
        post("43/chat,6[]");
        post("41/chat,\x1e1");
    });
    let (reply, events) = request(
        json!({
            "protocol":"socketio","url":format!("ws://{addr}/?item=42"),
            "headers":{"X-Orbit-Test":"yes"},"body":r#"{"n":1}"#,
            "options":{"namespace":"/chat","event":"open","listen":"notice, message","ack":true,
                "auth":{"user":"demo"},"maxMessages":2}
        }),
        &[],
    );
    peer.join().unwrap();
    let reply = reply.unwrap();
    assert_eq!(reply["status"], 200);
    assert_eq!(reply["transport"], "polling");
    assert_eq!(reply["pendingAcks"], 0);
    assert_eq!(events[1]["ackFor"], "open");
    assert_eq!(events[1]["ackId"], 1);
    assert_eq!(events[1]["body"], "accepted");
    assert_eq!(events[2]["event"], "message");
    assert_eq!(events[2]["body"], "text");
}

#[test]
fn socketio_long_poll_stays_open_during_a_live_binary_send() {
    let (listener, addr) = listener();
    let (send, input) = mpsc::channel();
    let peer = thread::spawn(move || {
        socketio_response(
            socketio_http(&listener, "polling", None),
            "200 OK",
            r#"0{"sid":"engine"}"#,
        );
        let url = "polling&sid=engine";
        let post = |body: &str| {
            socketio_response(socketio_http(&listener, url, Some(body)), "200 OK", "ok")
        };
        post("40{}");
        socketio_response(
            socketio_http(&listener, url, None),
            "200 OK",
            r#"40{"sid":"client"}"#,
        );
        let pending = socketio_http(&listener, url, None);
        thread::sleep(Duration::from_millis(80));
        send.send(json!({"action":"send","event":"blob","body":"AP8=","ack":true,"binary":true}))
            .unwrap();
        post(concat!(
            r#"451-1["blob",{"_placeholder":true,"num":0}]"#,
            "\x1ebAP8="
        ));
        socketio_response(
            pending,
            "200 OK",
            concat!(r#"461-1[{"_placeholder":true,"num":0}]"#, "\x1eb/gA="),
        );
        post("41\x1e1");
    });
    let req = json!({"protocol":"socketio","url":format!("http://{addr}/?item=42"),
        "headers":{"X-Orbit-Test":"yes"},"options":{"socketTransport":"polling","maxMessages":1},"timeoutMs":2500});
    let reply = run(&req, &AtomicBool::new(false), &input, &mut |_| {});
    peer.join().unwrap();
    let reply = reply.unwrap();
    assert_eq!(reply["encoding"], "base64");
    assert_eq!(reply["body"], "/gA=");
    assert_eq!(reply["ackFor"], "blob");
}

#[test]
fn socketio_binary_websocket_attachment_order_and_interleaved_ping() {
    let (listener, addr) = listener();
    let peer = thread::spawn(move || {
        let mut ws = accept(client(&listener)).unwrap();
        ws.send(Message::text(r#"0{"sid":"engine"}"#)).unwrap();
        assert_eq!(ws.read().unwrap(), Message::text("40{}"));
        ws.send(Message::text(r#"40{"sid":"client"}"#)).unwrap();
        assert_eq!(
            ws.read().unwrap(),
            Message::text(r#"451-["upload",{"_placeholder":true,"num":0}]"#)
        );
        assert_eq!(ws.read().unwrap(), Message::binary(vec![0, 255]));
        ws.send(Message::text(r#"452-9["download",{"a":{"_placeholder":true,"num":1}},{"_placeholder":true,"num":0}]"#)).unwrap();
        ws.send(Message::binary(vec![0, 254])).unwrap();
        ws.send(Message::text("2")).unwrap();
        assert_eq!(ws.read().unwrap(), Message::text("3"));
        ws.send(Message::binary(vec![0, 255])).unwrap();
        assert_eq!(ws.read().unwrap(), Message::text("439[]"));
        assert_eq!(ws.read().unwrap(), Message::text("41"));
    });
    let (reply, _) = request(
        json!({
            "protocol":"socketio","url":format!("ws://{addr}"),"body":"AP8=",
            "options":{"event":"upload","binary":true,"maxMessages":1}
        }),
        &[],
    );
    peer.join().unwrap();
    let reply = reply.unwrap();
    assert_eq!(reply["event"], "download");
    let payload: Value = serde_json::from_str(reply["body"].as_str().unwrap()).unwrap();
    assert_eq!(payload[0]["a"]["data"], "AP8=");
    assert_eq!(payload[1]["data"], "AP4=");
}

#[test]
fn socketio_does_not_retry_authentication_failures_or_forced_websocket() {
    for (transport, status) in [
        ("auto", "401 Unauthorized"),
        ("websocket", "400 Bad Request"),
    ] {
        let (listener, addr) = listener();
        let peer = thread::spawn(move || {
            socketio_response(socketio_http(&listener, "websocket", None), status, "");
            thread::sleep(Duration::from_millis(50));
            assert!(listener.accept().is_err());
        });
        let (reply, events) = request(
            json!({"protocol":"socketio","url":format!("ws://{addr}/?item=42"),
            "headers":{"X-Orbit-Test":"yes"},"options":{"socketTransport":transport}}),
            &[],
        );
        peer.join().unwrap();
        assert!(reply.unwrap_err().contains(status));
        assert!(events.is_empty());
    }
}

#[test]
fn socketio_heartbeat_expires_before_the_outer_request_timeout() {
    let (listener, addr) = listener();
    let peer = thread::spawn(move || {
        let mut ws = accept(client(&listener)).unwrap();
        ws.send(Message::text(
            r#"0{"sid":"engine","pingInterval":90,"pingTimeout":90}"#,
        ))
        .unwrap();
        assert_eq!(ws.read().unwrap(), Message::text("40{}"));
        ws.send(Message::text(r#"40{"sid":"client"}"#)).unwrap();
        let _ = ws.read();
    });
    let (reply, events) = request(
        json!({"protocol":"socketio","url":format!("ws://{addr}")}),
        &[],
    );
    peer.join().unwrap();
    assert_eq!(reply.unwrap_err(), "Engine.IO heartbeat timed out");
    assert_eq!(events.len(), 1);
}

#[test]
fn socketio_invalid_attachment_or_unknown_ack_is_never_delivered() {
    for (header, expected) in [
        (
            r#"451-["bad",{"_placeholder":true,"num":0},{"_placeholder":true,"num":0}]"#,
            "attachment index",
        ),
        (r#"439["not sent"]"#, "acknowledgement ID"),
        (r#"4517-["large"]"#, "1 to 16"),
    ] {
        let (listener, addr) = listener();
        let peer = thread::spawn(move || {
            let mut ws = accept(client(&listener)).unwrap();
            ws.send(Message::text(r#"0{"sid":"engine"}"#)).unwrap();
            assert_eq!(ws.read().unwrap(), Message::text("40{}"));
            ws.send(Message::text(r#"40{"sid":"client"}"#)).unwrap();
            ws.send(Message::text(header)).unwrap();
            if header.starts_with("451-") {
                ws.send(Message::binary(vec![1, 2, 3])).unwrap();
            }
            let _ = ws.read();
        });
        let (reply, events) = request(
            json!({"protocol":"socketio","url":format!("ws://{addr}")}),
            &[],
        );
        peer.join().unwrap();
        assert!(reply.unwrap_err().contains(expected));
        assert_eq!(events.len(), 1);
    }
}
