//! Opt in with JDE_BURAN_LIVE=1 and a disposable, running jde-buran Colima profile.
//! All broker operations target that engine. Redis probes pin its exact Unix socket.
#![cfg(target_os = "macos")]

use jde_module_sdk::{Permission, Request};
use jde_modules::broker;
use serde_json::{Value, json};
use std::{
    env, fs,
    os::unix::fs::FileTypeExt,
    path::PathBuf,
    process::Command,
    sync::atomic::AtomicBool,
    thread,
    time::{Duration, Instant},
};

const COMPOSE: &str = r#"services:
  web:
    image: nginx:alpine
  db:
    image: redis:alpine
    command: ["redis-server", "--dir", "/data"]
    volumes:
      - data:/data
volumes:
  data: {}
"#;

struct Fixture {
    root: tempfile::TempDir,
    name: String,
    socket: PathBuf,
    armed: bool,
}

impl Fixture {
    fn new() -> Self {
        assert_eq!(
            env::var("JDE_BURAN_LIVE").as_deref(),
            Ok("1"),
            "Set JDE_BURAN_LIVE=1 only for the disposable jde-buran profile"
        );
        let socket =
            PathBuf::from(env::var_os("HOME").unwrap()).join(".colima/jde-buran/docker.sock");
        assert!(
            socket.metadata().is_ok_and(|m| m.file_type().is_socket()),
            "Start the isolated jde-buran engine first"
        );

        let root = tempfile::tempdir().unwrap();
        let mut nonce = [0u8; 12];
        getrandom::fill(&mut nonce).unwrap();
        let name = format!(
            "buranlive{}",
            nonce.map(|byte| format!("{byte:02x}")).concat()
        );
        let project = root.path().join(&name);
        fs::create_dir(root.path().join("profile")).unwrap();
        fs::create_dir(&project).unwrap();
        fs::write(project.join("compose.yaml"), COMPOSE).unwrap();
        Self {
            root,
            name,
            socket,
            armed: false,
        }
    }

    fn volume(&self) -> String {
        format!("{}_data", self.name)
    }

    fn request(
        &self,
        op: &str,
        mut args: Value,
        trusted: bool,
        grants: &[Permission],
    ) -> Result<Value, String> {
        args["engine"] = json!("jde-buran");
        if op.starts_with("compose_") {
            args["file"] = json!("compose.yaml");
            args["projectName"] = json!(self.name);
        }
        broker::handle(
            &self.root.path().join("profile"),
            "jde.buran",
            grants,
            Some(&self.root.path().join(&self.name)),
            trusted,
            Request::Containers {
                operation: op.to_owned(),
                args,
            },
            &AtomicBool::new(false),
        )
    }

    fn call(&self, op: &str, args: Value) -> Result<Value, String> {
        self.request(op, args, true, &[Permission::Containers])
    }

    fn success(&self, op: &str, args: Value) -> Value {
        self.call(op, args)
            .unwrap_or_else(|error| panic!("Buran {op} failed: {error}"))
    }

