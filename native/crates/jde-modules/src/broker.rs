//! Host-side capabilities for one signed module invocation. Only the host chooses a profile,
//! workspace, trust state, executable and grant set. A module cannot register its own grants.

use crate::package::sha256;
use jde_module_sdk::{Permission, Request, valid_id};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

mod connections;
pub(crate) mod containers;
mod files;
mod git;
mod local_files;
mod mcp;
mod process;
mod secrets;
mod sockets;
pub use connections::{list_connections, purge_connections, remove_connection, set_connection};
#[cfg(any(test, target_os = "macos"))]
pub(crate) use files::project_io::ProjectIo;
#[cfg(target_os = "macos")]
pub(crate) use files::workspace::WorkspaceStore;
pub use files::workspace::recovery::{
    WorkspaceCandidate, WorkspaceExport, WorkspaceRecovery, WorkspaceRestored, WorkspaceSource,
};
#[cfg(target_os = "macos")]
pub(crate) use local_files::{LocalFileGrant, approved_local_files};
pub use local_files::{
    LocalFileKind, allow_local_file, check_local_file_revocation, list_file_grants,
    revoke_local_file, revoke_local_files,
};
pub use secrets::purge_secrets;
#[cfg(target_os = "macos")]
pub(crate) use sockets::approved_socket;
pub use sockets::{allow_socket, revoke_socket};

const DENIED: &str = "permission_denied";
const INVALID: &str = "invalid_request";
const LIMIT: &str = "limit_exceeded";
const FAILED: &str = "unavailable";
// Text may expand sixfold through JSON escaping. Leave room for the rest of the reply.
const TEXT_LIMIT: usize = 128 * 1024;
type Reply<T> = Result<T, String>;

fn check_cancel(cancel: &AtomicBool) -> Reply<()> {
    if cancel.load(Ordering::Acquire) {
        return Err("cancelled".into());
    }
    Ok(())
}

fn id(value: &str) -> Reply<()> {
    valid_id(value).then_some(()).ok_or_else(|| INVALID.into())
}

