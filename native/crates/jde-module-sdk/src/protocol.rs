//! JSON Lines framing for a single invocation. Each side reserves stdout for protocol messages.

use crate::Permission;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::io::{self, BufRead, Read, Write};

/// A change to a required field or message shape requires a new protocol number.
pub const PROTOCOL: u32 = 1;
/// Upper bound in bytes for one JSON payload, excluding the terminating LF.
pub const MAX_FRAME: usize = 1024 * 1024;
/// Compact UTF-8 JSON limit for one module's private workspace snapshot.
pub const MAX_WORKSPACE_STATE: usize = 8 * 1024 * 1024;
/// JSON text fragments can double in size when quoted in the protocol envelope.
pub const WORKSPACE_CHUNK: usize = 384 * 1024;

/// Messages sent by JDE. The host can cancel even while a request is outstanding.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum HostFrame {
    Hello {
        protocol: u32,
        permissions: Vec<Permission>,
    },
    Invoke {
        command: String,
        args: Value,
        settings: Value,
        locale: String,
    },
    Reply {
        id: u64,
        result: Result<Value, String>,
    },
    Input {
        message: Value,
    },
    Cancel,
}

/// Messages sent by a module. Only the final result ends the invocation.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ModuleFrame {
    Ready { protocol: u32 },
    Progress { percent: u8, message: String },
    Call { id: u64, request: Request },
    Done { result: Result<Value, String> },
}

/// Operations executed by JDE under the user's grants. Paths are relative to the project root.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    /// Start one cancellable broker operation without blocking the interactive page.
    /// Only Git, container and HTTP payloads are supported; jobs cannot nest.
    StartJob {
        request: Box<Request>,
    },
    /// Read the current invocation's job result. Completed results remain available
    /// until a later start replaces them or the interactive invocation exits.
    PollJob {
        job: u64,
    },
    CancelJob {
        job: u64,
    },
    OpenView {
        html: String,
    },
    PostMessage {
        message: Value,
    },
    ListConnections,
    /// Bounded, project-relative binary I/O. Staged files belong to this invocation.
    ProjectIo {
        op: String,
        args: Value,
    },
    /// Enumerate host-selected paths. This request never creates a grant.
    ListFileGrants,
    /// Read one explicitly approved PEM/key file. Never accepts an arbitrary path.
    ReadGrantedFile {
        key: String,
    },
    SecretGet {
        key: String,
    },
    SecretStore {
        key: String,
        value: String,
    },
    SecretDelete {
        key: String,
    },
    McpStdio {
        program: String,
        body: String,
    },
    ConnectedHttp {
        url: String,
        method: String,
        body: String,
        headers: Value,
        connection: String,
    },
    /// Use a named host credential for one origin-bound Git network operation.
    /// Tokens never cross the module protocol. Only HTTPS transport is supported.
    ConnectedGit {
        connection: String,
        origin: String,
        operation: String,
        args: Value,
    },
    /// Ask for nonsecret text or a choice. JDE returns null if the user dismisses the prompt.
    Prompt {
        label: String,
        items: Vec<String>,
    },
    Read {
        path: String,
    },
    /// A missing digest requests creation, never an unconditional overwrite.
    Write {
        path: String,
        text: String,
        expected: Option<String>,
    },
    /// Refer to a connection by name. JDE supplies its credentials.
    Http {
        url: String,
        method: String,
        body: String,
        connection: Option<String>,
    },
    Run {
        program: String,
        args: Vec<String>,
    },
    /// Docker operations run through the broker on a host-selected local socket.
    /// Shell handles stay bound to the invocation that opened them.
    Containers {
        operation: String,
        args: Value,
    },
    /// A named, validated Git operation. The host chooses the executable, project
    /// boundary and environment; the caller cannot supply shell commands or argv.
    Git {
        operation: String,
        args: Value,
    },
    Load {
        key: String,
    },
    Store {
        key: String,
        value: Value,
    },
    /// Start at zero, then pass the UTF-8 byte count received so far.
    WorkspaceLoad {
        offset: usize,
    },
    /// A single invocation may stage one value. Only the last fragment commits it.
    WorkspaceSave {
        revision: u64,
        offset: usize,
        chunk: String,
        last: bool,
    },
    Invoke {
        module: String,
        command: String,
        args: Value,
    },
    Available {
        module: String,
        command: String,
    },
}

fn frame_limit() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "JDE module message exceeds the frame limit",
    )
}

/// Read one complete line, limiting allocation even if the peer omits the terminator.
pub fn read_frame<R: BufRead, T: DeserializeOwned>(reader: &mut R) -> io::Result<T> {
    let mut bytes = Vec::new();
    reader
        .take(MAX_FRAME as u64 + 1)
        .read_until(b'\n', &mut bytes)?;
    if bytes.pop() != Some(b'\n') {
        return Err(if bytes.len() == MAX_FRAME {
            frame_limit()
        } else {
            io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "Incomplete JDE module message",
            )
        });
    }
    serde_json::from_slice(&bytes)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "Invalid JDE module message"))
}

// Check the limit while encoding. JSON escaping can expand an otherwise small payload substantially.
struct Payload(Vec<u8>);

impl Write for Payload {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.len() > MAX_FRAME - self.0.len() {
            return Err(frame_limit());
        }
        self.0.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Write and flush one line. Reject oversized messages without writing a partial frame.
pub fn write_frame<W: Write, T: Serialize>(writer: &mut W, value: &T) -> io::Result<()> {
    let mut payload = Payload(Vec::new());
    serde_json::to_writer(&mut payload, value).map_err(|err| {
        if err.is_io() {
            frame_limit()
        } else {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "Cannot encode JDE module message",
            )
        }
    })?;
    payload.0.push(b'\n');
    writer.write_all(&payload.0)?;
    writer.flush()
}
