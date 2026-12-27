//! Fixed Docker and Compose operations. The module supplies data, never a host command line.
//! Compose files still require a trusted project: the CLI resolves includes and interpolation.
use super::*;

const BAD_PATH: &str = "invalid_path";
const CONFIRM: &str = "confirmation_required";
const UNSAFE_COMPOSE: &str = "unsafe_compose";

pub(super) fn handle(engine: &Engine, op: &str, args: &Value) -> Reply<Value> {
    let output = if let Some(action) = op.strip_prefix("compose_") {
        let (mut prefix, command) = compose_args(&engine.project, action, args)?;
        // Normalize paths and service options before allowing a project to run.
        // Keep this intermediate output private. It can contain interpolated values.
        let mut check = prefix.clone();
        check.extend(words(&[
            "--profile",
            "*",
            "config",
            "--format",
            "json",
            "--no-env-resolution",
        ]));
        let resolved = engine.compose(&check)?;
        let model = serde_json::from_str(&resolved).map_err(|_| UNSAFE_COMPOSE)?;
        let starts = matches!(action, "up" | "start" | "restart");
        let shared_files = validate_model(
            &engine.project,
            &model,
            !starts || args["allowPublished"] == true,
        )?;
        if starts && engine.managed && shared_files {
            require_project_share(engine)?;
        }
        prefix.extend(command);
        engine.compose(&prefix)?
    } else {
        engine.run(&docker_args(&engine.project, op, args)?)?
    };
    Ok(json!({"output":output}))
}

fn words(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| (*part).to_owned()).collect()
}

fn fields(args: &Value, keys: &[&str], destructive: bool) -> Reply<()> {
    let object = args.as_object().ok_or(INVALID)?;
    if destructive && args["confirmed"] != true {
        return Err(CONFIRM.into());
    }
    if object.iter().any(|(key, value)| {
        if key == "confirmed" {
            !value.is_boolean()
        } else {
            !keys.contains(&key.as_str())
        }
    }) {
        return Err(INVALID.into());
    }
    Ok(())
}

fn valid_name(value: &str) -> bool {
    value.len() <= 128
        && value
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn name(value: &Value) -> Reply<&str> {
    value
        .as_str()
        .filter(|s| valid_name(s))
        .ok_or_else(|| INVALID.into())
}

fn image(value: &Value) -> Reply<&str> {
    // Let the engine validate registry-specific syntax. Forbid flags, URL schemes,
    // filesystem references, embedded credentials and all non-reference characters.
    let image = value.as_str().ok_or(INVALID)?;
    let (reference, digest) = image
        .split_once('@')
        .map_or((image, None), |(s, d)| (s, Some(d)));
    if image.len() > 512
        || !reference
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        || !reference
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-:/".contains(&b))
        || reference.split('/').any(|p| matches!(p, "" | "." | ".."))
        || digest.is_some_and(|d| {
            !d.strip_prefix("sha256:")
                .is_some_and(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()))
        })
    {
        return Err(INVALID.into());
    }
    Ok(image)
}

fn valid_port(mapping: &str) -> bool {
    let mapping = mapping
        .strip_suffix("/tcp")
        .or_else(|| mapping.strip_suffix("/udp"))
        .unwrap_or(mapping);
    let Some((host, target)) = mapping
        .strip_prefix("127.0.0.1:")
        .and_then(|s| s.split_once(':'))
    else {
        return false;
    };
    [host, target]
        .iter()
        .all(|s| s.bytes().all(|b| b.is_ascii_digit()) && s.parse::<u16>().is_ok_and(|n| n > 0))
}

fn valid_env(binding: &str) -> bool {
    // A bare variable name would copy a value from the host.
    binding.split_once('=').is_some_and(|(key, _)| {
        key.as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
            && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    })
}

fn valid_volume(binding: &str) -> bool {
    let binding = binding
        .strip_suffix(":ro")
        .or_else(|| binding.strip_suffix(":rw"))
        .unwrap_or(binding);
    binding.split_once(':').is_some_and(|(source, target)| {
        valid_name(source)
            && !target.contains([':', '\\', ','])
            && target
                .strip_prefix('/')
                .is_some_and(|path| path.split('/').all(|p| !matches!(p, "" | "." | "..")))
    })
}