/// Dispatch on the host's worker, never on a UI thread. The runtime routes inter-module calls
/// separately so a request handled here can never implicitly run another module.
pub fn handle(
    root: &Path,
    module: &str,
    permissions: &[Permission],
    project: Option<&Path>,
    trusted: bool,
    request: Request,
    cancel: &AtomicBool,
) -> Reply<Value> {
    id(module)?;
    check_cancel(cancel)?;
    let require = |p| permissions.contains(&p).then_some(()).ok_or(DENIED);
    match request {
        Request::Load { key } => {
            id(&key)?;
            let data = files::module_dir(root, module)?;
            let mut values: BTreeMap<String, Value> = files::load(&data, "storage.json")?;
            Ok(values.remove(&key).unwrap_or(Value::Null))
        }
        Request::Store { key, value } => {
            id(&key)?;
            let data = files::module_dir(root, module)?;
            files::update::<Value>(&data, "storage.json", &key, Some(value), cancel)?;
            Ok(Value::Null)
        }
        _ if !trusted || project.is_none() => Err("untrusted_project".into()),
        Request::ListConnections => {
            require(Permission::Connections)?;
            list_connections(root, module)
        }
        Request::ListFileGrants => {
            require(Permission::LocalFiles)?;
            list_file_grants(root, module)
        }
        Request::ReadGrantedFile { key } => {
            require(Permission::LocalFiles)?;
            local_files::read_granted_file(root, module, &key)
        }
        Request::SecretGet { key } => {
            require(Permission::Secrets)?;
            Ok(json!(secrets::get(root, module, &key)?))
        }
        Request::SecretStore { key, value } => {
            require(Permission::Secrets)?;
            secrets::store(root, module, &key, &value)?;
            Ok(Value::Null)
        }
        Request::SecretDelete { key } => {
            require(Permission::Secrets)?;
            secrets::delete(root, module, &key)?;
            Ok(Value::Null)
        }
        Request::OpenView { .. }
        | Request::PostMessage { .. }
        | Request::ProjectIo { .. }
        | Request::WorkspaceLoad { .. }
        | Request::WorkspaceSave { .. } => Err(DENIED.into()),
        Request::Read { path } => {
            require(Permission::ReadProject)?;
            let (dir, name) = files::parent(root, project.ok_or(DENIED)?, &path)?;
            let bytes = files::read(&dir, name, TEXT_LIMIT)?;
            let digest = sha256(&bytes);
            let text = String::from_utf8(bytes).map_err(|_| "invalid_utf8")?;
            Ok(json!({ "text": text, "sha256": digest }))
        }
        Request::Write {
            path,
            text,
            expected,
        } => {
            require(Permission::WriteProject)?;
            if text.len() > TEXT_LIMIT {
                return Err(LIMIT.into());
            }
            let (dir, name) = files::parent(root, project.ok_or(DENIED)?, &path)?;
            files::write(&dir, name, text.as_bytes(), expected.as_deref(), cancel)?;
            Ok(json!({ "sha256": sha256(text.as_bytes()) }))
        }
        Request::ConnectedHttp {
            url,
            method,
            body,
            headers,
            connection,
        } => {
            require(Permission::Network)?;
            require(Permission::Connections)?;
            connections::http(
                root,
                module,
                &url,
                &method,
                &body,
                Some(&connection),
                &headers,
                cancel,
            )
        }
        Request::Http {
            url,
            method,
            body,
            connection,
        } => {
            require(Permission::Network)?;
            if connection.is_some() {
                require(Permission::Connections)?;
            }
            connections::http(
                root,
                module,
                &url,
                &method,
                &body,
                connection.as_deref(),
                &Value::Null,
                cancel,
            )
        }
        Request::McpStdio { program, body } => {
            require(Permission::RunProcess)?;
            id(&program)?;
            let data = files::module_dir(root, module)?;
            let mut tools: BTreeMap<String, Tool> = files::load(&data, "mcp.json")?;
            let tool = tools.remove(&program).ok_or(DENIED)?;
            if executable_hash(&tool.path, cancel)? != tool.sha256 {
                return Err(DENIED.into());
            }
            let mut cmd = Command::new(&tool.path);
            cmd.current_dir(project.ok_or(DENIED)?)
                .args(tool.args)
                .env_clear();
            mcp::exchange(cmd, &body, cancel)
        }
        Request::Run { program, args } => {
            require(Permission::RunProcess)?;
            id(&program)?;
            let data = files::module_dir(root, module)?;
            let mut tools: BTreeMap<String, Tool> = files::load(&data, "tools.json")?;
            let tool = tools.remove(&program).ok_or(DENIED)?;
            if tool.args != args || executable_hash(&tool.path, cancel)? != tool.sha256 {
                return Err(DENIED.into());
            }
            let mut cmd = Command::new(&tool.path);
            cmd.current_dir(project.ok_or(DENIED)?).args(args);
            let output = process::run(cmd, &[], cancel, Duration::from_secs(30))?;
            Ok(json!({
                "code": output.status.code().unwrap_or(-1),
                "stdout": std::str::from_utf8(&output.stdout).map_err(|_| "invalid_utf8")?,
                "stderr": std::str::from_utf8(&output.stderr).map_err(|_| "invalid_utf8")?,
            }))
        }
        Request::Containers { operation, args } => {
            require(Permission::Containers)?;
            containers::handle(project.ok_or(DENIED)?, &operation, args, cancel)
        }
        Request::Git { operation, args } => {
            require(Permission::Git)?;
            git::handle(project.ok_or(DENIED)?, &operation, &args, cancel)
        }
        Request::ConnectedGit {
            connection,
            origin,
            operation,
            args,
        } => {
            require(Permission::Git)?;
            require(Permission::Network)?;
            require(Permission::Connections)?;
            connections::git(
                root,
                module,
                project.ok_or(DENIED)?,
                &connection,
                &origin,
                &operation,
                &args,
                cancel,
            )
        }
        Request::Invoke { .. }
        | Request::Available { .. }
        | Request::Prompt { .. }
        | Request::StartJob { .. }
        | Request::PollJob { .. }
        | Request::CancelJob { .. } => Err(DENIED.into()),
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Tool {
    path: PathBuf,
    sha256: String,
    args: Vec<String>,
}

fn executable_hash(path: &Path, cancel: &AtomicBool) -> Reply<String> {
    use rustix::fs::{Mode, OFlags, open};
    use sha2::{Digest, Sha256};
    let flags = OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC | OFlags::NOFOLLOW;
    let file = std::fs::File::from(open(path, flags, Mode::empty()).map_err(|_| DENIED)?);
    let meta = file.metadata().map_err(|_| DENIED)?;
    if !path.is_absolute()
        || !meta.is_file()
        || meta.mode() & 0o111 == 0
        || meta.mode() & 0o6000 != 0
    {
        return Err(DENIED.into());
    }
    let mut sha = Sha256::new();
    let mut input = file.take(512 * 1024 * 1024 + 1);
    let mut chunk = [0; 16384];
    loop {
        check_cancel(cancel)?;
        let n = input.read(&mut chunk).map_err(|_| FAILED)?;
        if n == 0 {
            break;
        }
        sha.update(&chunk[..n]);
    }
    if input.limit() == 0 {
        return Err(LIMIT.into());
    }
    Ok(crate::package::hex(&sha.finalize()))
}

/// Register an exact trusted executable and argument list from an explicit user action.
/// Granting a tool is equivalent to allowing that particular invocation with the user's OS rights.
pub fn allow_tool(
    root: &Path,
    module: &str,
    program: &str,
    executable: &Path,
    args: &[String],
) -> Reply<()> {
    save_tool(root, module, program, executable, args, "tools.json")
}

/// MCP grants explicitly allow a JSON-RPC conversation over standard input.
pub fn allow_mcp(
    root: &Path,
    module: &str,
    program: &str,
    executable: &Path,
    args: &[String],
) -> Reply<()> {
    save_tool(root, module, program, executable, args, "mcp.json")
}

fn save_tool(
    root: &Path,
    module: &str,
    program: &str,
    executable: &Path,
    args: &[String],
    file: &str,
) -> Reply<()> {
    id(module)?;
    id(program)?;
    if !executable.is_absolute()
        || args.len() > 128
        || args.iter().any(|a| a.contains('\0') || a.len() > 8192)
    {
        return Err(INVALID.into());
    }
    let path = executable.canonicalize().map_err(|_| FAILED)?;
    let tool = Tool {
        sha256: executable_hash(&path, &AtomicBool::new(false))?,
        path,
        args: args.to_vec(),
    };
    let data = files::module_dir(root, module)?;
    files::update(&data, file, program, Some(tool), &AtomicBool::new(false))
}

/// Revoke the interactive MCP grant independently from command-only approvals.
pub fn revoke_mcp(root: &Path, module: &str, program: &str) -> Reply<()> {
    id(module)?;
    id(program)?;
    let data = files::module_dir(root, module)?;
    files::update::<Tool>(&data, "mcp.json", program, None, &AtomicBool::new(false))
}

/// Revoke a trusted tool without deleting other settings or data.
pub fn revoke_tool(root: &Path, module: &str, program: &str) -> Reply<()> {
    id(module)?;
    id(program)?;
    let data = files::module_dir(root, module)?;
    files::update::<Tool>(&data, "tools.json", program, None, &AtomicBool::new(false))
}

#[cfg(test)]
mod tests;