    fn assert_resources(&self, running: bool, persisted: bool) -> Value {
        let state = self.success("snapshot", json!({}));
        let resources = |field: &str, name: &str| {
            state[field]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["Name"] == name)
        };
        let containers = state["containers"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c["project"] == self.name)
            .collect::<Vec<_>>();
        assert_eq!(containers.len(), if running { 2 } else { 0 });
        assert_eq!(
            resources("networks", &format!("{}_default", self.name)),
            running
        );
        assert_eq!(resources("volumes", &self.volume()), persisted);
        if running {
            for service in ["web", "db"] {
                assert!(
                    containers
                        .iter()
                        .any(|c| c["service"] == service && c["state"] == "running")
                );
            }
        }
        state
    }

    fn redis(&self, id: &str, command: &[&str]) -> Option<String> {
        assert!(id.len() >= 12 && id.bytes().all(|b| b.is_ascii_hexdigit()));
        let output = Command::new("/opt/homebrew/bin/docker")
            .env_clear()
            .env("HOME", self.root.path())
            .args(["--host", &format!("unix://{}", self.socket.display())])
            .args(["exec", id, "redis-cli", "--raw"])
            .args(command)
            .output()
            .expect("run Docker on the isolated socket");
        output
            .status
            .success()
            .then(|| String::from_utf8(output.stdout).unwrap().trim().to_owned())
    }

    fn wait_for_db(&self, id: &str) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while self.redis(id, &["PING"]).as_deref() != Some("PONG") {
            assert!(Instant::now() < deadline, "Redis did not become ready");
            thread::sleep(Duration::from_millis(250));
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // A partially successful up can leave resources even before we know their IDs.
        // Always use the random project and its exact volume. Never prune or remove images.
        if self.armed {
            if let Err(err) = self.call("compose_down", json!({"confirmed":true})) {
                eprintln!("Cleanup failed for {}: {err}", self.name);
            }
            if let Err(err) = self.call(
                "volume_remove",
                json!({"name":self.volume(),"confirmed":true}),
            ) {
                eprintln!("Could not release {}: {err}", self.volume());
            }
        }
    }
}

fn service<'a>(snapshot: &'a Value, project: &str, service: &str) -> &'a Value {
    snapshot["containers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["project"] == project && c["service"] == service)
        .expect("service missing from the Buran snapshot")
}

#[test]
#[ignore = "requires JDE_BURAN_LIVE=1 and the isolated jde-buran Colima profile"]
fn buran_live_compose_persists_named_volume() {
    let mut f = Fixture::new();
    assert_eq!(
        f.request("snapshot", json!({}), false, &[Permission::Containers])
            .unwrap_err(),
        "untrusted_project"
    );
    assert_eq!(
        f.request("snapshot", json!({}), true, &[]).unwrap_err(),
        "permission_denied"
    );
    f.assert_resources(false, false);
    f.armed = true;
    f.success("compose_up", json!({}));
    let running = f.assert_resources(true, true);
    let db = service(&running, &f.name, "db");
    let id = db["id"].as_str().unwrap();
    f.wait_for_db(id);
    let inspect = f.success("inspect", json!({"kind":"container","id":id}));
    let inspect = inspect.get(0).unwrap_or(&inspect);
    assert_eq!(
        inspect["Config"]["Labels"]["com.docker.compose.project"],
        f.name
    );
    assert!(
        inspect["Mounts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|mnt| mnt["Type"] == "volume"
                && mnt["Name"] == f.volume()
                && mnt["Destination"] == "/data")
    );
    let network = format!("{}_default", f.name);
    assert!(
        inspect["NetworkSettings"]["Networks"]
            .get(&network)
            .is_some()
    );
    let logs = f.success("logs", json!({"id":id}));
    assert!(
        logs["output"]
            .as_str()
            .is_some_and(|text| !text.trim().is_empty())
    );
    let stats = f.success("stats", json!({}));
    assert!(stats.as_array().unwrap().iter().any(|sample| {
        sample["Name"] == db["name"]
            || sample["ID"]
                .as_str()
                .is_some_and(|s| s.len() >= 12 && id.starts_with(s))
    }));
    assert_eq!(
        f.redis(id, &["SET", "fixture", &f.name]).as_deref(),
        Some("OK")
    );
    assert_eq!(f.redis(id, &["SAVE"]).as_deref(), Some("OK"));
    f.success("container_restart", json!({"id":id}));
    f.wait_for_db(id);
    assert_eq!(
        f.redis(id, &["GET", "fixture"]).as_deref(),
        Some(f.name.as_str())
    );

    assert_eq!(
        f.call("compose_down", json!({})).unwrap_err(),
        "confirmation_required"
    );
    f.assert_resources(true, true);
    f.success("compose_down", json!({"confirmed":true}));
    f.assert_resources(false, true);
    assert_eq!(
        f.call("volume_remove", json!({"name":f.volume()}))
            .unwrap_err(),
        "confirmation_required"
    );

    // Recreate the containers to distinguish persistence from a warm in-memory restart.
    f.success("compose_up", json!({}));
    let recreated = f.assert_resources(true, true);
    let next = service(&recreated, &f.name, "db")["id"].as_str().unwrap();
    assert_ne!(next, id);
    f.wait_for_db(next);
    assert_eq!(
        f.redis(next, &["GET", "fixture"]).as_deref(),
        Some(f.name.as_str())
    );
    f.success("compose_down", json!({"confirmed":true}));
    f.success("volume_remove", json!({"name":f.volume(),"confirmed":true}));
    f.assert_resources(false, false);
    f.armed = false;
}

