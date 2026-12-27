//! Request-local, informational Kafka validation. Never fetch a spec or a reference.
//! The picker and the wire path use the same resolver and compile once per session.
use super::{Result, Value, binary_body, json, text};
use std::collections::BTreeMap;

const MAX_SPEC: usize = 96 * 1024;
const MAX_CHOICES: usize = 128;
const MAX_DEPTH: usize = 24;
type Checked<T> = std::result::Result<T, &'static str>;

pub(super) struct Link {
    topics: Vec<String>,
    messages: Vec<String>,
    selected: String,
    compiled: Checked<Compiled>,
}

struct Compiled {
    payload: Value,
    example: Option<Value>,
    validator: jsonschema::Validator,
}

pub(super) fn link(options: &Value, topic: &str) -> Option<Link> {
    resolve(options, topic, false)
}

fn resolve(options: &Value, topic: &str, picker: bool) -> Option<Link> {
    let source = &options["asyncApi"];
    if source.is_null() || source == "" {
        return None;
    }
    let mut link = Link {
        topics: vec![],
        messages: vec![],
        selected: String::new(),
        compiled: Err("document"),
    };
    link.compiled = compile(options, topic, &mut link, picker);
    Some(link)
}

pub(super) fn preview(req: &Value, reply: &mut Value) -> Result<()> {
    let options = &req["options"];
    let picker = options["validationOnly"] != true;
    let Some(link) = resolve(options, text(options, "topic")?, picker) else {
        return Err("Missing AsyncAPI document".into());
    };
    if picker {
        reply["topics"] = json!(link.topics);
        reply["choices"] = json!(link.messages);
        reply["selected"] = json!(link.selected);
    }
    match link.compiled {
        Ok(schema) => {
            let body = binary_body(text(req, "body")?, options["binary"] == true);
            reply["schemaValidation"] = match body {
                Ok(bytes) => schema.validate(Some(&bytes)),
                Err(_) => json!({"status":"invalid", "reason":"binary"}),
            };
            if picker {
                reply["payload"] = schema.payload;
                if let Some(example) = schema.example {
                    reply["example"] = example;
                }
            }
        }
        Err(reason) => reply["schemaValidation"] = unvalidated(reason),
    }
    Ok(())
}

pub(super) fn check(link: &Option<Link>, data: Option<&[u8]>) -> Option<Value> {
    Some(match &link.as_ref()?.compiled {
        Err(reason) => unvalidated(reason),
        Ok(schema) => schema.validate(data),
    })
}

fn unvalidated(reason: &str) -> Value {
    json!({"status":"unvalidated", "reason":reason})
}

impl Compiled {
    fn validate(&self, data: Option<&[u8]>) -> Value {
        let Some(data) = data else {
            return unvalidated("tombstone");
        };
        let Ok(value) = serde_json::from_slice::<Value>(data) else {
            return json!({"status":"invalid", "reason":"json"});
        };
        match self.validator.validate(&value) {
            Ok(()) => json!({"status":"valid"}),
            Err(error) => {
                // A validator error's Display string can include sensitive values.
                // Return schema location only, never raw payloads or credentials.
                let path: String = error.schema_path().to_string().chars().take(180).collect();
                json!({"status":"invalid", "reason":"shape", "path":path})
            }
        }
    }
}

fn document(source: &str) -> Checked<Value> {
    if source.len() > MAX_SPEC {
        return Err("limit");
    }
    let mut budget = serde_saphyr::Budget::default();
    budget.max_depth = 48;
    budget.max_documents = 1;
    budget.max_events = 32_000;
    budget.max_aliases = 0;
    budget.max_nodes = 16_000;
    budget.max_total_scalar_bytes = MAX_SPEC;
    let options = serde_saphyr::options! {
        budget: Some(budget),
        reject_unsupported_tags: true,
    };
    serde_saphyr::from_str_with_options(source, options).map_err(|_| "document")
}

