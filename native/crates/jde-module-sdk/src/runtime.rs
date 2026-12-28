//! Single-command module process. Only this process holds the module's application code.

use std::{
    io::{self, BufRead, BufReader, Write},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    thread,
};

use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;

use crate::{
    HostFrame, ModuleFrame, PROTOCOL, Permission, Request, read_frame, valid_id, valid_prompt,
    write_frame,
};

mod workspace;

/// The command, arguments, effective profile settings, and display language for this invocation.
pub struct Invocation {
    pub command: String,
    pub args: Value,
    pub settings: Value,
    pub locale: String,
}

impl Invocation {
    /// Select strings using the current JDE display language.
    pub fn is_russian(&self) -> bool {
        self.locale == "ru"
    }

    /// Decode one setting using a Rust type, without including the value in errors.
    pub fn setting<T: DeserializeOwned>(&self, id: &str) -> Result<T, String> {
        let v = self.settings.get(id).ok_or("missing_setting")?;
        serde_json::from_value(v.clone()).map_err(|_| "invalid_setting".into())
    }
}

/// A UTF-8 snapshot and the digest to present on the next write.
#[derive(Deserialize)]
pub struct ProjectFile {
    pub text: String,
    pub sha256: String,
}

/// A response from JDE's network broker.
#[derive(Deserialize)]
pub struct HttpResponse {
    pub status: u16,
    pub body: String,
}

/// Captured output of a tool approved by the host.
#[derive(Deserialize)]
pub struct ProcessOutput {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

type Reply = (u64, Result<Value, String>);

/// One host connection. Check cancellation regularly while computing between host calls.
pub struct Context<'a> {
    permissions: Vec<Permission>,
    output: &'a mut dyn Write,
    replies: Receiver<Reply>,
    events: Option<Receiver<Value>>,
    cancelled: Arc<AtomicBool>,
    last_id: u64,
}

