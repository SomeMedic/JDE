//! One sandboxed process per command. The UI never waits for a pipe or performs broker work.
use super::{Event, Manager, Result};
use serde_json::Value;
use std::path::Path;
use std::sync::atomic::AtomicBool;

pub(super) struct Session<'a> {
    manager: &'a Manager,
    project: Option<&'a Path>,
    trusted: bool,
    ru: bool,
    events: &'a mut dyn FnMut(Event),
    stack: Vec<String>,
    remaining: usize,
    prompts: usize,
}

impl<'a> Session<'a> {
    pub(super) fn new(
        manager: &'a Manager,
        project: Option<&'a Path>,
        trusted: bool,
        ru: bool,
        events: &'a mut dyn FnMut(Event),
    ) -> Self {
        Self {
            manager,
            project,
            trusted,
            ru,
            events,
            stack: Vec::new(),
            remaining: 512,
            prompts: 8,
        }
    }

    pub(super) fn run(
        &mut self,
        id: &str,
        command: &str,
        args: Value,
        cancel: &AtomicBool,
    ) -> Result<Value> {
        #[cfg(target_os = "macos")]
        {
            self.dispatch(id, command, args, cancel, None)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (
                self.manager,
                self.project,
                self.trusted,
                self.ru,
                &self.events,
                &self.stack,
                self.remaining,
                self.prompts,
                id,
                command,
                args,
                cancel,
            );
            Err("sandbox_unavailable".into())
        }
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use crate::{Manifest, Permission, broker};
    use jde_module_sdk::{HostFrame, ModuleFrame, PROTOCOL, Request, read_frame, write_frame};
    use std::io::{BufRead, BufReader};
    use std::process::{Child, Command, Stdio};
    use std::sync::atomic::Ordering;
    use std::sync::mpsc::{self, RecvTimeoutError, SyncSender};
    use std::thread;
    use std::time::{Duration, Instant};

    // Launch fails closed if the OS sandbox or the requested policy is unavailable. The executable
    // name is a data parameter, never interpolated into the profile. No project or home access.
    const POLICY: &str = r#"
(version 1)
(deny default)
(import "dyld-support.sb")
(allow process-exec (literal (param "JDE_MODULE")))
(allow file-read* file-map-executable
    (literal (param "JDE_MODULE"))
    (subpath "/usr/lib")
    (subpath "/System/Library")
    (subpath "/System/Volumes/Preboot/Cryptexes/OS/usr/lib"))
(allow file-read-metadata (literal "/") (literal "/dev/null"))
(allow sysctl-read)
(allow signal (target self))
"#;

    // Distinct from brokered HTTPS. This never grants access to arbitrary Unix-domain
    // sockets (e.g. Docker or an SSH agent), a listening port, a project or a keychain.
    const OUTBOUND: &str = r#"
(allow network-outbound (remote ip "*:*"))
(allow network-outbound (remote unix-socket (path "/private/var/run/mDNSResponder")))
(allow mach-lookup (global-name "com.apple.system.opendirectoryd.libinfo")
                   (global-name "com.apple.system.opendirectoryd.membership")
                   (global-name "com.apple.SystemConfiguration.DNSConfiguration"))
(allow file-read* (literal "/private/etc/hosts") (literal "/private/etc/resolv.conf"))
"#;

    // Socket creation has no pathname. Only connect() gets a path grant.
    // No directory, local bind, listener or file access is needed.
    const SOCKET: &str = r#"
(allow system-socket (socket-domain AF_UNIX))
(allow network-outbound (remote unix-socket (path (param "JDE_SOCKET"))))
"#;

    const LOOPBACK_LISTENER: &str = r#"
(allow network-bind (local ip "localhost:*"))
(allow network-inbound (local ip "localhost:*"))
"#;

    fn sandbox_command(
        path: &Path,
        outbound: bool,
        listener: bool,
        socket: Option<&Path>,
    ) -> Result<Command> {
        let program = path.canonicalize().map_err(|_| "missing_executable")?;
        let name = program.to_str().ok_or("invalid_executable")?;
        let mut command = Command::new("/usr/bin/sandbox-exec");
        let mut policy = POLICY.to_owned();
        if outbound {
            policy.push_str(OUTBOUND);
            if let Some(socket) = socket {
                let path = socket.to_str().ok_or("invalid_socket")?;
                command.arg("-D").arg(format!("JDE_SOCKET={path}"));
                policy.push_str(SOCKET);
            }
        }
        if listener {
            policy.push_str(LOOPBACK_LISTENER);
        }
        command
            .env_clear()
            .current_dir("/")
            .arg("-D")
            .arg(format!("JDE_MODULE={name}"))
            .arg("-p")
            .arg(policy)
            .arg(&program)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        Ok(command)
    }

    fn send(tx: &SyncSender<HostFrame>, frame: HostFrame) -> Result<()> {
        tx.try_send(frame).map_err(|_| "protocol_error".into())
    }

    fn receive(input: &mut impl BufRead) -> Result<ModuleFrame> {
        read_frame(input).map_err(|e| {
            if e.kind() == std::io::ErrorKind::UnexpectedEof {
                "module_exited".into()
            } else {
                "invalid_frame".into()
            }
        })
    }

    struct Control<'a> {
        parent: &'a AtomicBool,
        stop: &'a Path,
        cancelled: AtomicBool,
        ready: AtomicBool,
        interactive: AtomicBool,
    }

