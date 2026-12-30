//! Projections keep image metadata, full environment variables and credentials
//! out of routine refreshes. A detailed inspection is always user-initiated.
use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) fn compose_files(root: &Path) -> Reply<Vec<String>> {
    let mut names = Vec::new();
    for item in std::fs::read_dir(root)
        .map_err(|_| "invalid_path")?
        .take(4096)
        .flatten()
    {
        let Ok(name) = item.file_name().into_string() else {
            continue;
        };
        if name.contains("compose")
            && (name.ends_with(".yaml") || name.ends_with(".yml"))
            && !name.chars().any(char::is_control)
            && item.file_type().is_ok_and(|t| t.is_file())
        {
            names.push(name)
        }
    }
    names.sort_by_key(|n| {
        (
            !matches!(
                n.as_str(),
                "compose.yaml" | "compose.yml" | "docker-compose.yaml" | "docker-compose.yml"
            ),
            n.clone(),
        )
    });
    names.truncate(80);
    Ok(names)
}

fn decode(s: &str) -> Reply<Value> {
    serde_json::from_str(s).map_err(|_| "docker_response".into())
}

fn records(source: &str) -> Reply<Vec<Value>> {
    if source.trim_start().starts_with('[') {
        return serde_json::from_str(source).map_err(|_| "docker_response".into());
    }
    source
        .lines()
        .filter(|s| !s.trim().is_empty())
        .map(decode)
        .collect()
}

fn valid_target(args: &Value) -> Reply<&str> {
    args["id"]
        .as_str()
        .filter(|s| {
            s.len() <= 512
                && s.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b".:@_-+/".contains(&c))
        })
        .ok_or_else(|| INVALID.into())
}

// JSON history uses builder/node/ref. The logs command takes just the ref
// on the selected builder. Validate the part we actually pass as an argument.
fn build_ref(args: &Value) -> Reply<&str> {
    valid_target(args)?
        .rsplit('/')
        .next()
        .filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric()))
        .ok_or_else(|| INVALID.into())
}

fn container(args: &Value) -> Reply<&str> {
    valid_target(args).and_then(|s| {
        if (12..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit()) {
            Ok(s)
        } else {
            Err(INVALID.into())
        }
    })
}

fn field(value: &Value, name: &str) -> String {
    value[name].as_str().unwrap_or_default().to_owned()
}

