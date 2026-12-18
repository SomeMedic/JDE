//! HTTP/2 streaming is the common transport for all four RPC modes. Only the
//! descriptor decides when to half-close and how many responses are valid.
mod schema;

use crate::{MAX_BODY, MAX_INPUT, POLL, Reply, error, reply, text};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
};
use prost_reflect::{DynamicMessage, MessageDescriptor, MethodDescriptor};
use serde_json::{Value, json};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;
use tokio::sync::mpsc::{self, Sender};
use tokio_stream::wrappers::ReceiverStream;
use tonic::{
    Request, Status,
    client::Grpc,
    codec::{Codec, CompressionEncoding, DecodeBuf, Decoder},
    metadata::{Ascii, Binary, KeyAndValueRef, MetadataKey, MetadataMap, MetadataValue},
    transport::{Certificate, ClientTlsConfig, Endpoint, Identity},
};
use tonic_prost::ProstEncoder;
use url::{Position, Url};

#[derive(Clone)]
struct DynamicCodec(MessageDescriptor);

impl Codec for DynamicCodec {
    type Encode = DynamicMessage;
    type Decode = DynamicMessage;
    type Encoder = ProstEncoder<DynamicMessage>;
    type Decoder = Self;

    fn encoder(&mut self) -> Self::Encoder {
        ProstEncoder::default()
    }
    fn decoder(&mut self) -> Self::Decoder {
        self.clone()
    }
}

impl Decoder for DynamicCodec {
    type Item = DynamicMessage;
    type Error = Status;

    fn decode(&mut self, src: &mut DecodeBuf<'_>) -> Result<Option<Self::Item>, Status> {
        DynamicMessage::decode(self.0.clone(), src)
            .map(Some)
            .map_err(|e| Status::internal(error(e)))
    }
}

fn metadata(headers: &Value) -> Result<MetadataMap, String> {
    let mut result = MetadataMap::new();
    if let Some(fields) = headers.as_object() {
        for (name, value) in fields {
            let name = name.to_ascii_lowercase();
            let value = value.as_str().ok_or("Expected a text metadata value")?;
            if name.starts_with("grpc-")
                || matches!(
                    name.as_str(),
                    "connection"
                        | "content-length"
                        | "content-type"
                        | "host"
                        | "te"
                        | "transfer-encoding"
                )
            {
                return Err(format!("Reserved gRPC metadata: {name}"));
            }
            if name.ends_with("-bin") {
                let key = MetadataKey::<Binary>::from_bytes(name.as_bytes()).map_err(error)?;
                let bytes = STANDARD
                    .decode(value)
                    .or_else(|_| STANDARD_NO_PAD.decode(value))
                    .map_err(error)?;
                result.insert_bin(key, MetadataValue::from_bytes(&bytes));
            } else {
                let key = MetadataKey::<Ascii>::from_bytes(name.as_bytes()).map_err(error)?;
                result.insert(key, value.parse().map_err(error)?);
            }
        }
    }
    Ok(result)
}

fn headers(map: &MetadataMap) -> Value {
    let mut result = json!({});
    for entry in map.iter() {
        let (key, value) = match entry {
            KeyAndValueRef::Ascii(key, value) => (key.as_str(), value.as_encoded_bytes()),
            KeyAndValueRef::Binary(key, value) => (key.as_str(), value.as_encoded_bytes()),
        };
        result[key] = json!(String::from_utf8_lossy(value));
    }
    result
}

fn status_reply(status: Status) -> Reply {
    let mut result = reply(
        status.code() as i32,
        &format!("{:?}", status.code()),
        headers(status.metadata()),
        status.message().to_owned(),
    )?;
    if !status.details().is_empty() {
        result["details"] = json!(STANDARD.encode(status.details()));
    }
    Ok(result)
}

fn message(method: &MethodDescriptor, body: &str) -> Result<DynamicMessage, String> {
    if body.len() > MAX_INPUT {
        return Err("gRPC input exceeds 512 KiB".to_owned());
    }
    let body = if body.trim().is_empty() { "{}" } else { body };
    let mut parser = serde_json::Deserializer::from_str(body);
    let value = DynamicMessage::deserialize(method.input(), &mut parser).map_err(error)?;
    parser.end().map_err(error)?;
    Ok(value)
}

async fn forward(
    input: &Receiver<Value>,
    tx: Sender<DynamicMessage>,
    method: &MethodDescriptor,
) -> Result<(), String> {
    if !method.is_client_streaming() {
        return Ok(());
    }
    loop {
        match input.try_recv() {
            Ok(command) => match text(&command["action"]) {
                "finish" => return Ok(()),
                "send" => {
                    let body = command["body"].as_str().ok_or("Expected gRPC JSON text")?;
                    if tx.send(message(method, body)?).await.is_err() {
                        return Ok(());
                    }
                }
                _ => return Err("Expected send or finish".into()),
            },
            Err(TryRecvError::Disconnected) => return Ok(()),
            Err(TryRecvError::Empty) => tokio::time::sleep(POLL).await,
        }
    }
}

