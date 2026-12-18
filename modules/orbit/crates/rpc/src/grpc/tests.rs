use super::*;
use crate::run;
use std::{
    convert::Infallible,
    sync::{atomic::AtomicBool, mpsc as sync},
};
use tokio::net::TcpListener;
use tokio_stream::wrappers::TcpListenerStream;
use tonic::{
    Response, Streaming,
    body::Body,
    codegen::{BoxFuture, Context, Poll, Service, http},
    server::{NamedService, StreamingService},
    transport::Server,
};
use tonic_prost::ProstCodec;

const SCHEMA: &str = r#"
syntax = "proto3";
package test;
message Line { string text = 1; }
service Echo {
    rpc One(Line) returns (Line);
    rpc Watch(Line) returns (stream Line);
    rpc Join(stream Line) returns (Line);
    rpc Chat(stream Line) returns (stream Line);
}
"#;

#[derive(Clone, PartialEq, prost::Message)]
struct Line {
    #[prost(string, tag = "1")]
    text: String,
}

struct Method(String);

impl StreamingService<Line> for Method {
    type Response = Line;
    type ResponseStream = ReceiverStream<Result<Line, Status>>;
    type Future = BoxFuture<Response<Self::ResponseStream>, Status>;

    fn call(&mut self, req: Request<Streaming<Line>>) -> Self::Future {
        let path = self.0.clone();
        Box::pin(async move {
            if req.metadata().get("authorization").is_none() {
                return Err(Status::unauthenticated("missing metadata"));
            }
            let mut stream = req.into_inner();
            let (tx, rx) = mpsc::channel(4);
            tokio::spawn(async move {
                let mut joined = String::new();
                while let Some(line) = stream.message().await.unwrap() {
                    if path.ends_with("/Join") {
                        joined.push_str(&line.text);
                        continue;
                    }
                    if path.ends_with("/Watch") {
                        tx.send(Ok(line.clone())).await.unwrap();
                    }
                    tx.send(Ok(line)).await.unwrap();
                }
                if path.ends_with("/Join") {
                    tx.send(Ok(Line { text: joined })).await.unwrap();
                }
            });
            let mut response = Response::new(ReceiverStream::new(rx));
            response
                .metadata_mut()
                .insert("x-service", "echo".parse().unwrap());
            Ok(response)
        })
    }
}

#[derive(Clone)]
struct Echo;

impl NamedService for Echo {
    const NAME: &'static str = "test.Echo";
}

impl Service<http::Request<Body>> for Echo {
    type Response = http::Response<Body>;
    type Error = Infallible;
    type Future = BoxFuture<Self::Response, Self::Error>;

    fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, request: http::Request<Body>) -> Self::Future {
        Box::pin(async move {
            let method = Method(request.uri().path().to_owned());
            let mut server = tonic::server::Grpc::new(ProstCodec::default());
            Ok(server.streaming(method, request).await)
        })
    }
}

async fn serve(alpha: bool) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("grpc://{}", listener.local_addr().unwrap());
    let pool = schema::compile(&json!({"proto":SCHEMA})).unwrap();
    let reflection = tonic_reflection::server::Builder::configure().register_file_descriptor_set(
        prost_types::FileDescriptorSet {
            file: pool.file_descriptor_protos().cloned().collect(),
        },
    );
    let mut server = Server::builder().add_service(Echo);
    server = if alpha {
        server.add_service(reflection.build_v1alpha().unwrap())
    } else {
        server.add_service(reflection.build_v1().unwrap())
    };
    tokio::spawn(server.serve_with_incoming(TcpListenerStream::new(listener)));
    url
}

fn request(url: &str, name: &str) -> Value {
    json!({
        "protocol":"grpc", "url":format!("{url}/test.Echo/{name}"),
        "headers":{"Authorization":"test"}, "timeoutMs":3000, "body":r#"{"text":"a"}"#,
    })
}