fn local<'a>(doc: &'a Value, mut v: &'a Value) -> Checked<&'a Value> {
    for _ in 0..MAX_DEPTH {
        let Some(reference) = v.get("$ref") else {
            return Ok(v);
        };
        // A $ref in the supported AsyncAPI dialect replaces the whole object.
        // Never silently discard sibling constraints.
        if v.as_object().is_none_or(|obj| {
            obj.keys()
                .any(|k| !matches!(k.as_str(), "$ref" | "description" | "summary" | "title"))
        }) {
            return Err("reference");
        }
        let pointer = reference
            .as_str()
            .and_then(|s| s.strip_prefix('#'))
            .filter(|s| s.starts_with('/') && s.len() <= 1024 && !s.contains('%'))
            .ok_or("reference")?;
        v = doc.pointer(pointer).ok_or("reference")?;
    }
    Err("reference")
}

fn add<'a>(map: &mut BTreeMap<String, &'a Value>, name: &str, value: &'a Value) -> Checked<()> {
    if map.len() >= MAX_CHOICES || name.len() > 256 {
        return Err("limit");
    }
    if name.is_empty()
        || name.chars().any(char::is_control)
        || map.insert(name.into(), value).is_some()
    {
        return Err("ambiguous");
    }
    Ok(())
}

fn compile(opts: &Value, topic: &str, link: &mut Link, picker: bool) -> Checked<Compiled> {
    let doc = document(opts["asyncApi"].as_str().ok_or("document")?)?;
    let version = doc["asyncapi"].as_str().ok_or("version")?;
    let v3 = version.starts_with("3.");
    if !v3 && !version.starts_with("2.") {
        return Err("version");
    }
    let channels = doc["channels"].as_object().ok_or("topic")?;
    let mut topics = BTreeMap::new();
    for (id, channel) in channels {
        let channel = local(&doc, channel)?;
        let name = match channel.get("address") {
            Some(address) if v3 => match address.as_str() {
                Some(name) => name,
                None => continue,
            },
            _ => id,
        };
        // An imported address must not become a Voyager variable expression.
        if super::valid_topic(name) {
            add(&mut topics, name, channel)?;
        }
    }
    link.topics = topics.keys().cloned().collect();
    let channel = topics.get(topic).ok_or("topic")?;
    let mut messages = BTreeMap::new();
    if v3 {
        for (id, message) in channel["messages"].as_object().ok_or("message")? {
            add(&mut messages, id, message)?;
        }
    } else {
        for op in ["publish", "subscribe"] {
            let Some(operation) = channel.get(op) else {
                continue;
            };
            let message = local(&doc, &local(&doc, operation)?["message"])?;
            if message.is_null() {
                continue;
            }
            let choices = message["oneOf"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_else(|| std::slice::from_ref(message));
            for (index, choice) in choices.iter().enumerate() {
                let reference_name = choice["$ref"].as_str().and_then(|r| r.rsplit('/').next());
                let choice = local(&doc, choice)?;
                let label = match choice["name"].as_str().or(reference_name) {
                    Some(name) => format!("{op} / {name}"),
                    None if choices.len() == 1 => op.to_owned(),
                    None => format!("{op} / #{}", index + 1),
                };
                add(&mut messages, &label, choice)?;
            }
        }
    }
    link.messages = messages.keys().cloned().collect();
    let key = text(opts, "asyncMessage").map_err(|_| "message")?;
    let selected = match key {
        "" if messages.len() == 1 => &link.messages[0],
        "" => return Err("message"),
        _ => key,
    };
    let message = local(&doc, messages.get(selected).ok_or("message")?)?;
    link.selected = selected.to_owned();
    if let Some(content) = message
        .get("contentType")
        .or_else(|| doc.get("defaultContentType"))
    {
        let media = content
            .as_str()
            .ok_or("format")?
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if media != "application/json" && !media.ends_with("+json") {
            return Err("format");
        }
    }
    let mut raw = local(&doc, &message["payload"])?;
    if let Some(format) = raw
        .get("schemaFormat")
        .or_else(|| message.get("schemaFormat"))
    {
        let format = format.as_str().ok_or("format")?;
        let mut parts = format.split(';').map(str::trim);
        let media = parts.next().unwrap_or_default();
        if !matches!(
            media,
            "application/schema+json"
                | "application/vnd.aai.asyncapi+json"
                | "application/vnd.aai.asyncapi+yaml"
                | "application/vnd.aai.asyncapi"
        ) {
            return Err("format");
        }
        for param in parts {
            if let Some(version) = param.strip_prefix("version=") {
                let supported = if media == "application/schema+json" {
                    matches!(version, "draft-07" | "draft-7")
                } else {
                    version.starts_with("2.") || version.starts_with("3.")
                };
                if !supported {
                    return Err("format");
                }
            }
        }
        if raw.get("schemaFormat").is_some() {
            raw = &raw["schema"];
        }
    }
    let payload = Expansion {
        doc: &doc,
        nodes: 2048,
        bytes: MAX_SPEC,
        patterns: 16,
    }
    .resolve(raw, 0)?;
    if serde_json::to_vec(&payload).map_err(|_| "schema")?.len() > MAX_SPEC {
        return Err("limit");
    }
    let validator = jsonschema::options()
        .with_draft(jsonschema::Draft::Draft7)
        .with_pattern_options(jsonschema::PatternOptions::regex().size_limit(512 * 1024))
        .build(&payload)
        .map_err(|_| "schema")?;
    if !picker {
        return Ok(Compiled {
            validator,
            payload: Value::Null,
            example: None,
        });
    }
    let example = message["examples"]
        .as_array()
        .into_iter()
        .flatten()
        .take(8)
        .filter_map(|ex| ex.get("payload"))
        .find(|ex| validator.is_valid(ex))
        .cloned()
        .or_else(|| sample(&payload).filter(|ex| validator.is_valid(ex)));
    Ok(Compiled {
        payload,
        example,
        validator,
    })
}

// Resolve only schema locations. A literal "$ref" in a default, example, or
// property name is data. Charge expanded occurrences, even for a shared target.
struct Expansion<'a> {
    doc: &'a Value,
    nodes: usize,
    bytes: usize,
    patterns: usize,
}