fn append_list(
    output: &mut Vec<String>,
    args: &Value,
    key: &str,
    flag: Option<&str>,
    limit: usize,
    valid: fn(&str) -> bool,
) -> Reply<()> {
    let Some(items) = args.get(key) else {
        return Ok(());
    };
    let list = items
        .as_array()
        .filter(|list| list.len() <= limit)
        .ok_or(INVALID)?;
    for item in list {
        let s = item.as_str().ok_or(INVALID)?;
        if s.len() > 4096 || s.chars().any(char::is_control) || !valid(s) {
            return Err(INVALID.into());
        }
        if let Some(flag) = flag {
            output.push(flag.into());
        }
        output.push(s.to_owned());
    }
    Ok(())
}

fn run_args(args: &Value) -> Reply<Vec<String>> {
    fields(
        args,
        &[
            "image", "name", "ports", "env", "volumes", "network", "restart", "command",
        ],
        false,
    )?;
    let mut output = words(&["container", "run", "--detach"]);
    if let Some(value) = args.get("name") {
        output.extend(words(&["--name", name(value)?]));
    }
    if let Some(value) = args.get("network") {
        let network = name(value)?;
        if network.eq_ignore_ascii_case("host") {
            return Err(INVALID.into());
        }
        output.extend(words(&["--network", network]));
    }
    if let Some(value) = args.get("restart") {
        let policy = value.as_str().ok_or(INVALID)?;
        if !matches!(policy, "no" | "always" | "unless-stopped" | "on-failure") {
            return Err(INVALID.into());
        }
        output.extend(words(&["--restart", policy]));
    }
    append_list(
        &mut output,
        args,
        "ports",
        Some("--publish"),
        64,
        valid_port,
    )?;
    append_list(&mut output, args, "env", Some("--env"), 128, valid_env)?;
    append_list(
        &mut output,
        args,
        "volumes",
        Some("--volume"),
        64,
        valid_volume,
    )?;
    // Everything following IMAGE belongs to the container's argv, including flags.
    output.extend(words(&["--", image(&args["image"])?]));
    append_list(&mut output, args, "command", None, 128, |_| true)?;
    if output.iter().map(|s| s.len() + 1).sum::<usize>() > 96 * 1024 {
        return Err(INVALID.into());
    }
    Ok(output)
}

fn inside(root: &Path, path: &Path, directory: bool) -> Reply<PathBuf> {
    let resolved = path.canonicalize().map_err(|_| BAD_PATH)?;
    let relative = resolved.strip_prefix(root).map_err(|_| BAD_PATH)?;
    if relative
        .iter()
        .any(|p| p.as_encoded_bytes().eq_ignore_ascii_case(b".git"))
        || (directory && !resolved.is_dir())
        || (!directory && !resolved.is_file())
    {
        return Err(BAD_PATH.into());
    }
    Ok(resolved)
}

fn relative(root: &Path, path: &str, directory: bool) -> Reply<PathBuf> {
    if path.is_empty()
        || path.starts_with('-')
        || path.len() > 4096
        || path.contains('\\')
        || path.chars().any(char::is_control)
        || Path::new(path).is_absolute()
        || path
            .split('/')
            .any(|p| p == ".." || p.eq_ignore_ascii_case(".git"))
    {
        return Err(BAD_PATH.into());
    }
    inside(root, &root.join(path), directory)
}

fn build_args(project: &Path, args: &Value) -> Reply<Vec<String>> {
    fields(args, &["image", "dockerfile", "contextDir"], false)?;
    let root = project.canonicalize().map_err(|_| BAD_PATH)?;
    let context = match args.get("contextDir") {
        Some(s) => relative(&root, s.as_str().ok_or(BAD_PATH)?, true)?,
        None => root.clone(),
    };
    let dockerfile = match args.get("dockerfile") {
        Some(s) => relative(&root, s.as_str().ok_or(BAD_PATH)?, false)?,
        None => inside(&root, &context.join("Dockerfile"), false)?,
    };
    Ok(words(&[
        "buildx",
        "build",
        "--load",
        "--tag",
        image(&args["image"])?,
        "--file",
        dockerfile.to_str().ok_or(BAD_PATH)?,
        context.to_str().ok_or(BAD_PATH)?,
    ]))
}

