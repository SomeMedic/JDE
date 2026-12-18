//! Schema sources are in-memory .proto files or the server's own descriptors.
//! Imports never resolve against the editor's filesystem.
use crate::{MAX_BODY, MAX_INPUT, error, text};
use prost::Message;
use prost_reflect::{DescriptorPool, Kind, MessageDescriptor};
use prost_types::FileDescriptorProto;
use protox::file::{File, FileResolver, GoogleFileResolver};
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
use tonic::{Code, Request, Status, client::Grpc, metadata::MetadataMap, transport::Channel};
use tonic_prost::ProstCodec;
use tonic_reflection::pb::v1::{
    ServerReflectionRequest, ServerReflectionResponse, server_reflection_request::MessageRequest,
    server_reflection_response::MessageResponse,
};

struct Sources(BTreeMap<String, String>);

impl FileResolver for Sources {
    fn open_file(&self, name: &str) -> Result<File, protox::Error> {
        match self.0.get(name) {
            Some(source) => File::from_source(name, source),
            None => GoogleFileResolver::new().open_file(name),
        }
    }
}

pub(super) fn compile(options: &Value) -> Result<DescriptorPool, String> {
    let source = text(&options["proto"]);
    let mut files = BTreeMap::new();
    let mut size = source.len();
    if let Some(imports) = options["imports"].as_object() {
        for (name, value) in imports {
            let code = value
                .as_str()
                .ok_or("Expected .proto text for each import")?;
            size += name.len() + code.len();
            files.insert(name.clone(), code.to_owned());
        }
    }
    if files.len() > 64 || size > MAX_INPUT {
        return Err("Schema exceeds 64 imports or 512 KiB".into());
    }
    files.insert("orbit.proto".to_owned(), source.to_owned());
    let mut compiler = protox::Compiler::with_file_resolver(Sources(files));
    compiler.open_file("orbit.proto").map_err(error)?;
    Ok(compiler.descriptor_pool())
}

// A recursive or highly connected descriptor can describe an unbounded JSON tree.
// Charge every visited field against one budget shared by the whole example.
fn example(
    message: &MessageDescriptor,
    path: &mut Vec<MessageDescriptor>,
    left: &mut usize,
) -> Value {
    let mut result = json!({});
    path.push(message.clone());
    for field in message.fields() {
        if *left == 0 {
            break;
        }
        *left -= 1;
        let key = field.json_name();
        if key.len() > 64
            || field
                .containing_oneof()
                .is_some_and(|group| group.fields().next() != Some(field.clone()))
        {
            continue;
        }
        if field.is_map() {
            result[key] = json!({});
            continue;
        }
        let value = match field.kind() {
            Kind::Double
            | Kind::Float
            | Kind::Int32
            | Kind::Sint32
            | Kind::Sfixed32
            | Kind::Uint32
            | Kind::Fixed32 => json!(0),
            Kind::Int64 | Kind::Sint64 | Kind::Sfixed64 | Kind::Uint64 | Kind::Fixed64 => {
                json!("0")
            }
            Kind::Bool => json!(false),
            Kind::String | Kind::Bytes => json!(""),
            Kind::Enum(e) if e.default_value().name().len() <= 64 => {
                json!(e.default_value().name())
            }
            Kind::Message(child) if child.full_name() == "google.protobuf.Timestamp" => {
                json!("1970-01-01T00:00:00Z")
            }
            Kind::Message(child) if child.full_name() == "google.protobuf.Duration" => json!("0s"),
            Kind::Message(child)
                if path.len() < 3
                    && !path.contains(&child)
                    && !child.full_name().starts_with("google.protobuf.") =>
            {
                example(&child, path, left)
            }
            _ => continue,
        };
        result[key] = if field.is_list() {
            Value::Array(vec![value])
        } else {
            value
        };
    }
    path.pop();
    result
}

pub(super) fn describe(pool: &DescriptorPool) -> Result<String, String> {
    let mut methods = Vec::new();
    let mut size = 2;
    for service in pool.services() {
        for method in service.methods() {
            if methods.len() >= 1024 {
                return Err("Too many RPCs to list".into());
            }
            let item = json!({
                "rpc":format!("{}/{}", service.full_name(), method.name()),
                "clientStreaming":method.is_client_streaming(),
                "serverStreaming":method.is_server_streaming(),
                "input":method.input().full_name(), "output":method.output().full_name(),
                "example":{}
            });
            size += item.to_string().len() + usize::from(!methods.is_empty());
            if size > MAX_BODY {
                return Err("Too many RPCs to list".into());
            }
            methods.push((item, method.input()));
        }
    }
    // Reserve room for every method before adding optional example data.
    let mut list = Vec::with_capacity(methods.len());
    for (mut item, input) in methods {
        let sample = example(&input, &mut Vec::new(), &mut 32);
        let len = sample.to_string().len();
        if len <= 4096 && size + len - 2 <= MAX_BODY {
            size += len - 2;
            item["example"] = sample;
        }
        list.push(item);
    }
    serde_json::to_string(&list).map_err(error)
}

struct Reflection<'a> {
    channel: Channel,
    headers: &'a MetadataMap,
    alpha: bool,
}