fn summary(v: &Value, root: &Path) -> Value {
    let name = field(v, "name");
    let labels = &v["labels"];
    let project = field(labels, "com.docker.compose.project");
    let service = field(labels, "com.docker.compose.service");
    let files = field(labels, "com.docker.compose.project.config_files");
    let file = Path::new(&files)
        .strip_prefix(root)
        .ok()
        .and_then(Path::to_str)
        .filter(|v| !v.contains(','));
    let depends = field(labels, "com.docker.compose.depends_on")
        .split(',')
        .filter_map(|part| {
            part.split(':')
                .next()
                .filter(|s| !s.is_empty())
                .map(String::from)
        })
        .collect::<Vec<_>>();
    let networks = v["nets"]
        .as_object()
        .map(|items| items.keys().collect::<Vec<_>>())
        .unwrap_or_default();
    let volumes = v["mounts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["Type"] == "volume")
        .filter_map(|m| m["Name"].as_str())
        .collect::<Vec<_>>();
    let mut ports = vec![];
    for (target, bindings) in v["ports"].as_object().into_iter().flatten() {
        for binding in bindings.as_array().into_iter().flatten() {
            let Some(host) = binding["HostPort"]
                .as_str()
                .and_then(|s| s.parse::<u16>().ok())
            else {
                continue;
            };
            let ip = field(binding, "HostIp");
            // Docker can report IPv6 first for a dual-stack port. Keep one
            // entry, preferring a binding reachable by our loopback clients.
            if let Some(port) = ports
                .iter_mut()
                .find(|p: &&mut Value| p["host"] == host && p["target"] == target.as_str())
            {
                if matches!(ip.as_str(), "127.0.0.1" | "0.0.0.0") {
                    port["ip"] = Value::String(ip);
                }
            } else {
                ports.push(json!({"host":host,"target":target,"ip":ip}));
            }
        }
    }
    json!({"id":v["id"], "name":name.trim_start_matches('/'),"image":v["image"],"state":v["state"],
        "health":v["health"],"started":v["started"],"project":project,"file":file,"service":service,
        "depends":depends,"networks":networks,"volumes":volumes,"ports":ports})
}

// A short-lived container can disappear between ps and batch inspection.
// Repeat only this read-only projection, once. A real daemon error must surface.
fn inventory_batch(mut read: impl FnMut() -> Reply<Vec<Value>>) -> Reply<Vec<Value>> {
    match read() {
        Err(e) if e.contains("No such object:") || e.contains("No such container:") => read(),
        result => result,
    }
}

fn container_rows(engine: &Engine) -> Reply<Vec<Value>> {
    let ids = engine.read(&["ps", "--all", "--no-trunc", "--quiet"])?;
    let ids = ids
        .lines()
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .collect::<Vec<_>>();
    let mut containers = vec![];
    // Only request the fields used in the dispatcher. No per-container process.
    let format = r#"{"id":{{json .Id}},"name":{{json .Name}},"image":{{json .Config.Image}},"state":{{json .State.Status}},"health":{{with index .State "Health"}}{{json .Status}}{{else}}null{{end}},"started":{{json .State.StartedAt}},"labels":{{json .Config.Labels}},"nets":{{json .NetworkSettings.Networks}},"ports":{{json .NetworkSettings.Ports}},"mounts":{{json .Mounts}}}"#;
    for chunk in ids.chunks(128) {
        let mut argv = vec!["container", "inspect", "--format", format];
        argv.extend(chunk);
        for item in records(&engine.read(&argv)?)? {
            containers.push(summary(&item, &engine.project))
        }
    }
    Ok(containers)
}

fn snapshot(engine: &Engine) -> Reply<Value> {
    let containers = inventory_batch(|| container_rows(engine))?;
    let list = |kind: &str| records(&engine.read(&[kind, "ls", "--format", "json"])?);
    let images = records(&engine.read(&["image", "ls", "--no-trunc", "--format", "json"])?)?;
    let networks = list("network")?;
    let volumes = list("volume")?;
    let project_list = engine
        .compose(&["ls".into(), "-a".into(), "--format".into(), "json".into()])
        .and_then(|v| records(&v));
    let mut projects = project_list.clone().unwrap_or_default();
    for project in &mut projects {
        project["localFile"] = json!(
            project["ConfigFiles"]
                .as_str()
                .filter(|s| !s.contains(','))
                .and_then(|s| Path::new(s).strip_prefix(&engine.project).ok())
                .and_then(Path::to_str)
        );
    }
    Ok(
        json!({"containers":containers,"images":images,"networks":networks,"volumes":volumes,
        "files":compose_files(&engine.project)?,"projects":projects,"composeError":project_list.err()}),
    )
}

fn redact(value: &mut Value) {
    match value {
        Value::Array(a) => a.iter_mut().for_each(redact),
        Value::Object(obj) => {
            for (k, v) in obj {
                let key = k.to_ascii_lowercase();
                if key == "env"
                    || key == "auth"
                    || key.contains("password")
                    || key.contains("secret")
                    || key.contains("token")
                    || key.contains("api_key")
                {
                    *v = json!("[redacted]");
                } else {
                    redact(v);
                }
            }
        }
        _ => {}
    }
}

fn events(engine: &Engine) -> Reply<Value> {
    let until = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| INVALID)?
        .as_secs()
        .saturating_sub(1);
    let text = engine.read(&[
        "events",
        "--since",
        "24h",
        "--until",
        &until.to_string(),
        "--filter",
        "type=container",
        "--format",
        "{{json .}}",
    ])?;
    let items=records(&text)?.into_iter().rev().filter(|v|!field(v,"Action").starts_with("exec_")).take(100).map(|v|{
        let attributes=&v["Actor"]["Attributes"];
        json!({"time":v["time"],"action":v["Action"],"id":v["Actor"]["ID"],"name":attributes["name"],"project":attributes["com.docker.compose.project"],"service":attributes["com.docker.compose.service"]})
    }).collect::<Vec<_>>();
    Ok(json!(items))
}