// Keep IDs from successful creations only. Even a failed assertion must never
// prune this engine or remove an image the developer had before the test.
struct Resources<'a> {
    fixture: &'a Fixture,
    id: Option<String>,
    network: Option<String>,
    volume: Option<String>,
    image: Option<String>,
}

impl Drop for Resources<'_> {
    fn drop(&mut self) {
        let f = self.fixture;
        if let Some(id) = self.id.take() {
            let _ = f.call("container_unpause", json!({"id":id}));
            let _ = f.call("container_stop", json!({"id":id}));
            let _ = f.call("container_remove", json!({"id":id,"confirmed":true}));
        }
        if let Some(name) = self.network.take() {
            let _ = f.call("network_remove", json!({"name":name,"confirmed":true}));
        }
        if let Some(name) = self.volume.take() {
            let _ = f.call("volume_remove", json!({"name":name,"confirmed":true}));
        }
        if let Some(image) = self.image.take() {
            let _ = f.call("image_remove", json!({"image":image,"confirmed":true}));
        }
    }
}

#[test]
#[ignore = "requires JDE_BURAN_LIVE=1 and a running jde-buran profile with nginx:alpine"]
fn buran_live_resource_lifecycle() {
    let f = &Fixture::new();
    let mut created = Resources {
        fixture: f,
        id: None,
        network: None,
        volume: None,
        image: None,
    };
    let network = format!("{}-bridge", f.name);
    let volume = f.volume();
    let image = format!("{}:test", f.name);
    f.success("image_tag", json!({"image":"nginx:alpine","tag":image}));
    created.image = Some(image.clone());
    assert!(
        !f.success("history", json!({"id":image}))
            .as_array()
            .unwrap()
            .is_empty()
    );
    f.success("network_create", json!({"name":network}));
    created.network = Some(network.clone());
    f.success("volume_create", json!({"name":volume}));
    created.volume = Some(volume.clone());
    let result=f.success("container_run",json!({"image":image,"name":f.name,"volumes":[format!("{volume}:/data")],"env":["BURAN_FIXTURE=local"],"restart":"no"}));
    let id = result["output"].as_str().unwrap().lines().next().unwrap();
    created.id = Some(id.to_owned());
    assert_eq!(id.len(), 64);
    let inspect = || f.success("inspect", json!({"kind":"container","id":id}));
    assert_eq!(inspect()["State"]["Status"], "running");
    assert!(
        f.success("processes", json!({"id":id}))["output"]
            .as_str()
            .unwrap()
            .contains("nginx")
    );
    assert!(f.success("changes", json!({"id":id}))["output"].is_string());
    f.success("network_connect", json!({"name":network,"id":id}));
    assert!(
        inspect()["NetworkSettings"]["Networks"]
            .get(&network)
            .is_some()
    );
    f.success("network_disconnect", json!({"name":network,"id":id}));
    assert!(
        inspect()["NetworkSettings"]["Networks"]
            .get(&network)
            .is_none()
    );
    f.success("container_pause", json!({"id":id}));
    assert_eq!(inspect()["State"]["Status"], "paused");
    f.success("container_unpause", json!({"id":id}));
    let renamed = format!("{}-renamed", f.name);
    f.success("container_rename", json!({"id":id,"name":renamed}));
    assert_eq!(inspect()["Name"], format!("/{renamed}"));
    for (operation, status) in [
        ("container_stop", "exited"),
        ("container_start", "running"),
        ("container_stop", "exited"),
    ] {
        f.success(operation, json!({"id":id}));
        assert_eq!(inspect()["State"]["Status"], status);
    }
    assert_eq!(
        f.call("container_remove", json!({"id":id})).unwrap_err(),
        "confirmation_required"
    );
    f.success("container_remove", json!({"id":id,"confirmed":true}));
    created.id = None;
    f.success("volume_remove", json!({"name":volume,"confirmed":true}));
    created.volume = None;
    f.success("network_remove", json!({"name":network,"confirmed":true}));
    created.network = None;
    f.success("image_remove", json!({"image":image,"confirmed":true}));
    created.image = None;
}