impl Reflection<'_> {
    async fn lookup(&mut self, query: MessageRequest) -> Result<MessageResponse, String> {
        // The request and response wire fields are identical in v1 and v1alpha.
        loop {
            let path = if self.alpha {
                "/grpc.reflection.v1alpha.ServerReflection/ServerReflectionInfo"
            } else {
                "/grpc.reflection.v1.ServerReflection/ServerReflectionInfo"
            };
            let mut client = Grpc::new(self.channel.clone()).max_decoding_message_size(MAX_INPUT);
            client.ready().await.map_err(error)?;
            let mut request = Request::new(tokio_stream::once(ServerReflectionRequest {
                host: String::new(),
                message_request: Some(query.clone()),
            }));
            *request.metadata_mut() = self.headers.clone();
            let codec = ProstCodec::<_, ServerReflectionResponse>::default();
            let result = async {
                let mut stream = client
                    .streaming(request, path.parse().unwrap(), codec)
                    .await?
                    .into_inner();
                stream
                    .message()
                    .await?
                    .ok_or_else(|| Status::unknown("empty reflection response"))
            }
            .await;
            match result {
                Err(e) if e.code() == Code::Unimplemented && !self.alpha => self.alpha = true,
                Err(e) => {
                    return Err(format!(
                        "Server reflection failed ({}). Supply a .proto definition.",
                        e.code()
                    ));
                }
                Ok(response) => match response.message_response {
                    Some(MessageResponse::ErrorResponse(e)) => {
                        return Err(format!(
                            "Reflection error {}: {}",
                            e.error_code, e.error_message
                        ));
                    }
                    Some(message) => return Ok(message),
                    None => return Err("Invalid reflection response".into()),
                },
            }
        }
    }
}

pub(super) async fn reflect(
    channel: Channel,
    headers: &MetadataMap,
    target: Option<&str>,
) -> Result<DescriptorPool, String> {
    let mut server = Reflection {
        channel,
        headers,
        alpha: false,
    };
    let mut pending = VecDeque::new();
    if let Some(symbol) = target {
        pending.push_back(MessageRequest::FileContainingSymbol(symbol.to_owned()));
    } else {
        let response = server
            .lookup(MessageRequest::ListServices(String::new()))
            .await?;
        let MessageResponse::ListServicesResponse(list) = response else {
            return Err("Missing gRPC service list".into());
        };
        if list.service.len() > 128 {
            return Err("Too many services. Specify one RPC.".into());
        }
        pending.extend(
            list.service
                .into_iter()
                .map(|s| MessageRequest::FileContainingSymbol(s.name)),
        );
    }
    let mut files = BTreeMap::new();
    let mut size = 0;
    let mut lookups = 0;
    while let Some(query) = pending.pop_front() {
        if let MessageRequest::FileByFilename(name) = &query
            && files.contains_key(name)
        {
            continue;
        }
        lookups += 1;
        if lookups > 256 {
            return Err("Too many gRPC descriptor requests".into());
        }
        let MessageResponse::FileDescriptorResponse(response) = server.lookup(query).await? else {
            return Err("Missing gRPC descriptors".into());
        };
        for bytes in response.file_descriptor_proto {
            let descriptor = FileDescriptorProto::decode(bytes.as_slice()).map_err(error)?;
            let name = descriptor.name().to_owned();
            if files.contains_key(&name) {
                continue;
            }
            size += bytes.len();
            if size > MAX_INPUT || files.len() >= 256 {
                return Err("Reflected schema exceeds 256 files or 512 KiB".into());
            }
            for dependency in &descriptor.dependency {
                pending.push_back(MessageRequest::FileByFilename(dependency.clone()));
            }
            files.insert(name, descriptor);
        }
    }
    let mut pool = DescriptorPool::new();
    pool.add_file_descriptor_protos(files.into_values())
        .map_err(error)?;
    Ok(pool)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovered_examples_parse_with_their_own_method_and_stop_at_recursive_edges() {
        let pool = compile(&json!({"proto":r#"
            syntax = "proto3";
            package demo;
            import "google/protobuf/timestamp.proto";
            enum Option { DEFAULT = 0; OTHER = 1; }
            message Detail { int64 item_id = 1; }
            message Request {
                Request recursive = 1;
                repeated Detail details = 2;
                Option option = 3;
                map<string, string> tags = 4;
                oneof filter { string text = 5; bool flag = 6; }
                google.protobuf.Timestamp last_seen = 7;
            }
            service Demo { rpc Query(Request) returns (Request); }
        "#}))
        .unwrap();
        let methods: Value = serde_json::from_str(&describe(&pool).unwrap()).unwrap();
        let example = &methods[0]["example"];
        assert_eq!(
            example,
            &json!({
                "details":[{"itemId":"0"}], "option":"DEFAULT", "tags":{},
                "text":"", "lastSeen":"1970-01-01T00:00:00Z"
            })
        );
        let method = pool
            .get_service_by_name("demo.Demo")
            .unwrap()
            .methods()
            .next()
            .unwrap();
        crate::grpc::message(&method, &example.to_string()).unwrap();
    }
}
