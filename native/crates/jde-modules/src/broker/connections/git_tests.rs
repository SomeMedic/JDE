//! Synthetic credentials and local Git fixtures only; no Keychain or network.
use super::*;
use std::os::unix::process::ExitStatusExt;
use std::process::{ExitStatus, Output};

const TOKEN: &str = "synthetic-git-test-token";
const ORIGIN: &str = "https://api.github.com";
const REMOTE: &str = "https://github.com/example/project.git";

fn auth(origin: &str) -> GitAuth {
    GitAuth::new(
        origin,
        Connection {
            origin: https(origin).unwrap().origin().ascii_serialization(),
            token: TOKEN.into(),
        },
    )
    .unwrap()
}

fn success() -> Output {
    Output {
        status: ExitStatus::from_raw(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    }
}

fn checked(dir: &Path, args: &[&str]) -> Output {
    let output = local_git(dir, args, &AtomicBool::new(false)).unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn fixture() -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    checked(
        root.path(),
        &["init", "--initial-branch=main", "--template=/dev/null"],
    );
    std::fs::write(root.path().join("file.txt"), "first\n").unwrap();
    checked(root.path(), &["add", "--", "file.txt"]);
    checked(
        root.path(),
        &[
            "-c",
            "user.name=Synthetic",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgSign=false",
            "commit",
            "-m",
            "Fixture",
        ],
    );
    root
}

fn network(dir: &Path, args: &[&str]) -> Command {
    let mut command = Command::new("/usr/bin/git");
    command
        .current_dir(dir)
        .args([
            "--no-pager",
            "--literal-pathspecs",
            "-c",
            "color.ui=false",
            "-c",
            "core.quotepath=false",
        ])
        .args(args);
    command
}

#[test]
fn github_mapping_and_enterprise_require_exact_canonical_origins_and_ports() {
    let github = auth("https://api.github.com:443");
    assert!(github.remote(REMOTE).is_ok());
    for rejected in [
        "https://github.com:444/x/y",
        "https://github.com.evil.invalid/x/y",
        "https://api.github.com/x/y",
        "http://github.com/x/y",
        "https://user:secret@github.com/x/y",
        "https://github.com/x/y?q=1",
        "https://github.com/x/y#fragment",
    ] {
        assert!(github.remote(rejected).is_err(), "{rejected}");
    }
    assert!(auth("https://api.github.com:444").remote(REMOTE).is_err());
    let enterprise = auth("https://git.example.invalid:8443");
    assert!(
        enterprise
            .remote("https://git.example.invalid:8443/team/repo.git")
            .is_ok()
    );
    assert!(
        enterprise
            .remote("https://git.example.invalid/team/repo.git")
            .is_err()
    );
    assert!(
        enterprise
            .remote("https://other.example.invalid:8443/team/repo.git")
            .is_err()
    );
    assert!(
        GitAuth::new(
            "https://other.example.invalid",
            Connection {
                origin: ORIGIN.into(),
                token: TOKEN.into()
            }
        )
        .is_err()
    );
    assert!(
        GitAuth::new(
            ORIGIN,
            Connection {
                origin: ORIGIN.into(),
                token: String::new()
            }
        )
        .is_err()
    );
}

#[test]
fn raw_and_derived_headers_are_scrubbed_from_both_output_streams() {
    let auth = auth(ORIGIN);
    assert_eq!(encode64(b"f"), "Zg==");
    assert_eq!(encode64(b"fo"), "Zm8=");
    assert_eq!(encode64(b"foo"), "Zm9v");
    let raw = format!(
        "token={TOKEN}; Authorization: Basic {}; token64={}",
        auth.basic(),
        encode64(TOKEN.as_bytes())
    );
    let mut output = success();
    output.stdout = raw.as_bytes().to_vec();
    output.stderr = raw.into_bytes();
    auth.redact(&mut output);
    for bytes in [&output.stdout, &output.stderr] {
        let text = std::str::from_utf8(bytes).unwrap();
        assert!(!text.contains(TOKEN));
        assert!(!text.contains(&auth.basic()));
        assert!(!text.contains(&encode64(TOKEN.as_bytes())));
        assert!(text.contains("[redacted]"));
    }
}

#[test]
fn authenticated_push_uses_a_private_config_snapshot_without_alternates_or_live_overrides() {
    let repo = fixture();
    let auth = auth(ORIGIN);
    checked(repo.path(), &["config", "http.followRedirects", "true"]);
    checked(
        repo.path(),
        &["config", "credential.helper", "!echo should-not-run"],
    );
    checked(
        repo.path(),
        &[
            "config",
            "url.https://elsewhere.invalid/.insteadOf",
            "https://github.com/",
        ],
    );
    let mut visited = None;
    let output = auth
        .run_with(
            network(
                repo.path(),
                &["push", "--", REMOTE, "refs/heads/main:refs/heads/main"],
            ),
            &[],
            REMOTE,
            &AtomicBool::new(false),
            Duration::from_secs(2),
            |command, config, _, _| {
                let dir = command.get_current_dir().unwrap();
                assert_ne!(dir, repo.path());
                visited = Some(dir.to_path_buf());
                let persisted = std::fs::read_to_string(dir.join("config")).unwrap();
                assert!(!persisted.contains("credential"));
                assert!(!persisted.contains("insteadOf"));
                assert!(!persisted.contains("followRedirects"));
                assert!(!persisted.contains(TOKEN));
                assert!(!dir.join("objects/info/alternates").exists());
                assert!(!dir.join("commondir").exists());
                assert!(
                    command
                        .get_args()
                        .all(|arg| !arg.to_string_lossy().contains(TOKEN)
                            && !arg.to_string_lossy().contains(&auth.basic()))
                );
                assert!(
                    config
                        .iter()
                        .any(|(key, value)| key == "http.followRedirects" && value == "false")
                );
                assert!(
                    config
                        .iter()
                        .any(|(key, value)| key == "core.hooksPath" && value == "/dev/null")
                );
                assert!(
                    config
                        .iter()
                        .any(|(key, value)| key == "http.https://github.com/.extraHeader"
                            && value == &format!("Authorization: Basic {}", auth.basic()))
                );
                // Changes to the live repository cannot alter this child's configuration.
                checked(
                    repo.path(),
                    &["config", "http.https://github.com/.followRedirects", "true"],
                );
                assert_eq!(
                    std::fs::read_to_string(dir.join("config")).unwrap(),
                    persisted
                );
                let mut output = success();
                output.stderr = format!("remote echoed {}", auth.basic()).into_bytes();
                Ok(output)
            },
        )
        .unwrap();
    assert!(output.status.success());
    assert!(!String::from_utf8_lossy(&output.stderr).contains(&auth.basic()));
    assert!(
        !visited.unwrap().exists(),
        "transport must be removed after the operation"
    );
}

#[test]
fn isolated_fetch_transfers_refs_and_fetch_head_back_without_credentials() {
    let repo = fixture();
    let head = String::from_utf8(checked(repo.path(), &["rev-parse", "HEAD"]).stdout)
        .unwrap()
        .trim()
        .to_owned();
    let auth = auth(ORIGIN);
    auth.run_with(
        network(
            repo.path(),
            &[
                "fetch",
                "--prune",
                "--",
                REMOTE,
                "+refs/heads/*:refs/remotes/origin/*",
            ],
        ),
        &[],
        REMOTE,
        &AtomicBool::new(false),
        Duration::from_secs(2),
        |command, _, _, _| {
            let transport = command.get_current_dir().unwrap();
            checked(
                transport,
                &["update-ref", "refs/remotes/origin/main", &head],
            );
            checked(
                transport,
                &[
                    "-c",
                    "user.name=Synthetic",
                    "-c",
                    "user.email=test@example.invalid",
                    "-c",
                    "tag.gpgSign=false",
                    "tag",
                    "-a",
                    "network-tag",
                    "-m",
                    "Auto-followed tag",
                    &head,
                ],
            );
            std::fs::write(
                transport.join("FETCH_HEAD"),
                format!("{head}\t\tbranch 'main' of {REMOTE}\n"),
            )
            .unwrap();
            Ok(success())
        },
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(checked(repo.path(), &["rev-parse", "refs/remotes/origin/main"]).stdout)
            .unwrap()
            .trim(),
        head
    );
    assert_eq!(
        String::from_utf8(checked(repo.path(), &["rev-parse", "FETCH_HEAD"]).stdout)
            .unwrap()
            .trim(),
        head
    );
    assert!(
        !std::fs::read_to_string(repo.path().join(".git/config"))
            .unwrap()
            .contains(TOKEN)
    );
    assert_eq!(
        String::from_utf8(checked(repo.path(), &["tag", "--list", "network-tag"]).stdout)
            .unwrap()
            .trim(),
        "network-tag"
    );
}

#[test]
fn isolated_clone_performs_local_copy_after_network_and_preserves_real_remote() {
    let origin = fixture();
    let destination = tempfile::tempdir().unwrap();
    let auth = auth(ORIGIN);
    auth.run_with(
        network(
            destination.path(),
            &["clone", "--no-checkout", "--", REMOTE, "project"],
        ),
        &[],
        REMOTE,
        &AtomicBool::new(false),
        Duration::from_secs(2),
        |command, _, cancel, _| {
            let args: Vec<_> = command.get_args().collect();
            let target = Path::new(args.last().unwrap());
            local_git(
                command.get_current_dir().unwrap(),
                &[
                    "clone",
                    "--bare",
                    "--template=/dev/null",
                    "--",
                    origin.path().to_str().unwrap(),
                    target.to_str().unwrap(),
                ],
                cancel,
            )
        },
    )
    .unwrap();
    let target = destination.path().join("project");
    assert_eq!(
        String::from_utf8(checked(&target, &["remote", "get-url", "origin"]).stdout)
            .unwrap()
            .trim(),
        REMOTE
    );
    assert!(!target.join("file.txt").exists());
    checked(&target, &["checkout", "HEAD"]);
    assert_eq!(
        std::fs::read_to_string(target.join("file.txt")).unwrap(),
        "first\n"
    );
    assert!(
        !std::fs::read_to_string(target.join(".git/config"))
            .unwrap()
            .contains(TOKEN)
    );
}

#[test]
fn isolated_pull_request_fetch_transfers_only_the_pr_ref_before_local_checkout() {
    let repo = fixture();
    let head = String::from_utf8(checked(repo.path(), &["rev-parse", "HEAD"]).stdout)
        .unwrap()
        .trim()
        .to_owned();
    let target = "refs/remotes/origin/pull/42/head";
    let refspec = format!("+refs/pull/42/head:{target}");
    let auth = auth(ORIGIN);
    let mut fetched = None;
    auth.run_with(
        network(repo.path(), &["fetch", "--", REMOTE, &refspec]),
        &[],
        REMOTE,
        &AtomicBool::new(false),
        Duration::from_secs(2),
        |command, _, _, _| {
            let transport = command.get_current_dir().unwrap();
            assert_ne!(transport, repo.path());
            let pr = String::from_utf8(
                checked(
                    transport,
                    &[
                        "-c",
                        "user.name=Synthetic",
                        "-c",
                        "user.email=test@example.invalid",
                        "commit-tree",
                        &format!("{head}^{{tree}}"),
                        "-p",
                        &head,
                        "-m",
                        "Pull request",
                    ],
                )
                .stdout,
            )
            .unwrap()
            .trim()
            .to_owned();
            assert_ne!(pr, head);
            checked(transport, &["update-ref", target, &pr]);
            std::fs::write(
                transport.join("FETCH_HEAD"),
                format!("{pr}\t\t'refs/pull/42/head' of {REMOTE}\n"),
            )
            .unwrap();
            fetched = Some(pr);
            Ok(success())
        },
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(checked(repo.path(), &["rev-parse", target]).stdout)
            .unwrap()
            .trim(),
        fetched.unwrap()
    );
    assert_eq!(
        String::from_utf8(checked(repo.path(), &["rev-parse", "HEAD"]).stdout)
            .unwrap()
            .trim(),
        head
    );
    assert_eq!(
        String::from_utf8(checked(repo.path(), &["symbolic-ref", "--short", "HEAD"]).stdout)
            .unwrap()
            .trim(),
        "main"
    );
    assert_eq!(
        std::fs::read_to_string(repo.path().join("file.txt")).unwrap(),
        "first\n"
    );
    assert!(
        !std::fs::read_to_string(repo.path().join(".git/config"))
            .unwrap()
            .contains(TOKEN)
    );
}

#[test]
fn invalid_scope_or_command_never_reaches_a_network_worker() {
    let auth = auth(ORIGIN);
    let temp = tempfile::tempdir().unwrap();
    for (command, remote) in [
        (
            network(
                temp.path(),
                &["push", "--", "https://evil.invalid/x/y", "HEAD"],
            ),
            "https://evil.invalid/x/y",
        ),
        (
            network(
                temp.path(),
                &["fetch", "--recurse-submodules", "--", REMOTE],
            ),
            REMOTE,
        ),
        (network(temp.path(), &["pull", "--", REMOTE]), REMOTE),
        (
            network(temp.path(), &["push", "--", "origin", "HEAD"]),
            REMOTE,
        ),
    ] {
        assert!(
            auth.run_with(
                command,
                &[],
                remote,
                &AtomicBool::new(false),
                Duration::from_secs(1),
                |_, _, _, _| panic!("invalid command reached transport")
            )
            .is_err()
        );
    }
}
