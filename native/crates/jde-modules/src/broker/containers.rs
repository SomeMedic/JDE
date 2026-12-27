//! The child never gets a socket, arbitrary argv or a Docker configuration.
//! Resolve the selected daemon on every operation. Never follow the current
//! Docker context, including after a disconnect or a failed VM start.
use super::{INVALID, Reply, process};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

mod actions;
mod inventory;
#[cfg(any(test, target_os = "macos"))]
mod terminal;
#[cfg(target_os = "macos")]
pub(crate) use terminal::Terminals;

const PROFILE: &str = "jde-buran";
const ENGINES: &[(&str, &str)] = &[
    (PROFILE, ".colima/jde-buran/docker.sock"),
    ("colima", ".colima/default/docker.sock"),
    ("desktop-linux", ".docker/run/docker.sock"),
    ("orbstack", ".orbstack/run/docker.sock"),
    ("default", "/var/run/docker.sock"),
];

fn home() -> Reply<PathBuf> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or_else(|| "home_unavailable".into())
}

fn socket(home: &Path, engine: &str) -> Reply<PathBuf> {
    ENGINES
        .iter()
        .find(|(id, _)| *id == engine)
        .map(|(_, path)| home.join(path))
        .ok_or_else(|| "unknown_engine".into())
}

fn executable(name: &str) -> Option<PathBuf> {
    [
        "/opt/homebrew/bin",
        "/usr/local/bin",
        "/Applications/Docker.app/Contents/Resources/bin",
    ]
    .into_iter()
    .map(|dir| Path::new(dir).join(name))
    .find(|path| path.is_file())
}

fn command(name: &str, home: &Path) -> Reply<Command> {
    let mut cmd = Command::new(executable(name).ok_or_else(|| format!("missing_{name}"))?);
    cmd.env_clear()
        .env("PATH", "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:/Applications/Docker.app/Contents/Resources/bin")
        .env("HOME", home)
        .env("LC_ALL", "en_US.UTF-8")
        .env("NO_COLOR", "1")
        .current_dir("/");
    Ok(cmd)
}

// This config is private to the managed engine. In particular, an uninstalled
// Docker Desktop can leave a broken desktop credential helper in ~/.docker.
fn managed_config(home: &Path) -> Reply<PathBuf> {
    use std::io::Write;
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    let dir = home.join(".colima/jde-buran/jde-docker");
    if !dir.parent().is_some_and(Path::is_dir) {
        return Err("engine_unavailable".into());
    }
    if !dir.exists() {
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&dir)
            .map_err(|_| "config_unavailable")?;
    }
    let path = dir.join("config.json");
    match std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path) {
        Ok(mut file) => file.write_all(br#"{"cliPluginsExtraDirs":["/opt/homebrew/lib/docker/cli-plugins","/usr/local/lib/docker/cli-plugins"]}"#).map_err(|_| "config_unavailable")?,
        Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists => {},
        Err(_) => return Err("config_unavailable".into())
    }
    Ok(dir)
}

struct Engine<'a> {
    project: PathBuf,
    home: PathBuf,
    endpoint: PathBuf,
    managed: bool,
    cancel: &'a AtomicBool,
}

fn execute(cmd: Command, cancel: &AtomicBool, timeout: u64, combined: bool) -> Reply<String> {
    let out = process::run_prepared(
        cmd,
        &[],
        cancel,
        Duration::from_secs(timeout),
        4 * 1024 * 1024,
        true,
    )?;
    let err = String::from_utf8_lossy(&out.stderr);
    if !out.status.success() {
        let reason = err.trim();
        if reason.contains("Cannot connect to the Docker daemon")
            || reason.contains("failed to connect to the docker API")
        {
            return Err("engine_unavailable".into());
        }
        if reason.is_empty() {
            return Err("docker_failed".into());
        }
        return Err(reason.chars().take(2800).collect());
    }
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    if combined && !err.is_empty() {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n')
        }
        text.push_str(&err);
    }
    Ok(text)
}

impl Engine<'_> {
    fn invoke(
        &self,
        program: &str,
        args: &[String],
        seconds: u64,
        combined: bool,
    ) -> Reply<String> {
        use std::os::unix::fs::FileTypeExt;
        if !self
            .endpoint
            .metadata()
            .is_ok_and(|m| m.file_type().is_socket())
        {
            return Err("engine_unavailable".into());
        }
        let mut cmd = command(program, &self.home)?;
        if self.managed {
            cmd.env("DOCKER_CONFIG", managed_config(&self.home)?);
        }
        cmd.env("DOCKER_HOST", format!("unix://{}", self.endpoint.display()))
            .env("COMPOSE_ANSI", "never")
            .env("BUILDKIT_PROGRESS", "plain")
            .current_dir(&self.project)
            .args(args);
        execute(cmd, self.cancel, seconds, combined)
    }
    fn run(&self, args: &[String]) -> Reply<String> {
        if args.first().is_some_and(|s| s == "buildx") && executable("docker-buildx").is_some() {
            return self.invoke("docker-buildx", &args[1..], 1800, true);
        }
        self.invoke("docker", args, 1800, true)
    }
    fn compose(&self, args: &[String]) -> Reply<String> {
        let json = args.iter().any(|s| s == "--format");
        if executable("docker-compose").is_some() {
            self.invoke("docker-compose", args, 1800, !json)
        } else {
            let mut command = vec!["compose".into()];
            command.extend_from_slice(args);
            self.invoke("docker", &command, 1800, !json)
        }
    }
    fn read(&self, args: &[&str]) -> Reply<String> {
        self.invoke(
            "docker",
            &args.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
            20,
            false,
        )
    }
}