fn docker_args(project: &Path, op: &str, args: &Value) -> Reply<Vec<String>> {
    let (kind, action) = op.split_once('_').ok_or(INVALID)?;
    let destructive = matches!(action, "remove" | "push");
    let verb = if action == "remove" { "rm" } else { action };
    match (kind, action) {
        ("container", "start" | "stop" | "restart" | "pause" | "unpause" | "remove") => {
            fields(args, &["id"], destructive)?;
            Ok(words(&[kind, verb, name(&args["id"])?]))
        }
        ("container", "rename") => {
            fields(args, &["id", "name"], false)?;
            Ok(words(&[
                kind,
                verb,
                name(&args["id"])?,
                name(&args["name"])?,
            ]))
        }
        ("container", "run") => run_args(args),
        ("image", "pull" | "push" | "remove") => {
            fields(args, &["image"], destructive)?;
            Ok(words(&[kind, verb, image(&args["image"])?]))
        }
        ("image", "tag") => {
            fields(args, &["image", "tag"], false)?;
            Ok(words(&[
                kind,
                verb,
                image(&args["image"])?,
                image(&args["tag"])?,
            ]))
        }
        ("image", "build") => build_args(project, args),
        ("volume" | "network", "create" | "remove") => {
            fields(args, &["name"], destructive)?;
            Ok(words(&[kind, verb, name(&args["name"])?]))
        }
        ("network", "connect" | "disconnect") => {
            fields(args, &["name", "id"], false)?;
            let network = name(&args["name"])?;
            if network.eq_ignore_ascii_case("host") {
                return Err(INVALID.into());
            }
            Ok(words(&[kind, verb, network, name(&args["id"])?]))
        }
        _ => Err(INVALID.into()),
    }
}

fn compose_args(project: &Path, action: &str, args: &Value) -> Reply<(Vec<String>, Vec<String>)> {
    let keys: &[&str] = match action {
        "up" => &["file", "projectName", "service", "build", "allowPublished"],
        "start" | "restart" => &["file", "projectName", "service", "allowPublished"],
        "down" | "config" => &["file", "projectName"],
        "stop" | "logs" | "pull" | "build" => &["file", "projectName", "service"],
        _ => return Err(INVALID.into()),
    };
    fields(args, keys, action == "down")?;
    if args.get("allowPublished").is_some_and(|v| !v.is_boolean()) {
        return Err(INVALID.into());
    }
    let root = project.canonicalize().map_err(|_| BAD_PATH)?;
    let path = relative(&root, args["file"].as_str().ok_or(BAD_PATH)?, false)?;
    if !matches!(
        path.extension().and_then(|s| s.to_str()),
        Some("yaml" | "yml")
    ) {
        return Err(BAD_PATH.into());
    }
    let mut prefix = words(&["-f", path.to_str().ok_or(BAD_PATH)?]);
    if let Some(project) = args.get("projectName") {
        let label = name(project)?;
        if label.contains('.') || label.bytes().any(|b| b.is_ascii_uppercase()) {
            return Err(INVALID.into());
        }
        prefix.extend(words(&["--project-name", label]));
    }
    let mut command = words(&[action]);
    match action {
        "up" => {
            command.push("--detach".into());
            if let Some(build) = args.get("build") {
                if build.as_bool().ok_or(INVALID)? {
                    command.push("--build".into());
                }
            }
        }
        "logs" => command.extend(words(&["--no-color", "--tail", "200"])),
        "config" => command.extend(words(&["--no-env-resolution", "--no-interpolate"])),
        _ => {}
    }
    if let Some(service) = args.get("service") {
        command.push(name(service)?.to_owned());
    }
    Ok((prefix, command))
}

// Docker creates missing bind sources in the guest. Without a real share the
// service would appear to work while silently writing to a different directory.
fn has_project_share(project: &Path, mounts: &str) -> bool {
    mounts.lines().any(|line| {
        let Some((fields, fs)) = line.split_once(" - ") else {
            return false;
        };
        if !matches!(
            fs.split_whitespace().next(),
            Some("virtiofs" | "9p" | "fuse.sshfs")
        ) {
            return false;
        }
        let Some(raw) = fields.split_whitespace().nth(4) else {
            return false;
        };
        let decoded = raw
            .replace("\\040", " ")
            .replace("\\011", "\t")
            .replace("\\134", "\\");
        Path::new(&decoded) == project
    })
}

