//! One sandboxed process per command. The UI never waits for a pipe or performs broker work.
use super::{Event, Manager, Result};
use serde_json::Value;
use std::path::Path;
use std::sync::atomic::AtomicBool;

#[cfg(any(test, target_os = "macos"))]
mod git_jobs;

// Interactive pages can remain open for a working day. Their bounds are rates,
// not a lifetime count of status refreshes or file selections. Delegated and
// noninteractive commands still share Session's finite request allowance.
#[cfg(any(test, target_os = "macos"))]
struct InteractiveBudget {
    calls: RateWindow,
    actions: RateWindow,
}

#[cfg(any(test, target_os = "macos"))]
struct RateWindow {
    start: std::time::Instant,
    used: u32,
    limit: u32,
}

#[cfg(any(test, target_os = "macos"))]
impl RateWindow {
    fn new(now: std::time::Instant, limit: u32) -> Self {
        Self {
            start: now,
            used: 0,
            limit,
        }
    }

    fn admit(&mut self, now: std::time::Instant) -> Result<()> {
        if now.saturating_duration_since(self.start) >= std::time::Duration::from_secs(1) {
            self.start = now;
            self.used = 0;
        }
        if self.used == self.limit {
            return Err("rate_limited".into());
        }
        self.used += 1;
        Ok(())
    }
}

#[cfg(any(test, target_os = "macos"))]
impl InteractiveBudget {
    fn new(now: std::time::Instant) -> Self {
        Self {
            calls: RateWindow::new(now, 240),
            actions: RateWindow::new(now, 32),
        }
    }

    fn admit(
        &mut self,
        remaining: &mut usize,
        request: &jde_module_sdk::Request,
        interactive: bool,
        now: std::time::Instant,
    ) -> Result<()> {
        use jde_module_sdk::Request;
        if !interactive || matches!(request, Request::Invoke { .. }) {
            *remaining = remaining.checked_sub(1).ok_or("request_limit")?;
            return Ok(());
        }
        // Cancellation must remain usable after a page exhausts either rate.
        // Already-built interactive modules also treat PostMessage failures as
        // terminal. Delivery has its own one-message acknowledgement backpressure
        // and cancellation deadline; reject neither valid stream bursts nor posts
        // merely because an unrelated broker rate was exhausted.
        if matches!(request, Request::CancelJob { .. })
            || matches!(request, Request::ProjectIo { op, .. } if op == "cancel")
            || matches!(request, Request::PostMessage { message } if message.is_object())
        {
            return Ok(());
        }
        self.calls.admit(now)?;
        if !matches!(
            request,
            Request::PollJob { .. }
                | Request::Store { .. }
                | Request::Load { .. }
                | Request::WorkspaceLoad { .. }
                | Request::WorkspaceSave { .. }
        ) && !matches!(request, Request::ProjectIo { op, .. } if matches!(op.as_str(), "read" | "write"))
            && !matches!(request, Request::Containers { operation, .. } if matches!(operation.as_str(), "shell_read" | "shell_input" | "shell_resize"))
        {
            self.actions.admit(now)?;
        }
        Ok(())
    }
}