impl Context<'_> {
    /// Whether this invocation negotiated a permission. The host checks trust again at use.
    pub fn allows(&self, permission: Permission) -> bool {
        self.permissions.contains(&permission)
    }

    /// True if JDE cancelled the command or closed the transport.
    pub fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    pub fn check_cancelled(&self) -> Result<(), String> {
        if self.cancelled() {
            Err("cancelled".into())
        } else {
            Ok(())
        }
    }

    /// Update the host's progress indicator using plain text in the current locale.
    pub fn progress(&mut self, percent: u8, message: impl Into<String>) -> Result<(), String> {
        self.check_cancelled()?;
        let message = message.into();
        if percent > 100 || message.len() > 1024 || message.chars().any(char::is_control) {
            return Err("invalid_progress".into());
        }
        write_frame(
            &mut self.output,
            &ModuleFrame::Progress { percent, message },
        )
        .map_err(send_error)
    }

    /// Open one editor for this invocation. The host supplies the CSP and script nonce.
    /// The receiver disconnects on cancellation. Closing the tab ends the invocation.
    pub fn open_view(&mut self, html: impl Into<String>) -> Result<Receiver<Value>, String> {
        if !self.allows(Permission::Interactive) || self.events.is_none() {
            return Err("view_unavailable".into());
        }
        self.call(Request::OpenView { html: html.into() })?;
        self.events.take().ok_or_else(|| "view_unavailable".into())
    }

    /// The host acknowledges delivery to the panel before another message can be posted.
    pub fn post_message(&mut self, message: Value) -> Result<(), String> {
        if self.events.is_some() {
            return Err("view_unavailable".into());
        }
        self.call(Request::PostMessage { message }).map(|_| ())
    }

    /// Make a single request to JDE. No retries occur, including on a broken connection.
    pub fn call(&mut self, request: Request) -> Result<Value, String> {
        self.check_cancelled()?;
        let id = self.last_id.checked_add(1).ok_or("limit_exceeded")?;
        let frame = ModuleFrame::Call { id, request };
        let choices = match &frame {
            ModuleFrame::Call {
                request: Request::Prompt { label, items },
                ..
            } => {
                if !valid_prompt(label, items) {
                    return Err("invalid_request".into());
                }
                Some(items)
            }
            _ => None,
        };
        write_frame(&mut self.output, &frame).map_err(send_error)?;
        self.last_id = id;
        let (reply_id, result) = self.replies.recv().map_err(|_| "cancelled")?;
        if reply_id != id {
            self.cancelled.store(true, Ordering::Release);
            return Err("invalid_reply".into());
        }
        if let (Some(items), Ok(value)) = (choices, &result) {
            match value {
                Value::Null => {}
                Value::String(s) if s.len() <= 4096 && (items.is_empty() || items.contains(s)) => {}
                _ => return Err("invalid_reply".into()),
            }
        }
        result
    }

    fn typed<T: DeserializeOwned>(&mut self, request: Request) -> Result<T, String> {
        serde_json::from_value(self.call(request)?).map_err(|_| "invalid_reply".into())
    }

    /// Ask for nonsecret text. Dismissal returns `None`. Treat the answer as untrusted input.
    /// The answer may contain up to 4,096 UTF-8 bytes. Use configured connections for credentials.
    pub fn prompt(&mut self, label: impl Into<String>) -> Result<Option<String>, String> {
        self.typed(Request::Prompt {
            label: label.into(),
            items: Vec::new(),
        })
    }

    /// Ask the user to select one of up to 100 unique, nonsecret items.
    /// Returns the original item unchanged, or `None` if dismissed.
    pub fn choose(
        &mut self,
        label: impl Into<String>,
        items: Vec<String>,
    ) -> Result<Option<String>, String> {
        if items.is_empty() {
            return Err("invalid_request".into());
        }
        self.typed(Request::Prompt {
            label: label.into(),
            items,
        })
    }

    /// Read a project-relative file. Preserve the digest if you plan to edit it.
    pub fn read(&mut self, path: impl Into<String>) -> Result<ProjectFile, String> {
        self.typed(Request::Read { path: path.into() })
    }

    /// Browse the trusted project or transfer binary data in chunks of at most 64 KiB.
    /// All operations take a relative `path`. Use an empty path to list the root.
    /// `list` and `read` require project_upload or read_documents. The latter only
    /// lists folders and documents and reads PDF, DOC, DOCX or ODT (up to 64 MiB).
    /// `mkdir`, `write` and `cancel` require
    /// project_download. Reads take a byte offset and return {data, size, eof}. Writes
    /// take {offset, data, last}, with standard padded Base64 and sequential offsets.
    /// The final chunk creates a new file, never overwriting an existing destination.
    /// Cancel an unfinished write before retrying it. Closing the invocation also
    /// discards partial files.
    pub fn project_io(&mut self, op: &str, args: Value) -> Result<Value, String> {
        self.call(Request::ProjectIo {
            op: op.to_owned(),
            args,
        })
    }

    /// Create a new file with `None` or replace a matching snapshot with `Some(file.sha256)`.
    /// A conflict requires another read and a user decision before a new write.
    pub fn write(
        &mut self,
        path: impl Into<String>,
        text: impl Into<String>,
        expected: Option<String>,
    ) -> Result<String, String> {
        #[derive(Deserialize)]
        struct Written {
            sha256: String,
        }
        let result: Written = self.typed(Request::Write {
            path: path.into(),
            text: text.into(),
            expected,
        })?;
        Ok(result.sha256)
    }

    /// Send an HTTPS request. Refer to a configured connection by ID instead of passing credentials.
    pub fn http(
        &mut self,
        url: impl Into<String>,
        method: impl Into<String>,
        body: impl Into<String>,
        connection: Option<String>,
    ) -> Result<HttpResponse, String> {
        self.typed(Request::Http {
            url: url.into(),
            method: method.into(),
            body: body.into(),
            connection,
        })
    }

    /// Run an approved program with its declared arguments, without a shell.
    pub fn run(
        &mut self,
        program: impl Into<String>,
        args: Vec<String>,
    ) -> Result<ProcessOutput, String> {
        self.typed(Request::Run {
            program: program.into(),
            args,
        })
    }

    /// Execute a named Git operation in a host-approved, trusted repository.
    /// The host validates operations and arguments; this never accepts a shell command.
    /// Interactive modules should prefer `git_start` for potentially slow operations.
    pub fn git(&mut self, operation: impl Into<String>, args: Value) -> Result<Value, String> {
        let operation = operation.into();
        if !valid_id(&operation) || !args.is_object() {
            return Err("invalid_request".into());
        }
        self.call(Request::Git { operation, args })
    }

    /// Execute Git HTTPS using one named, host-managed origin-bound connection.
    /// Prefer `connected_git_start` in an interactive page. The host resolves the
    /// credential separately for every operation and never falls back to another.
    pub fn connected_git(
        &mut self,
        connection: impl Into<String>,
        origin: impl Into<String>,
        operation: impl Into<String>,
        args: Value,
    ) -> Result<Value, String> {
        let connection = connection.into();
        let operation = operation.into();
        if !valid_id(&connection) || !valid_id(&operation) || !args.is_object() {
            return Err("invalid_request".into());
        }
        self.call(Request::ConnectedGit {
            connection,
            origin: origin.into(),
            operation,
            args,
        })
    }

    /// Start a Git, container or HTTPS operation while keeping the page's
    /// event loop available. Only one job may run at a time in this invocation.
    /// The host independently checks the payload's permissions and project trust.
    pub fn job_start(&mut self, request: Request) -> Result<u64, String> {
        if !matches!(
            request,
            Request::Git { .. }
                | Request::Containers { .. }
                | Request::ConnectedGit { .. }
                | Request::Http { .. }
                | Request::ConnectedHttp { .. }
        ) {
            return Err("invalid_job_request".into());
        }
        if !self.allows(Permission::Interactive) || self.events.is_some() {
            return Err("view_unavailable".into());
        }
        #[derive(Deserialize)]
        struct Started {
            job: u64,
        }
        let result: Started = self.typed(Request::StartJob {
            request: Box::new(request),
        })?;
        if result.job == 0 {
            return Err("invalid_reply".into());
        }
        Ok(result.job)
    }

    /// Poll a job belonging to this invocation. The reply is `{"state":"running"}`
    /// or `{"state":"done","result":...}` / `{"state":"done","error":...}`.
    /// Poll only while a job is active, with a bounded delay between requests.
    pub fn job_poll(&mut self, job: u64) -> Result<Value, String> {
        if job == 0 {
            return Err("invalid_request".into());
        }
        if !self.allows(Permission::Interactive) || self.events.is_some() {
            return Err("view_unavailable".into());
        }
        self.call(Request::PollJob { job })
    }

    /// Request cancellation. A completed operation's result is preserved: stopping
    /// a process cannot undo a commit or a remote change that already succeeded.
    pub fn job_cancel(&mut self, job: u64) -> Result<Value, String> {
        if job == 0 {
            return Err("invalid_request".into());
        }
        if !self.allows(Permission::Interactive) || self.events.is_some() {
            return Err("view_unavailable".into());
        }
        self.call(Request::CancelJob { job })
    }

    /// Start a named Git operation on the host's bounded broker worker.
    pub fn git_start(&mut self, operation: impl Into<String>, args: Value) -> Result<u64, String> {
        let operation = operation.into();
        if !valid_id(&operation) || !args.is_object() {
            return Err("invalid_request".into());
        }
        self.job_start(Request::Git { operation, args })
    }

    /// Start a Git HTTPS job with a connection name, never a credential value.
    pub fn connected_git_start(
        &mut self,
        connection: impl Into<String>,
        origin: impl Into<String>,
        operation: impl Into<String>,
        args: Value,
    ) -> Result<u64, String> {
        let connection = connection.into();
        let operation = operation.into();
        if !valid_id(&connection) || !valid_id(&operation) || !args.is_object() {
            return Err("invalid_request".into());
        }
        self.job_start(Request::ConnectedGit {
            connection,
            origin: origin.into(),
            operation,
            args,
        })
    }

    pub fn git_poll(&mut self, job: u64) -> Result<Value, String> {
        self.job_poll(job)
    }

    pub fn git_cancel(&mut self, job: u64) -> Result<Value, String> {
        self.job_cancel(job)
    }

    /// Start brokered HTTPS without blocking messages from the interactive page.
    pub fn http_start(
        &mut self,
        url: impl Into<String>,
        method: impl Into<String>,
        body: impl Into<String>,
        connection: Option<String>,
    ) -> Result<u64, String> {
        self.job_start(Request::Http {
            url: url.into(),
            method: method.into(),
            body: body.into(),
            connection,
        })
    }

    /// Start HTTPS with host-managed headers and a named, origin-bound credential.
    pub fn connected_http_start(
        &mut self,
        url: impl Into<String>,
        method: impl Into<String>,
        body: impl Into<String>,
        headers: Value,
        connection: impl Into<String>,
    ) -> Result<u64, String> {
        self.job_start(Request::ConnectedHttp {
            url: url.into(),
            method: method.into(),
            body: body.into(),
            headers,
            connection: connection.into(),
        })
    }

    /// Read module-local state in the current profile. A missing key returns JSON null.
    pub fn load(&mut self, key: impl Into<String>) -> Result<Value, String> {
        self.call(Request::Load { key: key.into() })
    }

    /// Return retained host-selected grants with each pinned identity's `available` status.
    /// Requesting this cannot approve a path; unavailable grants may still be revoked by native UI.
    pub fn file_grants(&mut self) -> Result<Value, String> {
        self.call(Request::ListFileGrants)
    }

    pub fn read_granted_file(&mut self, key: impl Into<String>) -> Result<String, String> {
        let value = self.call(Request::ReadGrantedFile { key: key.into() })?;
        value
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| "invalid_reply".into())
    }

    /// Credentials are delivered only to the independently approved native module.
    /// Never forward this value to the view, logs, settings or ordinary storage.
    pub fn secret_get(&mut self, key: impl Into<String>) -> Result<Option<String>, String> {
        let value = self.call(Request::SecretGet { key: key.into() })?;
        if value.is_null() {
            return Ok(None);
        }
        value
            .as_str()
            .map(|value| Some(value.to_owned()))
            .ok_or_else(|| "invalid_reply".into())
    }

    pub fn secret_store(
        &mut self,
        key: impl Into<String>,
        value: impl Into<String>,
    ) -> Result<(), String> {
        self.call(Request::SecretStore {
            key: key.into(),
            value: value.into(),
        })
        .map(|_| ())
    }

    pub fn secret_delete(&mut self, key: impl Into<String>) -> Result<(), String> {
        self.call(Request::SecretDelete { key: key.into() })
            .map(|_| ())
    }

    /// Write nonsecret JSON data to the module's profile storage.
    pub fn store(&mut self, key: impl Into<String>, value: Value) -> Result<(), String> {
        self.typed(Request::Store {
            key: key.into(),
            value,
        })
    }

    /// Check a peer command without installing its module or invoking it.
    pub fn available(
        &mut self,
        module: impl Into<String>,
        command: impl Into<String>,
    ) -> Result<bool, String> {
        self.typed(Request::Available {
            module: module.into(),
            command: command.into(),
        })
    }

    /// Request a command in a second module. Handle missing modules gracefully.
    pub fn invoke(
        &mut self,
        module: impl Into<String>,
        command: impl Into<String>,
        args: Value,
    ) -> Result<Value, String> {
        self.call(Request::Invoke {
            module: module.into(),
            command: command.into(),
            args,
        })
    }
}