fn vm(home: &Path, project: &Path, op: &str, args: &Value, cancel: &AtomicBool) -> Reply<Value> {
    if args["confirmed"] != true {
        return Err("confirmation_required".into());
    }
    let mut cmd = command("colima", home)?;
    match op {
        "vm_start" => {
            cmd.args([
                "start",
                PROFILE,
                "--activate=false",
                "--ssh-config=false",
                "--runtime=docker",
                "--vm-type=vz",
            ]);
            for (field, flag, min, max) in [
                ("cpu", "--cpus", 1, 16),
                ("memory", "--memory", 1, 64),
                ("disk", "--disk", 8, 512),
            ] {
                if let Some(v) = args.get(field) {
                    let n = v
                        .as_u64()
                        .filter(|n| (min..=max).contains(n))
                        .ok_or(INVALID)?;
                    cmd.arg(format!("{flag}={n}"));
                }
            }
            let mount = if args["share"] == true {
                let p = project
                    .to_str()
                    .filter(|v| *v != "/" && !v.contains([':', ',', '\n', '\r']))
                    .ok_or(INVALID)?;
                format!("{p}:w")
            } else {
                "none".into()
            };
            cmd.arg("--mount").arg(mount);
        }
        "vm_stop" => {
            cmd.args(["stop", PROFILE]);
        }
        _ => return Err(INVALID.into()),
    }
    let out = execute(cmd, cancel, 1200, true)?;
    if op == "vm_start" {
        managed_config(home)?;
    }
    Ok(
        json!({"output":out.chars().rev().take(4096).collect::<Vec<_>>().into_iter().rev().collect::<String>()}),
    )
}

#[cfg(target_os = "macos")]
pub(crate) fn shell(sessions: &mut Terminals, op: &str, args: Value) -> Reply<Value> {
    let endpoint = socket(&home()?, args["engine"].as_str().ok_or(INVALID)?)?;
    sessions.handle(&endpoint, op, &args)
}

pub(super) fn handle(
    project: &Path,
    op: &str,
    mut args: Value,
    cancel: &AtomicBool,
) -> Reply<Value> {
    let home = home()?;
    let project = project
        .canonicalize()
        .ok()
        .filter(|p| p.is_dir())
        .ok_or("invalid_path")?;
    if op == "engines" {
        return Ok(json!({
            "engines":ENGINES.iter().map(|(id,path)|json!({"id":id,"available":home.join(path).exists()})).collect::<Vec<_>>(),
            "docker":executable("docker").is_some(),"colima":executable("colima").is_some(),
            "compose":executable("docker-compose").is_some(),"buildx":executable("docker-buildx").is_some(),
            "files":inventory::compose_files(&project)?,
            "project":project.file_name().and_then(|s|s.to_str())
        }));
    }
    let selected = args
        .as_object_mut()
        .and_then(|a| a.remove("engine"))
        .ok_or(INVALID)?;
    let name = selected.as_str().ok_or(INVALID)?;
    let endpoint = socket(&home, name)?;
    if op.starts_with("vm_") {
        if name != PROFILE {
            return Err("unknown_engine".into());
        }
        return vm(&home, &project, op, &args, cancel);
    }
    let engine = Engine {
        home,
        project,
        endpoint,
        managed: name == PROFILE,
        cancel,
    };
    let result = match op {
        "open_port" | "snapshot" | "stats" | "logs" | "inspect" | "events" | "builds"
        | "system" | "processes" | "changes" | "history" | "build_logs" => {
            inventory::read(&engine, op, &args)
        }
        _ => actions::handle(&engine, op, &args),
    }?;
    if serde_json::to_vec(&result).map_err(|_| INVALID)?.len() > 750 * 1024 {
        return Err("limit_exceeded".into());
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn daemon_target_is_explicit_and_config_is_private() {
        let temp = tempfile::tempdir().unwrap();
        for id in [
            "",
            "ssh://a",
            "/var/run/docker.sock",
            "../a",
            "--help",
            "tcp://x",
            "unix:///tmp/path",
        ] {
            assert!(socket(temp.path(), id).is_err());
        }
        let socket = socket(temp.path(), PROFILE).unwrap();
        assert_eq!(socket, temp.path().join(".colima/jde-buran/docker.sock"));
        std::fs::create_dir_all(socket.parent().unwrap()).unwrap();
        let config = managed_config(temp.path()).unwrap().join("config.json");
        assert!(config.is_file());
        std::fs::write(&config, "custom").unwrap();
        managed_config(temp.path()).unwrap();
        assert_eq!(std::fs::read_to_string(config).unwrap(), "custom");
        assert!(!temp.path().join(".docker").exists());
    }
    #[test]
    fn never_manage_another_context_or_start_without_consent() {
        let temp = tempfile::tempdir().unwrap();
        let call =
            |args| handle(temp.path(), "vm_stop", args, &AtomicBool::new(false)).unwrap_err();
        assert_eq!(
            call(json!({"engine":"desktop-linux","confirmed":true})),
            "unknown_engine"
        );
        assert_eq!(call(json!({"engine":"jde-buran"})), "confirmation_required");
        assert_eq!(call(json!({})), INVALID);
    }
}