fn require_project_share(engine: &Engine) -> Reply<()> {
    let mut cmd = command("colima", &engine.home)?;
    cmd.args([
        "ssh",
        "--profile",
        PROFILE,
        "--",
        "cat",
        "/proc/self/mountinfo",
    ]);
    let mounts = execute(cmd, engine.cancel, 15, false)?;
    if !has_project_share(&engine.project, &mounts) {
        return Err("project_not_shared".into());
    }
    Ok(())
}

// Ask Compose to resolve the file, including profiled services, instead of trying
// to recognize unsafe YAML with string searches. The operator must still trust
// the project and the Docker daemon, including named resources already on it.
fn validate_model(project: &Path, model: &Value, allow_published: bool) -> Reply<bool> {
    let mut shared_files = false;
    let mut external_ports = false;
    let root = project.canonicalize().map_err(|_| BAD_PATH)?;
    let services = model["services"].as_object().ok_or(UNSAFE_COMPOSE)?;
    for kind in ["secrets", "configs", "volumes", "networks"] {
        if let Some(resources) = model.get(kind) {
            for item in resources.as_object().ok_or(UNSAFE_COMPOSE)?.values() {
                if let Some(file) = item.get("file") {
                    shared_files = true;
                    inside(&root, Path::new(file.as_str().ok_or(BAD_PATH)?), false)?;
                }
                if item.get("driver_opts").is_some()
                    || (kind == "networks" && item["name"] == "host")
                    || item
                        .get("driver")
                        .is_some_and(|d| !matches!(d.as_str(), Some("local" | "bridge")))
                {
                    return Err(UNSAFE_COMPOSE.into());
                }
            }
        }
    }
    for svc in services.values() {
        if !svc.is_object()
            || svc["privileged"] == true
            || svc["use_api_socket"] == true
            || ["pid", "ipc", "network_mode", "uts"]
                .iter()
                .any(|key| svc[*key] == "host")
            || [
                "provider",
                "devices",
                "volumes_from",
                "cap_add",
                "runtime",
                "credential_spec",
                "device_cgroup_rules",
            ]
            .iter()
            .any(|key| svc.get(*key).is_some())
        {
            return Err(UNSAFE_COMPOSE.into());
        }
        if let Some(build) = svc.get("build") {
            if build.get("additional_contexts").is_some()
                || build.get("ssh").is_some()
                || build.get("entitlements").is_some()
                || build["privileged"] == true
                || build["network"] == "host"
            {
                return Err(UNSAFE_COMPOSE.into());
            }
            let context = inside(
                &root,
                Path::new(build["context"].as_str().ok_or(BAD_PATH)?),
                true,
            )?;
            if build.get("dockerfile_inline").is_none() {
                let file = build["dockerfile"].as_str().unwrap_or("Dockerfile");
                inside(&root, &context.join(file), false)?;
            }
        }
        if let Some(mounts) = svc.get("volumes") {
            for mount in mounts.as_array().ok_or(UNSAFE_COMPOSE)? {
                match mount["type"].as_str() {
                    Some("volume" | "tmpfs") => {}
                    Some("bind") => {
                        shared_files = true;
                        let source = Path::new(mount["source"].as_str().ok_or(BAD_PATH)?);
                        inside(&root, source, source.is_dir())?;
                    }
                    _ => return Err(UNSAFE_COMPOSE.into()),
                }
            }
        }
        if let Some(files) = svc.get("env_file") {
            for file in files.as_array().ok_or(UNSAFE_COMPOSE)? {
                let path = file
                    .as_str()
                    .or_else(|| file["path"].as_str())
                    .ok_or(BAD_PATH)?;
                inside(&root, Path::new(path), false)?;
            }
        }
        if let Some(ports) = svc.get("ports") {
            for port in ports.as_array().ok_or(UNSAFE_COMPOSE)? {
                if !matches!(port["host_ip"].as_str(), Some("127.0.0.1" | "::1")) {
                    external_ports = true;
                }
            }
        }
    }
    if external_ports && !allow_published {
        return Err("compose_external_ports".into());
    }
    Ok(shared_files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;

    fn docker(op: &str, args: Value) -> Reply<Vec<String>> {
        docker_args(Path::new("."), op, &args)
    }

    #[test]
    fn buran_run_keeps_image_and_command_after_all_host_flags() {
        let args = docker(
            "container_run",
            json!({
                "image": "nginx:alpine",
                "name": "web",
                "network": "app",
                "restart": "unless-stopped",
                "ports": ["127.0.0.1:8080:80", "127.0.0.1:8053:53/udp"],
                "env": ["K=two words", "URL=https://example.org/?a=b"],
                "volumes": ["static:/html:ro"],
                "command": ["nginx", "-g", "daemon off;"]
            }),
        )
        .unwrap();
        assert_eq!(
            args,
            words(&[
                "container",
                "run",
                "--detach",
                "--name",
                "web",
                "--network",
                "app",
                "--restart",
                "unless-stopped",
                "--publish",
                "127.0.0.1:8080:80",
                "--publish",
                "127.0.0.1:8053:53/udp",
                "--env",
                "K=two words",
                "--env",
                "URL=https://example.org/?a=b",
                "--volume",
                "static:/html:ro",
                "--",
                "nginx:alpine",
                "nginx",
                "-g",
                "daemon off;"
            ])
        );
        assert_eq!(
            docker(
                "image_tag",
                json!({"image":"redis:alpine","tag":"localhost:5000/cache:v1"})
            )
            .unwrap(),
            words(&["image", "tag", "redis:alpine", "localhost:5000/cache:v1"])
        );
        assert_eq!(
            docker("network_connect", json!({"name":"app","id":"web"})).unwrap(),
            words(&["network", "connect", "app", "web"])
        );
    }

    #[test]
    fn buran_rejects_command_line_and_host_access_options() {
        for (key, value) in [
            ("image", json!("--privileged")),
            ("network", json!("host")),
            ("network", json!("container:other")),
            ("name", json!("--detach")),
            ("ports", json!(["8080:80"])),
            ("ports", json!(["127.0.0.1:65536:80"])),
            ("ports", json!(["0.0.0.0:80:80"])),
            ("env", json!(["HOME"])),
            ("env", json!(["--flag=1"])),
            ("volumes", json!(["/tmp:/container"])),
            ("volumes", json!([".:/work"])),
            ("volumes", json!(["data:/a/../b"])),
            ("volumes", json!(["data:/app:rshared"])),
            ("command", json!("exec")),
            ("command", json!(vec!["noop"; 129])),
            ("env", json!(["A".repeat(4096) + "=1"])),
            ("restart", json!("always --privileged")),
            ("privileged", json!(true)),
        ] {
            let mut args = json!({"image":"redis:alpine"});
            args[key] = value;
            assert_eq!(docker("container_run", args).unwrap_err(), INVALID, "{key}");
        }
        for op in [
            "container_exec",
            "image_prune",
            "network_prune",
            "volume_prune",
            "system_prune",
            "run",
        ] {
            assert_eq!(docker(op, json!({})).unwrap_err(), INVALID);
        }
        assert!(docker("container_stop", json!({"id":"--help"})).is_err());
        assert!(docker("image_push", json!({"image":"user:pass@registry/app"})).is_err());
    }

    #[test]
    fn buran_removals_require_confirmation_and_never_force_or_prune() {
        for (op, key) in [
            ("volume_remove", "name"),
            ("container_remove", "id"),
            ("network_remove", "name"),
            ("image_remove", "image"),
        ] {
            let mut args = json!({});
            args[key] = json!("demo");
            assert_eq!(docker(op, args.clone()).unwrap_err(), CONFIRM);
            args["confirmed"] = json!("true");
            assert_eq!(docker(op, args.clone()).unwrap_err(), CONFIRM);
            args["confirmed"] = json!(true);
            assert_eq!(
                docker(op, args.clone()).unwrap(),
                words(&[op.split_once('_').unwrap().0, "rm", "demo"])
            );
            args["force"] = json!(true);
            assert_eq!(docker(op, args).unwrap_err(), INVALID);
        }
    }

    #[test]
    fn buran_compose_and_build_require_project_local_files() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap().join("workspace");
        let dir = root.join("deploy");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("Dockerfile"), "FROM nginx:alpine").unwrap();
        fs::write(dir.join("compose.yml"), "services: {}").unwrap();
        fs::write(tmp.path().join("outside.yml"), "services: {}").unwrap();
        symlink(tmp.path().join("outside.yml"), root.join("link.yml")).unwrap();
        let args = json!({"file":"deploy/compose.yml","projectName":"demo_1","service":"web","build":true});
        let (prefix, cmd) = compose_args(&root, "up", &args).unwrap();
        assert_eq!(
            prefix,
            words(&[
                "-f",
                dir.join("compose.yml").to_str().unwrap(),
                "--project-name",
                "demo_1"
            ])
        );
        assert_eq!(cmd, words(&["up", "--detach", "--build", "web"]));
        assert_eq!(compose_args(&root, "down", &args).unwrap_err(), CONFIRM);
        assert_eq!(
            compose_args(
                &root,
                "down",
                &json!({"file":"deploy/compose.yml","confirmed":true})
            )
            .unwrap()
            .1,
            words(&["down"])
        );
        for file in [
            "../outside.yml",
            "link.yml",
            "deploy/Dockerfile",
            "/tmp/compose.yml",
            "-",
        ] {
            assert!(compose_args(&root, "config", &json!({"file":file})).is_err());
        }
        for arg in [
            json!({"file":"deploy/compose.yml","service":"--help"}),
            json!({"file":"deploy/compose.yml","projectName":"--file"}),
        ] {
            assert!(compose_args(&root, "up", &arg).is_err());
        }
        let build = docker_args(
            &root,
            "image_build",
            &json!({"image":"web:local","contextDir":"deploy"}),
        )
        .unwrap();
        assert_eq!(
            build,
            words(&[
                "buildx",
                "build",
                "--load",
                "--tag",
                "web:local",
                "--file",
                dir.join("Dockerfile").to_str().unwrap(),
                dir.to_str().unwrap()
            ])
        );
        assert!(
            docker_args(
                &root,
                "image_build",
                &json!({"image":"app","dockerfile":"link.yml"})
            )
            .is_err()
        );
    }

    #[test]
    fn bind_mounts_require_the_requested_project_and_public_ports_require_a_decision() {
        let line = r"40 80 0:30 / /work/my\040project rw - virtiofs mount rw";
        assert!(has_project_share(Path::new("/work/my project"), line));
        assert!(!has_project_share(Path::new("/work"), line));
        assert!(!has_project_share(
            Path::new("/work/my project"),
            &line.replace("virtiofs", "ext4")
        ));
        let dir = tempfile::tempdir().unwrap();
        let model = json!({"services":{"web":{"ports":[{"target":80,"published":"8080"}],
            "volumes":[{"type":"bind","source":dir.path()}]}}});
        assert_eq!(
            validate_model(dir.path(), &model, false).unwrap_err(),
            "compose_external_ports"
        );
        assert!(validate_model(dir.path(), &model, true).unwrap());
        assert!(
            validate_model(
                dir.path(),
                &json!({"services":{"bad":{"privileged":true}}}),
                true
            )
            .is_err()
        );
        assert_eq!(
            docker("image_push", json!({"image":"site:demo"})).unwrap_err(),
            CONFIRM
        );
        assert_eq!(
            docker("image_push", json!({"image":"site:demo","confirmed":true})).unwrap(),
            words(&["image", "push", "site:demo"])
        );
    }

    #[test]
    fn buran_checks_the_resolved_compose_model() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("project");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("Dockerfile"), "FROM nginx:alpine").unwrap();
        let mut model = json!({
            "services": {
                "web": {
                    "image": "nginx:alpine",
                    "build": {"context":root,"dockerfile":"Dockerfile"},
                    "ports": [{"host_ip":"127.0.0.1","target":80}]
                },
                "cache": {
                    "image": "redis:alpine",
                    "command": ["redis-server","--dir","/data"],
                    "volumes": [{"type":"volume","source":"data","target":"/data"}]
                }
            },
            "volumes": {"data":{"name":"test_data"}}
        });
        validate_model(&root, &model, false).unwrap();
        for svc in [
            json!({"provider":{"type":"custom"}}),
            json!({"privileged":true}),
            json!({"network_mode":"host"}),
            json!({"ports":[{"host_ip":"0.0.0.0"}]}),
            json!({"volumes":[{"type":"bind","source":tmp.path()}]}),
            json!({"build":{"context":"https://example.org/repo"}}),
        ] {
            model["services"]["cache"] = svc;
            assert!(validate_model(&root, &model, false).is_err());
        }
    }
}