fn send_error(error: io::Error) -> String {
    if error.kind() == io::ErrorKind::InvalidData {
        "limit_exceeded"
    } else {
        "disconnected"
    }
    .into()
}

fn invalid_frame() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid JDE module handshake")
}

/// Serve one command, return a final result to the host, and exit.
/// A handler error is an ordinary command failure. A transport or handshake error is an I/O failure.
pub fn serve(
    handler: impl FnOnce(&mut Context<'_>, Invocation) -> Result<Value, String>,
) -> io::Result<()> {
    serve_io(
        BufReader::new(io::stdin()),
        &mut io::stdout().lock(),
        handler,
    )
}

fn serve_io(
    mut input: impl BufRead + Send + 'static,
    output: &mut impl Write,
    handler: impl FnOnce(&mut Context<'_>, Invocation) -> Result<Value, String>,
) -> io::Result<()> {
    let HostFrame::Hello {
        protocol: PROTOCOL,
        permissions,
    } = read_frame(&mut input)?
    else {
        return Err(invalid_frame());
    };
    if permissions.len() > 10
        || permissions
            .iter()
            .enumerate()
            .any(|(i, grant)| permissions[..i].contains(grant))
    {
        return Err(invalid_frame());
    }
    write_frame(output, &ModuleFrame::Ready { protocol: PROTOCOL })?;
    let invocation = match read_frame(&mut input)? {
        HostFrame::Invoke {
            command,
            args,
            settings,
            locale,
        } if valid_id(&command)
            && settings.is_object()
            && matches!(locale.as_str(), "en" | "ru") =>
        {
            Invocation {
                command,
                args,
                settings,
                locale,
            }
        }
        HostFrame::Cancel => {
            return write_frame(
                output,
                &ModuleFrame::Done {
                    result: Err("cancelled".into()),
                },
            );
        }
        _ => return Err(invalid_frame()),
    };
    let (input_tx, events) = mpsc::sync_channel(16);
    let (sender, replies) = mpsc::sync_channel(1);
    let cancelled = Arc::new(AtomicBool::new(false));
    let stop = cancelled.clone();
    // A long-running handler can see cancellation without making another request.
    // The host closes stdin after Done. Joining the reader here would deadlock that handshake.
    thread::Builder::new()
        .name("jde-module-control".into())
        .spawn(move || {
            while let Ok(frame) = read_frame(&mut input) {
                let sent = match frame {
                    HostFrame::Reply { id, result } => sender.try_send((id, result)).is_ok(),
                    HostFrame::Input { message } => input_tx.try_send(message).is_ok(),
                    _ => false,
                };
                if !sent {
                    break;
                }
            }
            stop.store(true, Ordering::Release);
        })?;
    let mut context = Context {
        permissions,
        output,
        replies,
        events: Some(events),
        cancelled,
        last_id: 0,
    };
    let result = handler(&mut context, invocation);
    match write_frame(output, &ModuleFrame::Done { result }) {
        Err(err) if err.kind() == io::ErrorKind::InvalidData => write_frame(
            output,
            &ModuleFrame::Done {
                result: Err("limit_exceeded".into()),
            },
        ),
        other => other,
    }
}

#[cfg(all(test, unix))]
mod tests;