impl Expansion<'_> {
    fn charge(&mut self, n: usize) -> Checked<()> {
        self.bytes = self.bytes.checked_sub(n).ok_or("limit")?;
        Ok(())
    }

    fn resolve(&mut self, value: &Value, depth: usize) -> Checked<Value> {
        if depth > MAX_DEPTH {
            return Err("limit");
        }
        self.nodes = self.nodes.checked_sub(1).ok_or("limit")?;
        let source = local(self.doc, value)?;
        if source.is_boolean() {
            return Ok(source.clone());
        }
        let obj = source.as_object().ok_or("schema")?;
        let mut out = serde_json::Map::new();
        for (k, v) in obj {
            self.charge(k.len() + 4)?;
            let child = match k.as_str() {
                "properties" | "patternProperties" | "definitions" | "$defs" | "dependencies" => {
                    let mut children = serde_json::Map::new();
                    for (name, sub) in v.as_object().ok_or("schema")? {
                        self.charge(name.len() + 4)?;
                        if k == "patternProperties" {
                            self.patterns = self.patterns.checked_sub(1).ok_or("limit")?;
                        }
                        let child = if k == "dependencies" && sub.is_array() {
                            self.literal(sub)?
                        } else {
                            self.resolve(sub, depth + 1)?
                        };
                        children.insert(name.clone(), child);
                    }
                    Value::Object(children)
                }
                "allOf" | "anyOf" | "oneOf" | "items" if v.is_array() => {
                    let mut children = vec![];
                    for sub in v.as_array().ok_or("schema")? {
                        children.push(self.resolve(sub, depth + 1)?);
                    }
                    Value::Array(children)
                }
                "items"
                | "additionalItems"
                | "contains"
                | "not"
                | "if"
                | "then"
                | "else"
                | "propertyNames"
                | "additionalProperties" => self.resolve(v, depth + 1)?,
                // Avoid interpreting unsupported dialect constraints as annotations.
                "$dynamicRef"
                | "$recursiveRef"
                | "unevaluatedItems"
                | "unevaluatedProperties"
                | "prefixItems"
                | "dependentRequired"
                | "dependentSchemas"
                | "maxContains"
                | "minContains"
                | "nullable"
                | "schemaFormat" => return Err("format"),
                "$schema"
                    if !matches!(
                        v.as_str(),
                        Some(
                            "http://json-schema.org/draft-07/schema#"
                                | "https://json-schema.org/draft-07/schema#"
                                | "https://json-schema.org/draft-07/schema"
                        )
                    ) =>
                {
                    return Err("format");
                }
                "pattern" => {
                    self.patterns = self.patterns.checked_sub(1).ok_or("limit")?;
                    self.literal(v)?
                }
                _ => self.literal(v)?,
            };
            out.insert(k.clone(), child);
        }
        Ok(Value::Object(out))
    }

    fn literal(&mut self, value: &Value) -> Checked<Value> {
        self.charge(serde_json::to_vec(value).map_err(|_| "schema")?.len())?;
        Ok(value.clone())
    }
}