    impl Control<'_> {
        // Own the child independently of BOTH pipes. A silent module or one that stops reading
        // mid-frame must not be able to pin an editor worker forever.
        fn watch(
            &self,
            mut child: Child,
            tx: SyncSender<HostFrame>,
            finished: mpsc::Receiver<()>,
        ) -> Result<()> {
            let start = Instant::now();
            let reason = loop {
                match finished.recv_timeout(Duration::from_millis(20)) {
                    Ok(()) | Err(RecvTimeoutError::Disconnected) => break None,
                    Err(RecvTimeoutError::Timeout) => {}
                }
                if self.parent.load(Ordering::Acquire) || self.stop.exists() {
                    break Some("cancelled");
                }
                let limit = if self.interactive.load(Ordering::Acquire) {
                    24 * 3600
                } else if self.ready.load(Ordering::Acquire) {
                    300
                } else {
                    5
                };
                if start.elapsed() >= Duration::from_secs(limit) {
                    break Some("module_timeout");
                }
            };
            if reason.is_some() {
                self.cancelled.store(true, Ordering::Release);
                let _ = tx.try_send(HostFrame::Cancel);
            }
            drop(tx);
            let deadline = Instant::now() + Duration::from_millis(250);
            let success = loop {
                match child.try_wait() {
                    Ok(Some(status)) => break status.success(),
                    Ok(None) if Instant::now() < deadline => {
                        thread::sleep(Duration::from_millis(5))
                    }
                    _ => {
                        let _ = child.kill();
                        let _ = child.wait();
                        break false;
                    }
                }
            };
            if let Some(reason) = reason {
                return Err(reason.into());
            }
            if self.parent.load(Ordering::Acquire) {
                return Err("cancelled".into());
            }
            if !success {
                return Err("module_exited".into());
            }
            Ok(())
        }
    }

    struct Invocation<'a> {
        manifest: &'a Manifest,
        command: &'a str,
        args: Value,
        settings: Value,
    }

    // Never let another module borrow tool approvals or credentials scoped to a different ID.
    pub(crate) fn may_delegate(caller: &[Permission], callee: &[Permission]) -> bool {
        caller.contains(&Permission::InvokeModule)
            && callee.iter().all(|p| {
                !matches!(
                    p,
                    Permission::RunProcess
                        | Permission::Connections
                        | Permission::Outbound
                        | Permission::LoopbackListener
                        | Permission::Interactive
                ) && caller.contains(p)
            })
    }

    impl Session<'_> {
        pub(super) fn dispatch(
            &mut self,
            id: &str,
            command: &str,
            args: Value,
            cancel: &AtomicBool,
            caller: Option<&[Permission]>,
        ) -> Result<Value> {
            if cancel.load(Ordering::Acquire) {
                return Err("cancelled".into());
            }
            if self.stack.len() >= 8 || self.stack.iter().any(|s| s == id) {
                return Err("invocation_cycle".into());
            }
            let _lease = self.manager.lease(id, false)?;
            let (installed, path) = self.manager.store.executable(id)?;
            let manifest = &installed.manifest;
            if caller.is_some_and(|p| !may_delegate(p, &manifest.permissions)) {
                return Err("permission_denied".into());
            }
            if !manifest.commands.iter().any(|c| c.id == command) {
                return Err("unknown_command".into());
            }
            let settings = self.manager.effective_settings(manifest)?;
            if cancel.load(Ordering::Acquire) {
                return Err("cancelled".into());
            }
            let stop = self.manager.stop_file(id);
            let control = Control {
                parent: cancel,
                stop: &stop,
                cancelled: AtomicBool::new(false),
                ready: AtomicBool::new(false),
                interactive: AtomicBool::new(false),
            };
            let outbound = manifest.permissions.contains(&Permission::Outbound);
            let listener = manifest.permissions.contains(&Permission::LoopbackListener);
            if (outbound || listener || manifest.permissions.contains(&Permission::Interactive))
                && (!self.trusted || self.project.is_none())
            {
                return Err("untrusted_project".into());
            }
            let socket = if outbound {
                broker::approved_socket(self.manager.profile_root(), id)?
            } else {
                None
            };
            let mut child = sandbox_command(&path, outbound, listener, socket.as_deref())?
                .spawn()
                .map_err(|_| "sandbox_unavailable")?;
            let mut stdin = child.stdin.take().expect("piped stdin");
            let mut reader = BufReader::new(child.stdout.take().expect("piped stdout"));
            self.stack.push(id.to_owned());
            let result = thread::scope(|scope| {
                let (tx, rx) = mpsc::sync_channel::<HostFrame>(16);
                let (finish, finished) = mpsc::channel();
                let sender = tx.clone();
                let watch = scope.spawn(|| control.watch(child, sender, finished));
                scope.spawn(move || {
                    while let Ok(frame) = rx.recv() {
                        if write_frame(&mut stdin, &frame).is_err() {
                            break;
                        }
                    }
                });
                let result = self.exchange(
                    Invocation {
                        manifest,
                        command,
                        args,
                        settings,
                    },
                    &control,
                    &mut reader,
                    &tx,
                );
                drop(tx);
                let _ = finish.send(());
                let status = watch.join().map_err(|_| "watchdog_failed")?;
                match status {
                    Err(e) if e == "cancelled" || e == "module_timeout" => Err(e),
                    _ => result.and_then(|v| status.map(|()| v)),
                }
            });
            self.stack.pop();
            result
        }

        fn exchange(
            &mut self,
            inv: Invocation<'_>,
            control: &Control<'_>,
            input: &mut impl BufRead,
            tx: &SyncSender<HostFrame>,
        ) -> Result<Value> {
            let channel = std::sync::Arc::new(tx.clone());
            let permissions = &inv.manifest.permissions;
            send(
                tx,
                HostFrame::Hello {
                    protocol: PROTOCOL,
                    permissions: permissions
                        .iter()
                        .copied()
                        .filter(|p| {
                            *p == Permission::InvokeModule
                                || (self.trusted && self.project.is_some())
                        })
                        .collect(),
                },
            )?;
            if !matches!(receive(input)?, ModuleFrame::Ready { protocol: PROTOCOL }) {
                return Err("protocol_mismatch".into());
            }
            control.ready.store(true, Ordering::Release);
            send(
                tx,
                HostFrame::Invoke {
                    command: inv.command.to_owned(),
                    args: inv.args,
                    settings: inv.settings,
                    locale: if self.ru { "ru" } else { "en" }.into(),
                },
            )?;
            let mut next = 1;
            let mut count = 0u32;
            loop {
                count += 1;
                if count > 4096 && !control.interactive.load(Ordering::Acquire) {
                    return Err("frame_limit".into());
                }
                let frame = receive(input)?;
                if control.cancelled.load(Ordering::Acquire)
                    || control.parent.load(Ordering::Acquire)
                {
                    return Err("cancelled".into());
                }
                match frame {
                    ModuleFrame::Progress { percent, message }
                        if percent <= 100
                            && message.len() <= 1024
                            && !message.contains(char::is_control) =>
                    {
                        (self.events)(Event::Progress { percent, message });
                    }
                    ModuleFrame::Call { id, request } if id == next => {
                        next += 1;
                        let result = match request {
                            Request::OpenView { html }
                                if self.stack.len() == 1
                                    && permissions.contains(&Permission::Interactive)
                                    && !control.interactive.load(Ordering::Acquire)
                                    && html.len() <= 800 * 1024
                                    && html.contains("<!--CSP-->") =>
                            {
                                let title = inv.manifest.name.get(self.ru).to_owned();
                                let input = crate::ViewInput(std::sync::Arc::downgrade(&channel));
                                self.deliver(control, |reply| Event::OpenView {
                                    module: inv.manifest.id.clone(),
                                    title,
                                    html,
                                    input,
                                    reply,
                                })
                                .inspect(|_| control.interactive.store(true, Ordering::Release))
                            }
                            Request::PostMessage { message }
                                if control.interactive.load(Ordering::Acquire)
                                    && message.is_object() =>
                            {
                                self.deliver(control, |reply| Event::PostMessage { message, reply })
                            }
                            request => {
                                if !control.interactive.load(Ordering::Acquire)
                                    || !matches!(
                                        request,
                                        Request::Store { .. } | Request::Load { .. }
                                    )
                                {
                                    self.remaining =
                                        self.remaining.checked_sub(1).ok_or("request_limit")?;
                                }
                                self.request(inv.manifest, request, &control.cancelled)
                            }
                        };
                        send(tx, HostFrame::Reply { id, result })?;
                    }
                    ModuleFrame::Done { result } => return result,
                    _ => return Err("protocol_error".into()),
                }
            }
        }

        // At most one message in flight per process. Closing a tab, switching the profile
        // or dropping the window interrupts the wait even if WebKit stops responding.
        fn deliver(
            &mut self,
            control: &Control<'_>,
            event: impl FnOnce(SyncSender<Result<()>>) -> Event,
        ) -> Result<Value> {
            let (reply, rx) = mpsc::sync_channel(1);
            (self.events)(event(reply));
            let started = Instant::now();
            while !control.cancelled.load(Ordering::Acquire)
                && started.elapsed() < Duration::from_secs(10)
            {
                match rx.recv_timeout(Duration::from_millis(50)) {
                    Ok(result) => return result.map(|_| Value::Null),
                    Err(RecvTimeoutError::Disconnected) => break,
                    Err(RecvTimeoutError::Timeout) => {}
                }
            }
            Err("view_closed".into())
        }

        fn request(
            &mut self,
            caller: &Manifest,
            request: Request,
            cancel: &AtomicBool,
        ) -> Result<Value> {
            let permissions = &caller.permissions;
            match request {
                Request::Prompt { label, items } => {
                    if !jde_module_sdk::valid_prompt(&label, &items) {
                        return Err("invalid_prompt".into());
                    }
                    self.prompts = self.prompts.checked_sub(1).ok_or("prompt_limit")?;
                    let (reply, responses) = mpsc::sync_channel(1);
                    (self.events)(Event::Prompt {
                        module: caller.id.clone(),
                        label,
                        items: items.clone(),
                        reply,
                    });
                    loop {
                        if cancel.load(Ordering::Acquire) {
                            return Err("cancelled".into());
                        }
                        match responses.recv_timeout(Duration::from_millis(25)) {
                            Err(RecvTimeoutError::Timeout) => continue,
                            Ok(None) | Err(RecvTimeoutError::Disconnected) => {
                                return Ok(Value::Null);
                            }
                            Ok(Some(answer)) => {
                                if answer.len() > 4096
                                    || answer.contains(char::is_control)
                                    || (!items.is_empty() && !items.contains(&answer))
                                {
                                    return Err("invalid_answer".into());
                                }
                                return Ok(Value::String(answer));
                            }
                        }
                    }
                }
                Request::Available { module, command } => {
                    if !permissions.contains(&Permission::InvokeModule) {
                        return Err("permission_denied".into());
                    }
                    let available = !self.stack.contains(&module)
                        && self.stack.len() < 8
                        && self.manager.installed()?.iter().any(|item| {
                            item.enabled
                                && item.manifest.id == module
                                && self.manager.store.supports(&item.manifest)
                                && may_delegate(permissions, &item.manifest.permissions)
                                && item.manifest.commands.iter().any(|c| c.id == command)
                        });
                    Ok(Value::Bool(available))
                }
                Request::Invoke {
                    module,
                    command,
                    args,
                } => {
                    if !permissions.contains(&Permission::InvokeModule) {
                        return Err("permission_denied".into());
                    }
                    self.dispatch(&module, &command, args, cancel, Some(permissions))
                }
                _ => broker::handle(
                    &self.manager.root,
                    &caller.id,
                    permissions,
                    self.project,
                    self.trusted,
                    request,
                    cancel,
                ),
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::os::unix::net::{UnixListener, UnixStream};

        #[test]
        fn seatbelt_restricts_sockets_and_loopback_listeners_independently() {
            const TEST_DIR: &str = "JDE_TEST_SOCKET_DIR";
            let approved = "approved \"one\".sock";
            let other = "other.sock";
            // The test executable doubles as a small sandboxed socket client.
            if let Some(dir) = std::env::var_os(TEST_DIR) {
                let base = Path::new(&dir);
                let permitted = std::env::var_os("JDE_TEST_SOCKET_ALLOWED").is_some();
                assert_eq!(UnixStream::connect(base.join(approved)).is_ok(), permitted);
                assert!(UnixStream::connect(base.join(other)).is_err());
                let listen = std::env::var_os("JDE_TEST_BIND_ALLOWED").is_some();
                assert_eq!(std::net::TcpListener::bind("127.0.0.1:0").is_ok(), listen);
                return;
            }
            let dir = tempfile::tempdir().unwrap();
            let base = dir.path().canonicalize().unwrap();
            let endpoint = base.join(approved);
            let _one = UnixListener::bind(&endpoint).unwrap();
            let _two = UnixListener::bind(base.join(other)).unwrap();
            for (outbound, grant, listen) in [
                (true, true, false),
                (false, true, true),
                (true, false, false),
                (true, true, true),
            ] {
                let mut cmd = sandbox_command(
                    &std::env::current_exe().unwrap(),
                    outbound,
                    listen,
                    grant.then_some(&endpoint),
                )
                .unwrap();
                cmd.env(TEST_DIR, &base)
                    .arg("--exact")
                    .arg("runtime::mac::tests::seatbelt_restricts_sockets_and_loopback_listeners_independently")
                    .arg("--test-threads=1")
                    .stderr(Stdio::piped());
                if outbound && grant {
                    cmd.env("JDE_TEST_SOCKET_ALLOWED", "yes");
                }
                if listen {
                    cmd.env("JDE_TEST_BIND_ALLOWED", "yes");
                }
                let result = cmd.output().unwrap();
                let text = String::from_utf8_lossy(&result.stdout);
                assert!(
                    result.status.success() && text.contains("1 passed"),
                    "{text}\n{}",
                    String::from_utf8_lossy(&result.stderr)
                );
            }
        }
    }
}
#[cfg(all(test, target_os = "macos"))]
pub(super) use mac::may_delegate;
