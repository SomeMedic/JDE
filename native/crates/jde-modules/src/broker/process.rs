//! Bounded, cancellable subprocess I/O shared by the trusted tool and HTTPS adapters.

use super::{AtomicBool, Command, Duration, FAILED, LIMIT, Read, Reply, TEXT_LIMIT, check_cancel};
use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
use rustix::process::{Pid, Signal, kill_process_group};
use std::io::{ErrorKind, Write};
use std::os::{fd::AsFd, unix::process::CommandExt};
use std::process::{Child, Output, Stdio};
use std::time::Instant;

pub(super) fn nonblocking(fd: impl AsFd) -> Reply<()> {
    let flags = fcntl_getfl(&fd).map_err(|_| FAILED)?;
    fcntl_setfl(fd, flags | OFlags::NONBLOCK).map_err(|_| FAILED.into())
}

fn drain(stream: &mut impl Read, dest: &mut Vec<u8>, limit: usize) -> Reply<bool> {
    let mut buffer = [0; 8192];
    loop {
        match stream.read(&mut buffer) {
            Ok(0) => return Ok(true),
            Ok(n) if dest.len() + n <= limit => dest.extend_from_slice(&buffer[..n]),
            Ok(_) => return Err(LIMIT.into()),
            Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(false),
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return Err(FAILED.into()),
        }
    }
}