#[tokio::test]
async fn wire_all_modes_with_real_reflection_and_half_close() {
    let url = serve(false).await;
    tokio::task::spawn_blocking(move || {
        for (name, expected) in [
            ("One", json!({"text":"a"})),
            ("Watch", json!([{"text":"a"},{"text":"a"}])),
            ("Join", json!({"text":"ab"})),
            ("Chat", json!([{"text":"a"},{"text":"b"}])),
        ] {
            let mut req = request(&url, name);
            if name == "One" {
                req["options"] = json!({"proto":SCHEMA});
            }
            let (tx, rx) = sync::channel();
            let send = || {
                tx.send(json!({"action":"send","body":r#"{"text":"b"}"#}))
                    .unwrap();
                tx.send(json!({"action":"finish"})).unwrap();
            };
            if name == "Join" {
                send();
            }
            let mut count = 0;
            let response = run(&req, &AtomicBool::new(false), &rx, &mut |event| {
                if event["kind"] == "message" {
                    count += 1;
                    // Bidirectional streaming must deliver before the send side closes.
                    if name == "Chat" && count == 1 {
                        send();
                    }
                }
            })
            .unwrap();
            assert_eq!(response["status"], 0, "{name}: {response}");
            assert_eq!(response["headers"]["x-service"], "echo");
            assert_eq!(
                serde_json::from_str::<Value>(text(&response["body"])).unwrap(),
                expected
            );
            assert_eq!(count, if expected.is_array() { 2 } else { 0 });
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn wire_alpha_discovery_status_and_cancellation() {
    let url = serve(true).await;
    tokio::task::spawn_blocking(move || {
        let (_tx, rx) = sync::channel();
        let cancel = AtomicBool::new(false);
        let mut req = request(&url, "Join");
        req["options"] = json!({"discover":true});
        let found = run(&req, &cancel, &rx, &mut |_| {}).unwrap();
        assert!(text(&found["body"]).contains("test.Echo/Chat"));
        req["options"] = json!({"proto":SCHEMA});
        req["headers"] = json!({});
        let status = run(&req, &cancel, &rx, &mut |_| {}).unwrap();
        assert_eq!(status["status"], 16);
        req["headers"] = json!({"Authorization":"test"});
        let error = run(&req, &cancel, &rx, &mut |_| {
            cancel.store(true, std::sync::atomic::Ordering::Release)
        })
        .unwrap_err();
        assert_eq!(error, "Cancelled");
    })
    .await
    .unwrap();
}

#[test]
fn proto_imports_are_virtual_and_invalid_messages_are_rejected() {
    let mut options = json!({
        "proto": r#"syntax = "proto3"; import "line.proto"; service S { rpc M(Line) returns (Line); }"#,
        "imports": {"line.proto": r#"syntax = "proto3"; import "google/protobuf/timestamp.proto"; message Line { google.protobuf.Timestamp time = 1; }"#}
    });
    let pool = schema::compile(&options).unwrap();
    let method = pool.services().next().unwrap().methods().next().unwrap();
    assert!(message(&method, r#"{"missing":1}"#).is_err());
    assert!(message(&method, "{}{}").is_err());
    options["imports"] = Value::Null;
    assert!(schema::compile(&options).is_err());
    assert!(metadata(&json!({"x-bin":"?"})).is_err());
    assert!(metadata(&json!({"grpc-status":"0"})).is_err());
}

#[tokio::test]
#[ignore = "requires a disposable ORBIT_TEST_TLS_CA and PEM identities for server and client"]
async fn wire_mutual_tls() {
    use tonic::transport::ServerTlsConfig;
    let ca = std::env::var("ORBIT_TEST_TLS_CA").unwrap();
    let tls = ServerTlsConfig::new()
        .identity(Identity::from_pem(
            std::env::var("ORBIT_TEST_SERVER_CERT").unwrap(),
            std::env::var("ORBIT_TEST_SERVER_KEY").unwrap(),
        ))
        .client_ca_root(Certificate::from_pem(&ca));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("grpcs://{}", listener.local_addr().unwrap());
    let server = Server::builder().tls_config(tls).unwrap().add_service(Echo);
    tokio::spawn(server.serve_with_incoming(TcpListenerStream::new(listener)));
    tokio::task::spawn_blocking(move || {
        let (_tx, rx) = sync::channel();
        let cancel = AtomicBool::new(false);
        let mut req = request(&url, "One");
        req["options"] = json!({"proto":SCHEMA,"caCert":ca});
        let unauthorized = run(&req, &cancel, &rx, &mut |_| {});
        assert!(!matches!(unauthorized, Ok(response) if response["status"] == 0));
        req["options"]["clientCert"] = json!(std::env::var("ORBIT_TEST_CLIENT_CERT").unwrap());
        req["options"]["clientKey"] = json!(std::env::var("ORBIT_TEST_CLIENT_KEY").unwrap());
        let reply = run(&req, &cancel, &rx, &mut |_| {}).unwrap();
        assert_eq!(reply["status"], 0);
        assert_eq!(reply["body"], r#"{"text":"a"}"#);
    })
    .await
    .unwrap();
}