// Older Buran clients only send a port. The address and path are always fixed
// here, regardless of which web protocol the user chose in the module.
fn browser_target(args: &Value) -> Reply<(u64, String)> {
    let port = args["port"]
        .as_u64()
        .filter(|n| (1..=65535).contains(n))
        .ok_or(INVALID)?;
    let scheme = match args.get("scheme") {
        None => "http",
        Some(value) => value
            .as_str()
            .filter(|s| matches!(*s, "http" | "https"))
            .ok_or(INVALID)?,
    };
    Ok((port, format!("{scheme}://127.0.0.1:{port}/")))
}

pub(super) fn read(engine: &Engine, op: &str, args: &Value) -> Reply<Value> {
    match op {
        "open_port" => {
            let (port, url) = browser_target(args)?;
            let bindings = decode(&engine.read(&[
                "container",
                "inspect",
                "--format",
                "{{json .NetworkSettings.Ports}}",
                container(args)?,
            ])?)?;
            let published = bindings
                .as_object()
                .into_iter()
                .flatten()
                .any(|(key, values)| {
                    key.ends_with("/tcp")
                        && values.as_array().into_iter().flatten().any(|v| {
                            v["HostPort"] == port.to_string()
                                && matches!(
                                    v["HostIp"].as_str(),
                                    Some("127.0.0.1" | "0.0.0.0" | "::")
                                )
                        })
                });
            if !published {
                return Err(INVALID.into());
            }
            let mut cmd = Command::new("/usr/bin/open");
            cmd.env_clear().arg(url);
            execute(cmd, engine.cancel, 10, false)?;
            Ok(Value::Null)
        }
        "snapshot" => snapshot(engine),
        "events" => events(engine),
        "stats" => Ok(json!(records(&engine.read(&[
            "stats",
            "--no-stream",
            "--no-trunc",
            "--format",
            "json"
        ])?)?)),
        "inspect" => {
            let kind = args["kind"]
                .as_str()
                .filter(|s| matches!(*s, "container" | "image" | "volume" | "network"))
                .ok_or(INVALID)?;
            let mut item = decode(&engine.read(&[
                kind,
                "inspect",
                "--format",
                "{{json .}}",
                valid_target(args)?,
            ])?)?;
            redact(&mut item);
            Ok(item)
        }
        "logs" => {
            let count = args
                .get("tail")
                .map_or(Some(250), Value::as_u64)
                .filter(|n| (1..=2000).contains(n))
                .ok_or(INVALID)?;
            let out = engine.invoke(
                "docker",
                &[
                    "logs".into(),
                    "--timestamps".into(),
                    "--tail".into(),
                    count.to_string(),
                    container(args)?.into(),
                ],
                20,
                true,
            )?;
            // Docker splits stderr and stdout for non-TTY workloads.
            let mut lines = out.lines().collect::<Vec<_>>();
            lines.sort_by_key(|s| s.split_once(' ').map(|p| p.0));
            let mut text = lines.join("\n");
            if text.len() > 96 * 1024 {
                text.drain(..text.ceil_char_boundary(text.len() - 96 * 1024));
            }
            Ok(json!({"output":text}))
        }
        "system" => Ok(
            json!({"version":engine.read(&["version","--format","{{.Server.Version}}"])?.trim(),
            "disk":records(&engine.read(&["system","df","--format","json"])?)?,
            "capacity":decode(&engine.read(&["info","--format",r#"{"cpu":{{.NCPU}},"memory":{{.MemTotal}},"os":{{json .OperatingSystem}},"arch":{{json .Architecture}}}"#])?)?}),
        ),
        "builds" => {
            let args = ["buildx", "history", "ls", "--format", "json"].map(String::from);
            let mut builds = records(&engine.run(&args)?)?;
            builds.truncate(100);
            Ok(json!(builds))
        }
        "history" => Ok(json!(records(&engine.read(&[
            "image",
            "history",
            "--format",
            "json",
            valid_target(args)?
        ])?)?)),
        "processes" | "changes" => Ok(
            json!({"output":engine.read(&[if op=="changes"{"diff"}else{"top"},container(args)?])?}),
        ),
        "build_logs" => Ok(
            json!({"output":engine.run(&["buildx","history","logs",build_ref(args)?].map(String::from))?}),
        ),
        _ => Err(INVALID.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn browser_target_only_allows_web_schemes_on_loopback() {
        let legacy = json!({"port":8080});
        assert_eq!(browser_target(&legacy).unwrap().1, "http://127.0.0.1:8080/");
        for scheme in ["http", "https"] {
            let args = json!({"port":41238,"scheme":scheme,"host":"ignored"});
            assert_eq!(
                browser_target(&args).unwrap(),
                (41238, format!("{scheme}://127.0.0.1:41238/"))
            );
        }
        for scheme in [json!("file"), json!("https://example.test"), Value::Null] {
            assert!(browser_target(&json!({"port":443,"scheme":scheme})).is_err());
        }
        for port in [json!(0), json!(65536), json!("80/")] {
            assert!(browser_target(&json!({"port":port})).is_err());
        }
    }

    #[test]
    fn disappearing_service_only_retries_the_read_once() {
        let mut reads = [
            Err("Error: No such object: abc".into()),
            Ok(vec![json!("db")]),
        ]
        .into_iter();
        assert_eq!(
            inventory_batch(|| reads.next().unwrap()).unwrap(),
            vec![json!("db")]
        );
        for (message, expected) in [
            ("cancelled", 1),
            ("engine_unavailable", 1),
            ("No such container: abc", 2),
        ] {
            let mut count = 0;
            let result = inventory_batch(|| {
                count += 1;
                Err(message.into())
            });
            assert_eq!(result.unwrap_err(), message);
            assert_eq!(count, expected);
        }
    }

    #[test]
    fn dual_stack_service_prefers_the_published_local_ipv4_port() {
        for ips in [["::", "127.0.0.1"], ["127.0.0.1", "::"]] {
            let ports = ips.map(|ip| json!({"HostIp":ip,"HostPort":"8181"}));
            let data = summary(&json!({"ports":{"80/tcp":ports}}), Path::new("/project"));
            assert_eq!(
                data["ports"],
                json!([{"host":8181,"ip":"127.0.0.1","target":"80/tcp"}])
            );
        }
    }

    #[test]
    fn summary_never_infers_dependencies_from_network_membership() {
        let obj = json!({"name":"/site-web","image":"nginx","id":"123","state":"running","labels":{"com.docker.compose.project":"site","com.docker.compose.service":"web","com.docker.compose.project.config_files":"/code/compose.yml","com.docker.compose.depends_on":"api:service_started:false,db:service_healthy:false","password":"hidden"},"nets":{"site":{}}, "mounts":[{"Type":"volume","Name":"data"},{"Type":"bind","Source":"/secret"}],"ports":{"80/tcp":[{"HostPort":"8080"},{"HostPort":"8080"}]}});
        let projected = summary(&obj, Path::new("/code"));
        assert_eq!(projected["depends"], json!(["api", "db"]));
        assert_eq!(projected["file"], "compose.yml");
        assert_eq!(projected["volumes"], json!(["data"]));
        assert_eq!(projected["ports"].as_array().unwrap().len(), 1);
        assert!(!projected.to_string().contains("hidden"));
        assert!(summary(&obj, Path::new("/different"))["file"].is_null());
    }
    #[test]
    fn inspect_masks_nested_env_and_credentials() {
        let mut obj =
            json!({"Config":{"Env":["PASSWORD=abc"],"Labels":{"token":"abc","safe":"demo"}}});
        redact(&mut obj);
        assert!(!obj.to_string().contains("abc"));
        assert_eq!(obj["Config"]["Labels"]["safe"], "demo")
    }
    #[test]
    fn build_refs_resolve_to_the_local_record_id() {
        for value in ["abc123", "default/default/abc123"] {
            assert_eq!(build_ref(&json!({"id":value})).unwrap(), "abc123");
        }
        for value in ["default/default/--help", "node/", "node/.."] {
            assert!(build_ref(&json!({"id":value})).is_err());
        }
    }
    #[test]
    fn read_targets_cannot_add_flags() {
        for bad in ["-a", "--size", "a\nb", "a b", ""] {
            assert!(valid_target(&json!({"id":bad})).is_err());
        }
    }
}
