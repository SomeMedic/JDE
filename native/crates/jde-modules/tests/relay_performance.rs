//! Opt-in production-broker measurements against a disposable, genuinely dirty tree.
//! Run separately from GUI timings; these are Git worker latencies, not display FPS.
use jde_module_sdk::Request;
use jde_modules::{Permission, broker};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command, sync::atomic::AtomicBool, time::Instant};

fn git(repo: &Path, args: &[&str]) {
    let result = Command::new("git")
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args)
        .current_dir(repo)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

fn percentile(values: &mut [f64], percentile: f64) -> f64 {
    values.sort_by(f64::total_cmp);
    values[((values.len() - 1) as f64 * percentile).ceil() as usize]
}

#[test]
#[ignore = "Creates 10,000 files and measures the real broker; run on an idle machine"]
fn relay_large_repository_worker_measurements() {
    let temporary = tempfile::tempdir().unwrap();
    let project = temporary.path().join("project");
    let profile = temporary.path().join("profile");
    fs::create_dir(&project).unwrap();
    git(&project, &["init", "-q", "-b", "main"]);
    git(&project, &["config", "user.name", "Apollo Fixture"]);
    git(&project, &["config", "user.email", "relay@example.invalid"]);
    for group in 0..100 {
        let directory = project.join(format!("group-{group:03}"));
        fs::create_dir(&directory).unwrap();
        for file in 0..100 {
            fs::write(
                directory.join(format!("file-{file:03}.txt")),
                "first\nsecond\n",
            )
            .unwrap();
        }
    }
    git(&project, &["add", "."]);
    git(&project, &["commit", "-qm", "Initial fixture"]);
    for group in 0..100 {
        for file in 0..100 {
            fs::write(
                project.join(format!("group-{group:03}/file-{file:03}.txt")),
                "FIRST\nsecond\n",
            )
            .unwrap();
        }
    }
    let stop = AtomicBool::new(false);
    let call = |operation: &str, args: Value| {
        let start = Instant::now();
        let result = broker::handle(
            &profile,
            "jde.relay",
            &[Permission::Git],
            Some(&project),
            true,
            Request::Git {
                operation: operation.into(),
                args,
            },
            &stop,
        )
        .unwrap();
        (result, start.elapsed().as_secs_f64() * 1000.)
    };
    let (cold, cold_ms) = call("status", json!({"limit":500}));
    assert_eq!(cold["total"], 10_000);
    assert_eq!(cold["files"].as_array().unwrap().len(), 500);
    assert_eq!(cold["hasMore"], true);
    let page_bytes = serde_json::to_vec(&cold).unwrap().len();
    assert!(
        page_bytes < 128 * 1024,
        "production response exceeded transport budget"
    );
    let mut status = Vec::new();
    let mut diff = Vec::new();
    for _ in 0..15 {
        let (page, ms) = call("status", json!({"offset":9500,"limit":500}));
        assert_eq!(page["files"].as_array().unwrap().len(), 500);
        assert_eq!(page["hasMore"], false);
        status.push(ms);
        let (patch, ms) = call("diff", json!({"path":"group-000/file-000.txt"}));
        assert!(patch["patch"].as_str().unwrap().contains("+FIRST"));
        diff.push(ms);
    }
    let report = json!({
        "workload":{"trackedFiles":10000,"changedFiles":10000,"pageSize":500,"samples":15},
        "coldStatusMs":cold_ms,"responseBytes":page_bytes,
        "warmStatusMs":{"median":percentile(&mut status,0.5),"p95":percentile(&mut status,0.95)},
        "selectedDiffMs":{"median":percentile(&mut diff,0.5),"p95":percentile(&mut diff,0.95)},
        "scope":"Host Git worker only; not native rendering or display FPS"
    });
    if let Some(path) = std::env::var_os("JDE_RELAY_PERFORMANCE_REPORT") {
        fs::write(path, serde_json::to_vec_pretty(&report).unwrap()).unwrap();
    }
    println!("{report}");
}