// Check the complete wire envelope, including JSON escaping, without allocating
// a second serialized copy. An oversized broker response is a normal API error;
// it must not terminate the sole protocol writer and strand the interactive view.
#[cfg(any(test, target_os = "macos"))]
fn bounded_reply(id: u64, result: Result<Value>) -> jde_module_sdk::HostFrame {
    use jde_module_sdk::{HostFrame, MAX_FRAME};
    struct FrameSize(usize);
    impl std::io::Write for FrameSize {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            let size = self.0.saturating_add(bytes.len());
            if size > MAX_FRAME {
                return Err(std::io::ErrorKind::InvalidData.into());
            }
            self.0 = size;
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let frame = HostFrame::Reply { id, result };
    if serde_json::to_writer(FrameSize(0), &frame).is_ok() {
        frame
    } else {
        HostFrame::Reply {
            id,
            result: Err("limit_exceeded".into()),
        }
    }
}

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

// A live tab owns the invocation until the owner closes it or its lease is
// revoked. Operations retain their individual timeouts and cancellation.
#[cfg(any(test, target_os = "macos"))]
fn expired(elapsed: std::time::Duration, ready: bool, interactive: bool) -> bool {
    !interactive && elapsed.as_secs() >= if ready { 300 } else { 5 }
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

    #[cfg(test)]
    fn sandbox_command(
        path: &Path,
        outbound: bool,
        listener: bool,
        socket: Option<&Path>,
    ) -> Result<Command> {
        sandbox_command_with_files(path, outbound, listener, socket, &[])
    }

    fn sandbox_command_with_files(
        path: &Path,
        outbound: bool,
        listener: bool,
        socket: Option<&Path>,
        grants: &[(String, broker::LocalFileGrant)],
    ) -> Result<Command> {
        let program = path.canonicalize().map_err(|_| "missing_executable")?;
        let name = program.to_str().ok_or("invalid_executable")?;
        let mut command = Command::new("/usr/bin/sandbox-exec");
        command.env_clear();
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
        for (index, (_, grant)) in grants.iter().enumerate() {
            let key = format!("JDE_FILE_{index}");
            let name = grant.path.to_str().ok_or("invalid_path")?;
            command.arg("-D").arg(format!("{key}={name}"));
            // SQLite resolves every component with lstat/readlink before opening
            // its selected file. Metadata permits that check, never directory
            // listing or reading other files in these ancestor directories.
            for (depth, parent) in grant.path.ancestors().skip(1).enumerate() {
                let ancestor = format!("{key}_parent_{depth}");
                command.arg("-D").arg(format!(
                    "{ancestor}={}",
                    parent.to_str().ok_or("invalid_path")?
                ));
                policy.push_str(&format!(
                    "(allow file-read-metadata (literal (param \"{ancestor}\")))\n"
                ));
            }
            match grant.kind {
                broker::LocalFileKind::OracleClient => {
                    // This is the one directory selected in the native chooser.
                    // It may contain executable client libraries but is never writable.
                    policy.push_str(&format!(
                        "\n(allow file-read* file-map-executable (subpath (param \"{key}\")))\n"
                    ));
                    command.env("DPI_ORACLE_CLIENT_LIB_DIR", name);
                }
                broker::LocalFileKind::ReadFile
                | broker::LocalFileKind::SqliteRead
                | broker::LocalFileKind::SqliteWrite => {
                    policy.push_str(&format!(
                        "\n(allow file-read* (literal (param \"{key}\")))\n"
                    ));
                    if grant.kind == broker::LocalFileKind::SqliteWrite {
                        policy.push_str(&format!(
                            "(allow file-write* (literal (param \"{key}\")))\n"
                        ));
                    }
                    if matches!(
                        grant.kind,
                        broker::LocalFileKind::SqliteRead | broker::LocalFileKind::SqliteWrite
                    ) {
                        for suffix in ["-wal", "-shm", "-journal"] {
                            let side = format!("{key}_{}", suffix.trim_start_matches('-'));
                            command.arg("-D").arg(format!("{side}={name}{suffix}"));
                            policy.push_str(&format!(
                                "(allow file-read* (literal (param \"{side}\")))\n"
                            ));
                            if grant.kind == broker::LocalFileKind::SqliteWrite {
                                policy.push_str(&format!(
                                    "(allow file-write* (literal (param \"{side}\")))\n"
                                ));
                            }
                        }
                    }
                }
            }
        }
        command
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
        let frame = match frame {
            HostFrame::Reply { id, result } => super::bounded_reply(id, result),
            frame => frame,
        };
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
                if super::expired(
                    start.elapsed(),
                    self.ready.load(Ordering::Acquire),
                    self.interactive.load(Ordering::Acquire),
                ) {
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
        publisher: &'a str,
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
                        | Permission::Git
                        | Permission::Containers
                        | Permission::Connections
                        | Permission::Outbound
                        | Permission::LoopbackListener
                        | Permission::Interactive
                        | Permission::LocalFiles
                        | Permission::Secrets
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
            if (outbound
                || listener
                || manifest.permissions.iter().any(|permission| {
                    matches!(
                        permission,
                        Permission::Interactive | Permission::LocalFiles | Permission::Secrets
                    )
                }))
                && (!self.trusted || self.project.is_none())
            {
                return Err("untrusted_project".into());
            }
            let socket = if outbound {
                broker::approved_socket(self.manager.profile_root(), id)?
            } else {
                None
            };
            let grants = if manifest.permissions.contains(&Permission::LocalFiles) {
                broker::approved_local_files(self.manager.profile_root(), id)?
            } else {
                Vec::new()
            };
            let mut sandbox =
                sandbox_command_with_files(&path, outbound, listener, socket.as_deref(), &grants)?;
            let mut child = sandbox.spawn().map_err(|_| "sandbox_unavailable")?;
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
                        publisher: &installed.public_key,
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
            let mut terminals = broker::containers::Terminals::default();
            let mut project_io =
                broker::ProjectIo::new(&self.manager.root, self.project, self.trusted, permissions);
            let mut workspace = broker::WorkspaceStore::new(
                &self.manager.root,
                &inv.manifest.id,
                inv.publisher,
                self.project,
                self.trusted,
                permissions,
            );
            let mut jobs = super::git_jobs::GitJobs::new(
                &self.manager.root,
                &inv.manifest.id,
                permissions,
                self.project,
                self.trusted,
            );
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
            let mut budget = super::InteractiveBudget::new(Instant::now());
            loop {
                count = count.saturating_add(1);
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
                        if let Err(error) = budget.admit(
                            &mut self.remaining,
                            &request,
                            control.interactive.load(Ordering::Acquire) && self.stack.len() == 1,
                            Instant::now(),
                        ) {
                            // This is the invocation worker, never the UI thread.
                            // A rejected flood must yield rather than spin while
                            // replies and the independent cancellation watch run.
                            thread::sleep(Duration::from_millis(2));
                            send(
                                tx,
                                HostFrame::Reply {
                                    id,
                                    result: Err(error),
                                },
                            )?;
                            continue;
                        }
                        let result = match request {
                            Request::Containers { operation, args }
                                if operation.starts_with("shell_")
                                    && self.stack.len() == 1
                                    && control.interactive.load(Ordering::Acquire)
                                    && self.trusted
                                    && self.project.is_some()
                                    && permissions.contains(&Permission::Containers) =>
                            {
                                broker::containers::shell(&mut terminals, &operation, args)
                            }
                            Request::Containers { .. } => Err("invalid_job_request".into()),
                            Request::ProjectIo { op, args } => {
                                project_io.handle(&op, args, &control.cancelled)
                            }
                            Request::WorkspaceLoad { offset } => {
                                workspace.load(offset, &control.cancelled)
                            }
                            Request::WorkspaceSave {
                                revision,
                                offset,
                                chunk,
                                last,
                            } => workspace.save(revision, offset, chunk, last, &control.cancelled),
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
                            Request::StartJob { request }
                                if control.interactive.load(Ordering::Acquire)
                                    && self.stack.len() == 1 =>
                            {
                                jobs.start(*request)
                            }
                            Request::PollJob { job }
                                if control.interactive.load(Ordering::Acquire) =>
                            {
                                jobs.poll(job)
                            }
                            Request::CancelJob { job }
                                if control.interactive.load(Ordering::Acquire) =>
                            {
                                jobs.cancel(job)
                            }
                            // An older module may use synchronous Git calls. Never
                            // allow those to race a worker mutating the same index.
                            Request::Git { .. } | Request::ConnectedGit { .. }
                                if jobs.running() =>
                            {
                                Err("operation_in_progress".into())
                            }
                            request => self.request(inv.manifest, request, &control.cancelled),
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
        fn git_capability_cannot_be_borrowed_by_module_delegation() {
            let caller = [Permission::InvokeModule, Permission::Git];
            assert!(!may_delegate(&caller, &[Permission::Git]));
            assert!(may_delegate(&caller, &[]));
        }

        #[test]
        fn seatbelt_local_files_are_exact_and_sqlite_sidecars_are_bounded() {
            use std::os::unix::fs::MetadataExt;
            const DIR: &str = "JDE_TEST_FILES_DIR";
            if let Some(dir) = std::env::var_os(DIR) {
                let base = Path::new(&dir);
                let allowed = std::env::var_os("JDE_TEST_FILES_ALLOWED").is_some();
                let writable = std::env::var_os("JDE_TEST_FILES_WRITE").is_some();
                assert_eq!(std::fs::read(base.join("database.sqlite")).is_ok(), allowed);
                assert_eq!(
                    std::fs::read(base.join("database.sqlite-wal")).is_ok(),
                    allowed
                );
                assert!(std::fs::read(base.join("private.txt")).is_err());
                assert_eq!(
                    std::fs::write(base.join("database.sqlite-shm"), b"sidecar").is_ok(),
                    writable
                );
                assert!(std::fs::write(base.join("database.sqlite-backup"), b"unrelated").is_err());
                return;
            }
            let dir = tempfile::tempdir().unwrap();
            let base = dir.path().canonicalize().unwrap();
            let path = base.join("database.sqlite");
            std::fs::write(&path, b"sqlite").unwrap();
            std::fs::write(base.join("database.sqlite-wal"), b"wal").unwrap();
            std::fs::write(base.join("private.txt"), b"unrelated").unwrap();
            let meta = path.metadata().unwrap();
            for kind in [None, Some("sqlite_read"), Some("sqlite_write")] {
                let grants = kind.map(|kind| ("database".into(),serde_json::from_value::<broker::LocalFileGrant>(serde_json::json!({"path":path,"kind":kind,"publisher":"test","device":meta.dev(),"inode":meta.ino()})).unwrap())).into_iter().collect::<Vec<_>>();
                let mut cmd = sandbox_command_with_files(
                    &std::env::current_exe().unwrap(),
                    false,
                    false,
                    None,
                    &grants,
                )
                .unwrap();
                cmd.env(DIR,&base).arg("--exact").arg("runtime::mac::tests::seatbelt_local_files_are_exact_and_sqlite_sidecars_are_bounded").arg("--test-threads=1").stderr(Stdio::piped());
                if kind.is_some() {
                    cmd.env("JDE_TEST_FILES_ALLOWED", "yes");
                }
                if kind == Some("sqlite_write") {
                    cmd.env("JDE_TEST_FILES_WRITE", "yes");
                }
                let result = cmd.output().unwrap();
                assert!(
                    result.status.success()
                        && String::from_utf8_lossy(&result.stdout).contains("1 passed"),
                    "{}\n{}",
                    String::from_utf8_lossy(&result.stdout),
                    String::from_utf8_lossy(&result.stderr)
                );
            }
        }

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

#[cfg(test)]
mod limits_tests {
    use super::*;
    use jde_module_sdk::{HostFrame, MAX_FRAME, Request, read_frame, write_frame};
    use serde_json::json;
    use std::io::Cursor;
    use std::time::{Duration, Instant};

    #[test]
    fn opening_the_view_replaces_the_command_deadline_with_tab_ownership() {
        assert!(!expired(Duration::from_millis(4999), false, false));
        assert!(expired(Duration::from_secs(5), false, false));
        assert!(!expired(Duration::from_secs(299), true, false));
        assert!(expired(Duration::from_secs(300), true, false));
        for seconds in [300, 86399, 86400, 86401, 7 * 86400] {
            assert!(!expired(Duration::from_secs(seconds), true, true));
        }
    }

    fn action() -> Request {
        Request::StartJob {
            request: Box::new(Request::Git {
                operation: "status".into(),
                args: json!({}),
            }),
        }
    }

    #[test]
    fn project_io_chunks_observe_the_call_budget_but_cancellation_is_always_available() {
        let now = Instant::now();
        let mut budget = InteractiveBudget::new(now);
        let mut remaining = 512;
        let request = |op: &str| Request::ProjectIo {
            op: op.into(),
            args: json!({"path":"stream.bin"}),
        };
        for _ in 0..120 {
            for op in ["write", "read"] {
                budget
                    .admit(&mut remaining, &request(op), true, now)
                    .unwrap();
            }
        }
        assert_eq!(
            budget.admit(&mut remaining, &request("read"), true, now),
            Err("rate_limited".into())
        );
        budget
            .admit(&mut remaining, &request("cancel"), true, now)
            .unwrap();
        assert_eq!(remaining, 512);
    }

    #[test]
    fn interactive_limits_leave_poll_cancel_and_storage_available_after_action_rejection() {
        let now = Instant::now();
        let mut budget = InteractiveBudget::new(now);
        let mut remaining = 512;
        for _ in 0..32 {
            budget.admit(&mut remaining, &action(), true, now).unwrap();
        }
        assert_eq!(
            budget.admit(&mut remaining, &action(), true, now),
            Err("rate_limited".into())
        );
        for request in [
            Request::PollJob { job: 1 },
            Request::CancelJob { job: 1 },
            Request::Store {
                key: "selection".into(),
                value: json!("src/main.rs"),
            },
            Request::Load {
                key: "selection".into(),
            },
            Request::PostMessage {
                message: json!({"type":"selection"}),
            },
        ] {
            budget.admit(&mut remaining, &request, true, now).unwrap();
        }
        assert_eq!(remaining, 512);
        // Saturating the lightweight rate still cannot prevent cancellation.
        while budget
            .admit(&mut remaining, &Request::PollJob { job: 1 }, true, now)
            .is_ok()
        {}
        budget
            .admit(&mut remaining, &Request::CancelJob { job: 1 }, true, now)
            .unwrap();
        budget
            .admit(
                &mut remaining,
                &action(),
                true,
                now + Duration::from_secs(1),
            )
            .unwrap();
    }

    #[test]
    fn legacy_stream_bursts_over_240_events_remain_valid_after_broker_rate_exhaustion() {
        let now = Instant::now();
        let mut budget = InteractiveBudget::new(now);
        let mut remaining = 512;
        let event = Request::PostMessage {
            message: json!({"kind":"stream","body":"next event"}),
        };
        // Voyager propagates post_message failures to its main event loop. This
        // burst must not terminate an already-built Voyager or any of its sessions.
        for _ in 0..1024 {
            budget.admit(&mut remaining, &event, true, now).unwrap();
        }
        for _ in 0..32 {
            budget.admit(&mut remaining, &action(), true, now).unwrap();
        }
        assert_eq!(
            budget.admit(&mut remaining, &action(), true, now),
            Err("rate_limited".into())
        );
        while budget
            .admit(&mut remaining, &Request::PollJob { job: 1 }, true, now)
            .is_ok()
        {}
        // The stream remains usable even with both unrelated buckets exhausted.
        for _ in 0..1024 {
            budget.admit(&mut remaining, &event, true, now).unwrap();
        }
        budget
            .admit(&mut remaining, &Request::CancelJob { job: 1 }, true, now)
            .unwrap();
        assert_eq!(remaining, 512);
    }

    #[test]
    fn rate_window_recovers_only_at_its_monotonic_boundary() {
        let now = Instant::now();
        let mut rate = RateWindow::new(now, 1);
        rate.admit(now).unwrap();
        assert_eq!(rate.admit(now), Err("rate_limited".into()));
        assert_eq!(
            rate.admit(now + Duration::from_millis(999)),
            Err("rate_limited".into())
        );
        rate.admit(now + Duration::from_secs(1)).unwrap();
        assert_eq!(rate.admit(now), Err("rate_limited".into()));
        rate.admit(now + Duration::from_secs(2)).unwrap();
    }

    #[test]
    fn noninteractive_and_delegated_calls_keep_the_shared_finite_allowance() {
        let now = Instant::now();
        let mut budget = InteractiveBudget::new(now);
        let mut remaining = 2;
        budget.admit(&mut remaining, &action(), false, now).unwrap();
        let delegated = Request::Invoke {
            module: "sample.other".into(),
            command: "inspect".into(),
            args: json!({}),
        };
        budget.admit(&mut remaining, &delegated, true, now).unwrap();
        assert_eq!(remaining, 0);
        assert_eq!(
            budget.admit(&mut remaining, &action(), false, now),
            Err("request_limit".into())
        );
        assert_eq!(
            budget.admit(&mut remaining, &delegated, true, now),
            Err("request_limit".into())
        );
        budget.admit(&mut remaining, &action(), true, now).unwrap();
    }

    #[test]
    fn response_limit_includes_the_full_envelope_and_largest_request_identifier() {
        let overhead = serde_json::to_vec(&HostFrame::Reply {
            id: u64::MAX,
            result: Ok(Value::String(String::new())),
        })
        .unwrap()
        .len();
        let fitting = bounded_reply(
            u64::MAX,
            Ok(Value::String("x".repeat(MAX_FRAME - overhead))),
        );
        let mut bytes = Vec::new();
        write_frame(&mut bytes, &fitting).unwrap();
        assert_eq!(bytes.len(), MAX_FRAME + 1);
        assert!(matches!(fitting, HostFrame::Reply { result: Ok(_), .. }));
        assert!(matches!(
            bounded_reply(
                u64::MAX,
                Ok(Value::String("x".repeat(MAX_FRAME - overhead + 1)))
            ),
            HostFrame::Reply { result: Err(error), .. } if error == "limit_exceeded"
        ));
    }

    #[test]
    fn escaped_results_and_oversized_errors_become_nonfatal_bounded_replies() {
        let controls = "\0".repeat(MAX_FRAME / 6);
        assert!(controls.len() < MAX_FRAME);
        let mut transport = Vec::new();
        for (index, result) in [
            Ok(json!(controls)),
            Err(controls),
            Err("x".repeat(MAX_FRAME)),
        ]
        .into_iter()
        .enumerate()
        {
            let frame = bounded_reply(index as u64 + 1, result);
            assert!(matches!(
                &frame,
                HostFrame::Reply { result: Err(error), .. } if error == "limit_exceeded"
            ));
            write_frame(&mut transport, &frame).unwrap();
        }
        // A later ordinary call still traverses the same writer and decoder.
        write_frame(&mut transport, &bounded_reply(4, Ok(json!({"ok":true})))).unwrap();
        let mut input = Cursor::new(transport);
        for id in 1..=3 {
            assert!(matches!(
                read_frame::<_, HostFrame>(&mut input).unwrap(),
                HostFrame::Reply { id: actual, result: Err(error) }
                    if actual == id && error == "limit_exceeded"
            ));
        }
        assert!(matches!(
            read_frame::<_, HostFrame>(&mut input).unwrap(),
            HostFrame::Reply { id: 4, result: Ok(value) } if value == json!({"ok":true})
        ));
    }
}
