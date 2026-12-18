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

fn drain(stream: &mut impl Read, dest: &mut Vec<u8>) -> Reply<bool> {
    let mut buffer = [0; 8192];
    loop {
        match stream.read(&mut buffer) {
            Ok(0) => return Ok(true),
            Ok(n) if dest.len() + n <= TEXT_LIMIT => dest.extend_from_slice(&buffer[..n]),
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
        let out_done = drain(&mut output, &mut stdout)?;
        let err_done = drain(&mut errors, &mut stderr)?;
        if stdout.len() + stderr.len() > TEXT_LIMIT {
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
    check_cancel(cancel)?;
    let mut child = cmd
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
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
    let result = communicate(&mut child, input, cancel, timeout);
    if result.is_err() {
        let _ = kill_process_group(Pid::from_child(&child), Signal::KILL);
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}