// Examples stay bounded by the schema. Never repeat an item minItems times,
// allocate a string of minLength, or show an example the validator rejected.
fn sample(schema: &Value) -> Option<Value> {
    if let Some(value) = schema
        .get("const")
        .or_else(|| schema.get("example"))
        .or_else(|| schema["examples"].get(0))
        .or_else(|| schema.get("default"))
        .or_else(|| schema["enum"].get(0))
    {
        return Some(value.clone());
    }
    for key in ["oneOf", "anyOf"] {
        if let Some(first) = schema[key].get(0) {
            return sample(first);
        }
    }
    let ty = schema["type"]
        .as_str()
        .or_else(|| schema["type"].get(0)?.as_str());
    match ty {
        Some("object") | None if schema["properties"].is_object() => {
            let mut out = serde_json::Map::new();
            for (name, sub) in schema["properties"].as_object()? {
                if let Some(val) = sample(sub) {
                    out.insert(name.clone(), val);
                }
            }
            Some(Value::Object(out))
        }
        Some("object") => Some(json!({})),
        Some("array") => Some(Value::Array(sample(&schema["items"]).into_iter().collect())),
        Some("string") => Some(json!("example")),
        Some("boolean") => Some(json!(true)),
        Some("number" | "integer") => Some(schema.get("minimum").cloned().unwrap_or(json!(1))),
        Some("null") => Some(Value::Null),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{atomic::AtomicBool, mpsc};

    fn inspect(options: Value, body: &str) -> Value {
        let request = json!({"method":"SCHEMA","url":"kafka://localhost:1","protocol":"kafka","options":options,"body":body});
        crate::run(
            &request,
            &AtomicBool::new(false),
            &mpsc::channel().1,
            &mut |_| panic!("Unexpected broker activity"),
        )
        .unwrap()
    }

    fn spec(payload: Value) -> Value {
        let doc = json!({"asyncapi":"3.0.0","channels":{"events":{"address":"orders",
            "messages":{"created":{"payload":payload}}}}});
        json!({"asyncApi":doc.to_string(),"topic":"orders"})
    }

    #[test]
    fn v3_picker_resolves_local_channel_message_and_payload_without_a_broker() {
        let source = r##"asyncapi: '3.0.0'
channels:
  queue:
    $ref: '#/components/channels/queue'
components:
  channels:
    queue:
      address: orders
      messages:
        created:
          $ref: '#/components/messages/order'
  messages:
    order:
      payload:
        schemaFormat: application/schema+json;version=draft-07
        schema:
          $ref: '#/components/schemas/order'
  schemas:
    order:
      type: object
      properties:
        id:
          $ref: '#/components/schemas/order~1id'
        labels:
          type: array
          items:
            type: string
      required: [id]
      additionalProperties: false
    order/id:
      type: integer
      minimum: 42
"##;
        let mut options = json!({"asyncApi":source});
        let menu = inspect(options.clone(), "");
        assert_eq!(menu["topics"], json!(["orders"]));
        assert_eq!(menu["schemaValidation"]["reason"], "topic");
        options["topic"] = json!("orders");
        let preview = inspect(options.clone(), r#"{"id":42}"#);
        assert_eq!(preview["selected"], "created");
        assert_eq!(preview["payload"]["properties"]["id"]["type"], "integer");
        assert_eq!(preview["example"], json!({"id":42,"labels":["example"]}));
        assert_eq!(preview["schemaValidation"]["status"], "valid");
        options["validationOnly"] = json!(true);
        let live = inspect(options.clone(), r#"{"id":42}"#);
        assert_eq!(live["schemaValidation"]["status"], "valid");
        assert!(live.get("payload").is_none());
        assert!(live.get("example").is_none());
        let linked = link(&options, "orders");
        for raw in [
            r#"{"id":1}"#,
            r#"{"id":42,"extra":false}"#,
            r#"{"id":42,"labels":[true]}"#,
            r#"{"id":"sensitive-customer-value"}"#,
            "{}",
            "broken",
        ] {
            let result = check(&linked, Some(raw.as_bytes())).unwrap();
            assert_eq!(result["status"], "invalid");
            assert!(!result.to_string().contains("sensitive-customer-value"));
        }
        assert_eq!(check(&linked, None).unwrap()["reason"], "tombstone");
        assert_eq!(
            check(&link(&options, "missing"), Some(b"{}")).unwrap()["status"],
            "unvalidated"
        );
    }

    #[test]
    fn v2_ambiguous_or_stale_links_require_an_explicit_choice() {
        let doc = json!({"asyncapi":"2.6.0","channels":{"events":{"publish":{"message":{"oneOf":[
            {"name":"event","payload":{"type":"number"},"examples":[{"payload":"bad"},{"payload":12}]},
            {"name":"key","payload":{"type":"string","pattern":"^[a-z]{3}$"}}
        ]}}}}});
        let mut opts = json!({"topic":"events","asyncApi":doc.to_string()});
        let result = inspect(opts.clone(), "123");
        assert_eq!(
            result["choices"],
            json!(["publish / event", "publish / key"])
        );
        assert_eq!(result["schemaValidation"]["reason"], "message");
        opts["asyncMessage"] = json!("publish / missing");
        assert_eq!(
            inspect(opts.clone(), "123")["schemaValidation"]["status"],
            "unvalidated"
        );
        opts["asyncMessage"] = json!("publish / event");
        assert_eq!(inspect(opts.clone(), "123")["example"], 12);
        opts["asyncMessage"] = json!("publish / key");
        opts["binary"] = json!(true);
        let result = inspect(opts.clone(), "ImFiYyI=");
        assert_eq!(result["schemaValidation"]["status"], "valid");
        assert!(result.get("example").is_none());
        assert_eq!(inspect(opts, "!")["schemaValidation"]["reason"], "binary");
    }

    #[test]
    fn unsupported_formats_external_references_and_cycles_never_pass() {
        for payload in [
            json!({"$ref":"https://example.test/secret.json"}),
            json!({"$ref":"file:///tmp/schema"}),
            json!({"$ref":"#/channels/events/messages/created/payload"}),
            json!({"$ref":"#/missing"}),
            json!({"$dynamicRef":"#/missing"}),
            json!({"schemaFormat":"application/schema+json;version=draft-04","schema":{"type":"object"}}),
            json!({"properties":{"optional":{"$ref":"#/missing"}}}),
            json!({"type":"unknown"}),
            json!({"schemaFormat":"application/vnd.apache.avro+json","schema":{"type":"record"}}),
        ] {
            let result = inspect(spec(payload), "{}");
            assert_eq!(
                result["schemaValidation"]["status"], "unvalidated",
                "{result}"
            );
            assert!(result.get("payload").is_none());
            assert!(result.get("example").is_none());
        }
        assert!(link(&json!({}), "orders").is_none());
    }

    #[test]
    fn document_limits_and_exponential_refs_are_bounded() {
        let mut definitions = json!({"item0":{"type":"number"}});
        for i in 1..16 {
            let key = format!("#/definitions/item{}", i - 1);
            definitions[format!("item{i}")] = json!({"anyOf":[{"$ref":key},{"$ref":key}]});
        }
        let doc = json!({"asyncapi":"2.6.0","definitions":definitions,
           "channels":{"events":{"subscribe":{"message":{"payload":{"$ref":"#/definitions/item15"}}}}}});
        assert_eq!(
            inspect(json!({"asyncApi":doc.to_string(),"topic":"events"}), "42")["schemaValidation"]
                ["reason"],
            "limit"
        );
        let result = inspect(json!({"asyncApi":" ".repeat(MAX_SPEC+1)}), "42");
        assert_eq!(result["schemaValidation"]["reason"], "limit");
        for source in [
            "asyncapi: 3.0.0\n---\nasyncapi: 2.0.0",
            "asyncapi: '3.0.0'\nanchors: &a [1]\nexpanded: *a",
        ] {
            assert!(document(source).is_err());
        }
    }
}