#[test]
#[ignore = "requires a disposable jde-buran VM with Compose and no shared test folder"]
fn buran_live_compose_preflights_public_ports_and_guest_mounts() {
    let f = Fixture::new();
    let path = f.root.path().join(&f.name).join("compose.yaml");
    // No service exists. Even if preflight regresses, start cannot create a port or mount.
    fs::write(
        &path,
        "services:\n  web:\n    image: nginx:alpine\n    ports: [\"8132:80\"]\n",
    )
    .unwrap();
    assert_eq!(
        f.call("compose_start", json!({})).unwrap_err(),
        "compose_external_ports"
    );
    fs::write(
        &path,
        "services:\n  web:\n    image: nginx:alpine\n    volumes: [\"./:/data:ro\"]\n",
    )
    .unwrap();
    assert_eq!(
        f.call("compose_start", json!({})).unwrap_err(),
        "project_not_shared"
    );
}

#[test]
#[ignore = "requires JDE_BURAN_LIVE=1, Buildx and registry:2 in the disposable VM"]
fn buran_live_build_push_and_pull_on_loopback() {
    let f = &Fixture::new();
    let mut resources = Resources {
        fixture: f,
        id: None,
        network: None,
        volume: None,
        image: None,
    };
    // The fixture gets a random loopback port and Docker removes its anonymous
    // storage on stop. Never use an ambient registry, credential or context.
    let registry = Command::new("/opt/homebrew/bin/docker")
        .env_clear()
        .env("HOME", f.root.path())
        .args(["--host", &format!("unix://{}", f.socket.display())])
        .args([
            "run",
            "--pull=never",
            "--rm",
            "--detach",
            "--publish",
            "127.0.0.1::5000",
            "registry:2",
        ])
        .output()
        .unwrap();
    assert!(
        registry.status.success(),
        "Load registry:2 into the test VM first"
    );
    let id = String::from_utf8(registry.stdout)
        .unwrap()
        .trim()
        .to_owned();
    resources.id = Some(id.clone());
    let server = f.success("inspect", json!({"kind":"container","id":id}));
    let binding = &server["NetworkSettings"]["Ports"]["5000/tcp"][0];
    assert_eq!(binding["HostIp"], "127.0.0.1");
    let port = binding["HostPort"]
        .as_str()
        .unwrap()
        .parse::<u16>()
        .unwrap();
    let image = format!("127.0.0.1:{port}/{}:test", f.name);
    let project = f.root.path().join(&f.name);
    fs::write(
        project.join("Dockerfile"),
        "FROM scratch\nCOPY sample /sample\n",
    )
    .unwrap();
    fs::write(project.join("sample"), &f.name).unwrap();
    f.success("image_build", json!({"image":image}));
    resources.image = Some(image.clone());
    let inspect = || f.success("inspect", json!({"kind":"image","id":image}));
    let built = inspect();
    assert!(built["Id"].as_str().unwrap().starts_with("sha256:"));
    assert_eq!(
        f.call("image_push", json!({"image":image})).unwrap_err(),
        "confirmation_required"
    );
    f.success("image_push", json!({"image":image,"confirmed":true}));
    f.success("image_remove", json!({"image":image,"confirmed":true}));
    assert!(
        f.call("inspect", json!({"kind":"image","id":image}))
            .is_err()
    );
    f.success("image_pull", json!({"image":image}));
    assert_eq!(inspect()["Id"], built["Id"]);
}