fn endpoint(url: &Url, options: &Value) -> Result<Endpoint, String> {
    let secure = match url.scheme() {
        "grpc" | "http" => false,
        "grpcs" | "https" => true,
        _ => return Err("Use grpc:// or grpcs://".into()),
    };
    if url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("Expected a gRPC host and optional /package.Service/Method".into());
    }
    let authority = &url[Position::BeforeHost..Position::AfterPort];
    let scheme = if secure { "https" } else { "http" };
    let endpoint = Endpoint::from_shared(format!("{scheme}://{authority}")).map_err(error)?;
    let ca = text(&options["caCert"]);
    let cert = text(&options["clientCert"]);
    let key = text(&options["clientKey"]);
    if !secure {
        if !ca.is_empty() || !cert.is_empty() || !key.is_empty() {
            return Err("Use grpcs:// with certificates".into());
        }
        return Ok(endpoint);
    }
    let mut tls = ClientTlsConfig::new().with_webpki_roots();
    if !ca.is_empty() {
        tls = tls.ca_certificate(Certificate::from_pem(ca));
    }
    if cert.is_empty() != key.is_empty() {
        return Err("Supply both clientCert and clientKey".into());
    }
    if !cert.is_empty() {
        tls = tls.identity(Identity::from_pem(cert, key));
    }
    endpoint.tls_config(tls).map_err(error)
}

pub(super) async fn call(
    req: &Value,
    input: &Receiver<Value>,
    emit: &mut dyn FnMut(Value),
    timeout: Duration,
) -> Reply {
    let options = &req["options"];
    let discover = options["discover"] == true;
    let local = if text(&options["proto"]).trim().is_empty() {
        None
    } else {
        Some(schema::compile(options)?)
    };
    if discover && let Some(pool) = &local {
        return reply(0, "OK", json!({}), schema::describe(pool)?);
    }
    let url = Url::parse(text(&req["url"])).map_err(error)?;
    let rpc = text(&options["rpc"]).trim();
    let rpc = if rpc.is_empty() { url.path() } else { rpc }.trim_start_matches('/');
    let (service, name) = if discover {
        ("", "")
    } else {
        rpc.split_once('/')
            .filter(|(s, n)| !s.is_empty() && !n.is_empty() && !n.contains('/'))
            .ok_or("Specify /package.Service/Method or discover available methods")?
    };
    let meta = metadata(&req["headers"])?;
    let channel = endpoint(&url, options)?.connect().await.map_err(error)?;
    let pool = match local {
        Some(pool) => pool,
        None => schema::reflect(channel.clone(), &meta, (!discover).then_some(service)).await?,
    };
    if discover {
        return reply(0, "OK", json!({}), schema::describe(&pool)?);
    }
    let method = pool
        .get_service_by_name(service)
        .and_then(|s| s.methods().find(|m| m.name() == name))
        .ok_or("RPC missing from the service definition")?;
    let mut client = Grpc::new(channel)
        .max_decoding_message_size(MAX_BODY)
        .max_encoding_message_size(MAX_INPUT)
        .accept_compressed(CompressionEncoding::Gzip);
    client.ready().await.map_err(error)?;
    let (tx, rx) = mpsc::channel(4);
    let body = text(&req["body"]);
    if !method.is_client_streaming() || !body.trim().is_empty() {
        tx.try_send(message(&method, body)?).map_err(error)?;
    }
    let mut request = Request::new(ReceiverStream::new(rx));
    *request.metadata_mut() = meta;
    request.set_timeout(timeout);
    let path = format!("/{rpc}").parse().map_err(error)?;
    emit(
        json!({"kind":"connected", "body":rpc, "clientStreaming":method.is_client_streaming(), "serverStreaming":method.is_server_streaming()}),
    );
    let receive = async {
        let response = match client
            .streaming(request, path, DynamicCodec(method.output()))
            .await
        {
            Ok(r) => r,
            Err(e) => return status_reply(e),
        };
        let initial = headers(response.metadata());
        let mut stream = response.into_inner();
        // Limit the JSON expansion as well as the protobuf wire message.
        // Repeated fields can expand considerably when the schema has long keys.
        let streaming = method.is_server_streaming();
        let mut buffer = vec![0; MAX_BODY];
        let mut size = usize::from(streaming);
        let mut count = 0;
        if streaming {
            buffer[0] = b'[';
        }
        loop {
            let msg = match stream.message().await {
                Ok(Some(msg)) => msg,
                Ok(None) => break,
                Err(e) => return status_reply(e),
            };
            if !streaming && count > 0 {
                return Err("Expected only one response message".into());
            }
            if count >= 4096 || size + 1 >= MAX_BODY {
                return Err("Response exceeds 4096 messages or 384 KiB".into());
            }
            if count > 0 {
                buffer[size] = b',';
                size += 1;
            }
            let start = size;
            let mut out =
                std::io::Cursor::new(&mut buffer[start..MAX_BODY - usize::from(streaming)]);
            serde_json::to_writer(&mut out, &msg).map_err(|e| {
                if e.is_io() {
                    "Response exceeds 384 KiB".into()
                } else {
                    error(e)
                }
            })?;
            size += out.position() as usize;
            count += 1;
            if streaming {
                let value = std::str::from_utf8(&buffer[start..size]).map_err(error)?;
                emit(json!({"kind":"message", "body":value}));
            }
        }
        if streaming {
            buffer[size] = b']';
            size += 1;
        } else if count == 0 {
            return Err("Missing gRPC response message".into());
        }
        buffer.truncate(size);
        let body = String::from_utf8(buffer).map_err(error)?;
        let mut result = reply(0, "OK", initial, body)?;
        match stream.trailers().await {
            Ok(Some(trailers)) => result["trailers"] = headers(&trailers),
            Ok(None) => (),
            Err(e) => return status_reply(e),
        }
        Ok(result)
    };
    // Finish drops the sending half while the receive half keeps draining.
    tokio::pin!(receive);
    tokio::select! {
        result = &mut receive => result,
        sent = forward(input, tx, &method) => {
            sent?;
            receive.await
        }
    }
}

#[cfg(test)]
mod tests;