fn communicate(
    child: &mut Child,
    mut input: &[u8],
    cancel: &AtomicBool,
    timeout: Duration,
    limit: usize,
) -> Reply<Output> {
    let deadline = Instant::now() + timeout;
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let mut output = child.stdout.take().ok_or(FAILED)?;
    let mut errors = child.stderr.take().ok_or(FAILED)?;
    nonblocking(&output)?;
    nonblocking(&errors)?;
    if let Some(stdin) = &child.stdin {
        nonblocking(stdin)?;
    }
    loop {
        check_cancel(cancel)?;
        if Instant::now() >= deadline {
            return Err("timeout".into());
        }
        if let Some(stdin) = &mut child.stdin {
            match stdin.write(input) {
                Ok(0) => return Err(FAILED.into()),
                Ok(n) => input = &input[n..],
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
                Err(_) => return Err(FAILED.into()),
            }
            if input.is_empty() {
                child.stdin.take();
            }
        }
        let out_done = drain(&mut output, &mut stdout, limit)?;
        let err_done = drain(&mut errors, &mut stderr, limit)?;
        if stdout.len() + stderr.len() > limit {
            return Err(LIMIT.into());
        }
        if out_done
            && err_done
            && let Some(status) = child.try_wait().map_err(|_| FAILED)?
        {
            return Ok(Output {
                status,
                stdout,
                stderr,
            });
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub(super) fn run(
    mut cmd: Command,
    input: &[u8],
    cancel: &AtomicBool,
    timeout: Duration,
) -> Reply<Output> {
    cmd.env_clear().env("PATH", "/usr/bin:/bin");
    run_prepared(cmd, input, cancel, timeout, TEXT_LIMIT, false)
}

/// Git uses the host's normal identity, credentials and configured hooks. Only
/// host-selected environment entries survive; module input never sets an env var.
pub(super) fn run_git(
    cmd: Command,
    input: &[u8],
    cancel: &AtomicBool,
    timeout: Duration,
) -> Reply<Output> {
    run_git_bounded(cmd, input, cancel, timeout, 2 * 1024 * 1024)
}

/// Raster review reads one bounded blob on a background worker; the broker sends
/// only small chunks to the module, so binary bytes never bypass frame limits.
pub(super) fn run_git_blob(
    cmd: Command,
    input: &[u8],
    cancel: &AtomicBool,
    timeout: Duration,
) -> Reply<Output> {
    run_git_bounded(cmd, input, cancel, timeout, 8 * 1024 * 1024 + 4096)
}

/// A named HTTPS connection is restricted to a host-owned bare transport repo.
/// Configuration is host-selected, per process, and never written to disk or
/// placed in command arguments. No ambient Git, proxy, trace or credential env
/// survives. Callers must not use this for commands against a live worktree.
pub(super) fn run_git_connected(
    cmd: Command,
    config: &[(String, String)],
    input: &[u8],
    cancel: &AtomicBool,
    timeout: Duration,
) -> Reply<Output> {
    run_prepared(
        connected_command(cmd, config),
        input,
        cancel,
        timeout,
        2 * 1024 * 1024,
        true,
    )
}

fn connected_command(mut cmd: Command, config: &[(String, String)]) -> Command {
    cmd.env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", "/var/empty")
        .env("XDG_CONFIG_HOME", "/var/empty")
        .env("CURL_HOME", "/var/empty")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "/usr/bin/false")
        .env("SSH_ASKPASS", "/usr/bin/false")
        .env("GIT_ALLOW_PROTOCOL", "https")
        .env("GIT_EDITOR", "true")
        .env("GIT_SEQUENCE_EDITOR", "true")
        .env("LC_ALL", "en_US.UTF-8")
        .env("GIT_CONFIG_COUNT", config.len().to_string());
    for (index, (key, value)) in config.iter().enumerate() {
        cmd.env(format!("GIT_CONFIG_KEY_{index}"), key)
            .env(format!("GIT_CONFIG_VALUE_{index}"), value);
    }
    cmd
}

fn run_git_bounded(
    mut cmd: Command,
    input: &[u8],
    cancel: &AtomicBool,
    timeout: Duration,
    limit: usize,
) -> Reply<Output> {
    cmd.env_clear()
        .env("PATH", "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_EDITOR", "true")
        .env("GIT_SEQUENCE_EDITOR", "true")
        .env("GIT_ALLOW_PROTOCOL", "https:ssh:file")
        .env("LC_ALL", "en_US.UTF-8");
    for name in ["HOME", "SSH_AUTH_SOCK", "TMPDIR"] {
        if let Some(value) = std::env::var_os(name) {
            cmd.env(name, value);
        }
    }
    run_prepared(cmd, input, cancel, timeout, limit, true)
}

pub(super) fn run_prepared(
    mut cmd: Command,
    input: &[u8],
    cancel: &AtomicBool,
    timeout: Duration,
    limit: usize,
    graceful: bool,
) -> Reply<Output> {
    check_cancel(cancel)?;
    let mut child = cmd
        .process_group(0)
        .stdin(if input.is_empty() {
            Stdio::null()
        } else {
            Stdio::piped()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| FAILED)?;
    let result = communicate(&mut child, input, cancel, timeout, limit);
    if result.is_err() {
        if graceful {
            // Let Git's signal handlers remove their own locks. Never unlink a
            // repository lock from the broker: it may belong to another process.
            let _ = kill_process_group(Pid::from_child(&child), Signal::TERM);
            // Do not reap the leader before the final group kill: descendants
            // may ignore TERM, and retaining the leader also prevents PID reuse.
            std::thread::sleep(Duration::from_millis(250));
        }
        let _ = kill_process_group(Pid::from_child(&child), Signal::KILL);
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connected_git_environment_is_private_and_never_uses_arguments_for_secrets() {
        let mut cmd = Command::new("/usr/bin/git");
        cmd.arg("fetch")
            .env("GIT_TRACE", "1")
            .env("HTTPS_PROXY", "ambient")
            .env("GIT_CONFIG_PARAMETERS", "caller-injection");
        let cmd = connected_command(
            cmd,
            &[(
                "http.https://github.com/.extraHeader".into(),
                "Authorization: Basic synthetic-only".into(),
            )],
        );
        let env: std::collections::BTreeMap<_, _> = cmd
            .get_envs()
            .map(|(key, value)| {
                (
                    key.to_string_lossy().into_owned(),
                    value.map(|value| value.to_string_lossy().into_owned()),
                )
            })
            .collect();
        for absent in [
            "GIT_TRACE",
            "HTTPS_PROXY",
            "GIT_CONFIG_PARAMETERS",
            "SSH_AUTH_SOCK",
        ] {
            assert!(!env.contains_key(absent));
        }
        assert_eq!(env["GIT_CONFIG_GLOBAL"].as_deref(), Some("/dev/null"));
        assert_eq!(env["GIT_ALLOW_PROTOCOL"].as_deref(), Some("https"));
        assert_eq!(env["GIT_CONFIG_COUNT"].as_deref(), Some("1"));
        assert_eq!(
            env["GIT_CONFIG_VALUE_0"].as_deref(),
            Some("Authorization: Basic synthetic-only")
        );
        assert!(
            cmd.get_args()
                .all(|arg| !arg.to_string_lossy().contains("synthetic-only"))
        );
    }

    #[test]
    fn cancellation_kills_term_ignoring_descendants_after_the_leader_exits() {
        use std::sync::atomic::Ordering;
        let temp = tempfile::tempdir().unwrap();
        let record = temp.path().join("child.pid");
        let cancel = AtomicBool::new(false);
        let mut command = Command::new("/bin/sh");
        command.arg("-c").arg("trap 'exit 0' TERM; /bin/sh -c 'trap \"\" TERM; echo $$ > \"$1\"; while :; do /bin/sleep 1; done' sh \"$1\" & wait").arg("synthetic").arg(&record);
        let result = std::thread::scope(|scope| {
            let worker = scope.spawn(|| run_git(command, &[], &cancel, Duration::from_secs(5)));
            let deadline = Instant::now() + Duration::from_secs(2);
            while !record.exists() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
            cancel.store(true, Ordering::Release);
            worker.join().unwrap()
        });
        assert_eq!(result.unwrap_err(), "cancelled");
        let pid = std::fs::read_to_string(record).unwrap().trim().to_owned();
        let alive = || {
            let output = Command::new("/bin/ps")
                .args(["-p", &pid, "-o", "stat="])
                .stderr(Stdio::null())
                .output()
                .unwrap();
            let state = String::from_utf8_lossy(&output.stdout);
            // Some test-container PID 1 implementations delay orphan reaping;
            // a zombie has exited and holds no live process resources.
            output.status.success() && !state.trim().is_empty() && !state.trim().starts_with('Z')
        };
        let deadline = Instant::now() + Duration::from_secs(2);
        while alive() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        let survived = alive();
        if survived {
            let _ = Command::new("/bin/kill").args(["-KILL", &pid]).status();
        }
        assert!(!survived, "cancelled descendant survived its process group");
    }
}
