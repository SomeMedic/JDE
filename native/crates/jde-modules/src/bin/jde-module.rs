//! Developer tools for signing and testing the same native modules JDE loads.
//! Require an explicit profile so a test command cannot mutate a user's default installation.
#![forbid(unsafe_code)]

use jde_module_sdk::{PROTOCOL, valid_id};
#[cfg(unix)]
use jde_modules::broker;
use jde_modules::{Event, Manager, Manifest, Permission, catalog, package};
use serde_json::{Value, json};
use std::fs::{self, File, OpenOptions};
#[cfg(unix)]
use std::io::IsTerminal;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

const USAGE: &str = r#"JDE module developer tools

  jde-module init ID DIR [SDK_PATH]             Create a standalone Rust module
  jde-module keygen PRIVATE_KEY                  Create a signing key and print its public key
  jde-module pack MANIFEST EXE PRIVATE_KEY OUT.jdemod
                                                 Create a package and signed OUT.jdemod.json

  jde-module --root DIR COMMAND                  Use a specific profile's modules directory

  source add LOCATION PUBLIC_KEY                 Pin a signed catalog (no download)
  source list | source remove LOCATION           Review or remove pinned catalogs
  catalog | list                                 Show available or installed modules as JSON
  install ID VERSION [--grant CSV]               Install a reviewed version
  update ID VERSION [--grant CSV]                Upgrade an installed module
  rollback ID [--grant CSV]                      Restore the previous version
  enable ID | disable ID | remove ID [--purge]   Keep data unless --purge is specified
  settings ID | set ID KEY JSON                 Read or update non-secret settings
  invoke ID COMMAND [--project DIR] [--trusted] [--ru] [--args JSON] [--answers JSON_ARRAY]
  workspace-list ID --project DIR --trusted      List other saved workspaces in this profile
  workspace-export ID SOURCE --project DIR --trusted
                                                 Export a private copy for review
  workspace-import ID --project DIR --trusted --confirm SHA256
                                                 Copy the reviewed revision into an empty workspace
  allow-mcp ID SERVER EXE [ARG...]               Approve a local JSON-RPC server and arguments
  revoke-mcp ID SERVER                           Remove a local server approval
  allow-tool ID PROGRAM EXE [ARG...]             Approve this exact program and arguments
  revoke-tool ID PROGRAM                         Remove a tool approval
  allow-socket ID ABSOLUTE_SOCKET_PATH           Approve one existing Unix socket for outbound access
  revoke-socket ID                               Stop the module and revoke socket access
  allow-file ID KEY KIND ABSOLUTE_PATH          Approve one existing file or Oracle client folder
  revoke-file ID KEY                             Revoke access and stop the module
  connect ID NAME HTTPS_ORIGIN                   Read one bearer token from piped stdin
  disconnect ID NAME                             Delete a connection

LOCATION is an absolute .json path or HTTPS URL. Verify public keys out of band.
DIR for --root is typically ~/.jde/User/modules. Use a temporary directory for testing.
CSV lists the permissions you grant, e.g. read_project,network. No implicit grants.
Use --trusted only for a project you trust. Never pass secrets as command-line arguments.
Close the module before approving a socket. Use its canonical path without symlinks.
Only approve trusted services. A socket may provide access to your account or machine.

Workspace recovery is available for jde.mission, jde.horizon and jde.cassini on Unix.
Close the module tab first. DIR is the destination project, even after a move.
Choose a source from workspace-list and inspect the private file from workspace-export.
Only pass its confirmation digest to workspace-import if you trust the destination
publisher with this data. The source stays in place. Existing data cannot be overwritten.
Link counts reflect enabled recipient modules. Remote resources are never contacted.
"#;

const MAIN_RS: &str = r#"use jde_module_sdk::{json, serve};

fn main() -> std::io::Result<()> {
    serve(|ctx, invocation| {
        if invocation.command != "hello" {
            return Err("unknown_command".into());
        }
        let ru = invocation.locale == "ru";
        ctx.progress(25, if ru { "Приветствие" } else { "Greeting" })?;
        ctx.check_cancelled()?;
        Ok(json!(if ru { "Привет от JDE!" } else { "Hello from JDE!" }))
    })
}
"#;

fn main() -> std::process::ExitCode {
    if let Err(message) = run(std::env::args().skip(1).collect()) {
        eprintln!("jde-module: {message}");
        std::process::ExitCode::FAILURE
    } else {
        std::process::ExitCode::SUCCESS
    }
}

fn read_file(path: &Path, max: usize) -> Result<Vec<u8>, String> {
    let meta = path
        .symlink_metadata()
        .map_err(|_| "Cannot inspect input file")?;
    if !meta.is_file() || meta.len() > max as u64 {
        return Err("Expected a regular file within size limits".into());
    }
    let file = File::open(path).map_err(|_| "Cannot open input file")?;
    let mut bytes = Vec::new();
    file.take(max as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read input file")?;
    if bytes.len() > max {
        return Err("Input file too large".into());
    }
    Ok(bytes)
}

fn create(path: &Path, bytes: &[u8], private: bool) -> Result<(), String> {
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    if private {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    #[cfg(not(unix))]
    if private {
        return Err("Create a signing key on a supported platform".into());
    }
    let mut f = options
        .open(path)
        .map_err(|_| "Cannot create file. Choose a new path in an existing directory")?;
    if f.write_all(bytes).and_then(|_| f.sync_all()).is_err() {
        let _ = fs::remove_file(path);
        return Err("Cannot save file".into());
    }
    Ok(())
}

fn init(id: &str, dir: &Path, sdk: Option<&String>) -> Result<(), String> {
    if !valid_id(id) {
        return Err("Invalid module ID".into());
    }
    let sdk = sdk
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../jde-module-sdk"));
    let sdk = fs::canonicalize(sdk).map_err(|_| "Set SDK_PATH to the jde-module-sdk crate")?;
    let sdk_path = sdk.to_str().ok_or("SDK path requires UTF-8")?;
    if !sdk.join("Cargo.toml").is_file() || sdk_path.chars().any(char::is_control) {
        return Err("Set SDK_PATH to the jde-module-sdk crate".into());
    }
    let cargo = format!(
        r#"[package]
name = "jde-module-example"
version = "0.1.0"
edition = "2024"
publish = false

[dependencies]
jde-module-sdk = {{ path = {} }}

[workspace]
"#,
        json!(sdk_path)
    );
    let manifest = json!({
        "id": id, "version": "0.1.0", "protocol": PROTOCOL, "jde": "*",
        "os": std::env::consts::OS, "arch": std::env::consts::ARCH,
        "name": {"en": "Greeting", "ru": "Приветствие"},
        "description": {"en": "Show a greeting from a module.", "ru": "Показать приветствие от модуля."},
        "permissions": [], "requires": [], "settings": [],
        "commands": [{"id":"hello", "title":{"en":"Say Hello", "ru":"Поздороваться"}, "surface":"message"}]
    });
    let config = serde_json::to_string_pretty(&manifest).map_err(|_| "Cannot encode manifest")?;
    fs::create_dir(dir).map_err(|_| "Choose a new project directory in an existing folder")?;
    fs::create_dir(dir.join("src")).map_err(|_| "Cannot create src directory")?;
    create(&dir.join("Cargo.toml"), cargo.as_bytes(), false)?;
    create(&dir.join("module.json"), config.as_bytes(), false)?;
    create(&dir.join("src/main.rs"), MAIN_RS.as_bytes(), false)?;
    create(
        &dir.join(".gitignore"),
        b"/target/\n*.jdemod\n*.jdemod.json\n*.key\n",
        false,
    )?;
    Ok(())
}

fn pack(manifest: &str, exe: &str, private_key: &str, out: &str) -> Result<(), String> {
    let key = Path::new(private_key);
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if key
            .symlink_metadata()
            .map_err(|_| "Cannot inspect private key")?
            .mode()
            & 0o077
            != 0
        {
            return Err(
                "Signing key permissions must be private. Use chmod 600 on the key file".into(),
            );
        }
    }
    let secret = String::from_utf8(read_file(key, 128)?).map_err(|_| "Invalid signing key")?;
    let manifest: Manifest = serde_json::from_slice(&read_file(Path::new(manifest), 256 * 1024)?)
        .map_err(|_| "Invalid module manifest")?;
    let bytes = package::pack(
        &manifest,
        &read_file(Path::new(exe), package::MAX_PACKAGE)?,
        &secret,
    )?;
    let file = Path::new(out)
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("Missing output filename")?;
    let signed = catalog::sign_entry(&manifest, &bytes, file, &secret)?;
    let public = package::public_key(&secret)?;
    create(Path::new(out), &bytes, false)?;
    if let Err(e) = create(Path::new(&format!("{out}.json")), &signed, false) {
        let _ = fs::remove_file(out);
        return Err(e);
    }
    println!(
        "{}",
        json!({"public_key":public,"sha256":package::sha256(&bytes),"size":bytes.len()})
    );
    Ok(())
}

fn grants(args: &[String]) -> Result<Vec<Permission>, String> {
    if args.is_empty() {
        return Ok(Vec::new());
    }
    let [flag, csv] = args else {
        return Err("Expected --grant CSV".into());
    };
    if flag != "--grant" {
        return Err("Expected --grant CSV".into());
    }
    let mut permissions = Vec::new();
    for token in csv.split(',') {
        let p: Permission =
            serde_json::from_value(json!(token)).map_err(|_| "Unknown permission")?;
        if permissions.contains(&p) {
            return Err("Duplicate permission".into());
        }
        permissions.push(p);
    }
    Ok(permissions)
}

fn value(s: &str) -> Result<Value, String> {
    serde_json::from_str(s).map_err(|_| "Expected valid JSON".into())
}

fn invoke(
    manager: &Manager,
    id: &str,
    cmd: &str,
    mut options: &[String],
    cancel: &AtomicBool,
) -> Result<(), String> {
    let mut project = None;
    let (mut trusted, mut ru, mut args) = (false, false, None);
    let mut answers = None;
    while let Some((flag, rest)) = options.split_first() {
        options = rest;
        match flag.as_str() {
            "--project" if project.is_none() => {
                let (dir, rest) = options
                    .split_first()
                    .ok_or("Expected a project directory")?;
                let dir = fs::canonicalize(dir).map_err(|_| "Cannot open project")?;
                if !dir.is_dir() {
                    return Err("Expected a project directory".into());
                }
                project = Some(dir);
                options = rest;
            }
            "--trusted" if !trusted => trusted = true,
            "--ru" if !ru => ru = true,
            "--answers" if answers.is_none() => {
                let (input, rest) = options.split_first().ok_or("Expected answers")?;
                let values: Vec<Option<String>> = serde_json::from_str(input)
                    .map_err(|_| "Supply an array of non-secret strings or nulls")?;
                if values.len() > 8 {
                    return Err("At most eight answers".into());
                }
                answers = Some(values.into_iter());
                options = rest;
            }
            "--args" if args.is_none() => {
                let (input, rest) = options.split_first().ok_or("Expected JSON arguments")?;
                args = Some(value(input)?);
                options = rest;
            }
            _ => return Err("Invalid or repeated invoke option".into()),
        }
    }
    if trusted && project.is_none() {
        return Err("--trusted requires --project DIR".into());
    }
    let result = manager.invoke(
        id,
        cmd,
        args.unwrap_or(Value::Null),
        project.as_deref(),
        trusted,
        ru,
        cancel,
        &mut |event| match event {
            Event::OpenView { reply, .. } | Event::PostMessage { reply, .. } => {
                let _ = reply.try_send(Err("view_unavailable".into()));
            }
            Event::Prompt { reply, .. } => {
                let _ = reply.try_send(answers.as_mut().and_then(Iterator::next).flatten());
            }
            Event::Progress { percent, message } => {
                let clean: String = message.chars().filter(|c| !c.is_control()).collect();
                eprintln!("{percent}% {clean}");
            }
        },
    )?;
    println!("{result}");
    Ok(())
}

fn run(args: Vec<String>) -> Result<(), String> {
    let Some((first, rest)) = args.split_first() else {
        print!("{USAGE}");
        return Ok(());
    };
    match (first.as_str(), rest) {
        ("--help" | "-h" | "help", []) => {
            print!("{USAGE}");
            Ok(())
        }
        ("init", [id, dir, sdk @ ..]) if sdk.len() <= 1 => init(id, Path::new(dir), sdk.first()),
        ("keygen", [file]) => {
            let secret = package::generate_key()?;
            create(Path::new(file), secret.as_bytes(), true)?;
            println!("{}", package::public_key(&secret)?);
            Ok(())
        }
        ("pack", [manifest, exe, key, out]) => pack(manifest, exe, key, out),
        ("--root", [path, command, rest @ ..]) => {
            let root = Path::new(path);
            if !root.is_absolute() || root.parent().is_none() {
                return Err("Use an absolute profile module directory".into());
            }
            profile(root, command, rest)
        }
        _ => Err("Invalid command. Run jde-module --help for usage".into()),
    }
}

fn profile(root: &Path, command: &str, args: &[String]) -> Result<(), String> {
    let manager = Manager::new(root.to_owned(), env!("CARGO_PKG_VERSION").into());
    let cancel = AtomicBool::new(false);
    match (command, args) {
        ("source", [action, source, key]) if action == "add" => {
            catalog::add_catalog(root, source, key)?
        }
        ("source", [action, source]) if action == "remove" => {
            catalog::remove_catalog(root, source)?
        }
        ("source", [action]) if action == "list" => println!("{}", json!(catalog::sources(root)?)),
        ("catalog", []) => {
            let entries = manager.catalog(&cancel)?.into_iter().map(|entry| {
                json!({"manifest":entry.manifest,"size":entry.size,"public_key":entry.public_key})
            }).collect::<Vec<_>>();
            println!("{}", json!(entries));
        }
        ("list", []) => {
            let items = manager.installed()?.into_iter().map(|m| {
                json!({"manifest":m.manifest,"enabled":m.enabled,"public_key":m.public_key,"previous":m.previous})
            }).collect::<Vec<_>>();
            println!("{}", json!(items));
        }
        #[cfg(unix)]
        ("workspace-list", [id, flag, path, trust])
            if flag == "--project" && trust == "--trusted" =>
        {
            println!(
                "{}",
                json!(manager.workspace_list(id, Path::new(path), true)?)
            );
        }
        #[cfg(unix)]
        ("workspace-export", [id, source, flag, path, trust])
            if flag == "--project" && trust == "--trusted" =>
        {
            println!(
                "{}",
                json!(manager.workspace_export(id, Path::new(path), true, source)?)
            );
        }
        #[cfg(unix)]
        ("workspace-import", [id, flag, path, trust, confirm, hash])
            if flag == "--project" && trust == "--trusted" && confirm == "--confirm" =>
        {
            println!(
                "{}",
                json!(manager.workspace_import(id, Path::new(path), true, hash)?)
            );
        }
        ("install" | "update", [id, version, opts @ ..]) => {
            let approved = grants(opts)?;
            let installed = manager.installed()?.iter().any(|m| m.manifest.id == *id);
            if installed != (command == "update") {
                return Err("Use install for a new module or update for an existing module".into());
            }
            let mut matching = manager.catalog(&cancel)?.into_iter().filter(|e| {
                e.manifest.id == *id
                    && e.manifest.version == *version
                    && e.manifest.os == std::env::consts::OS
                    && e.manifest.arch == std::env::consts::ARCH
            });
            let entry = matching
                .next()
                .ok_or("No matching catalog version for this platform")?;
            if matching.next().is_some() {
                return Err(
                    "Multiple matching catalog entries. Remove the conflicting source".into(),
                );
            }
            manager.install(&entry, &approved, &cancel)?;
        }
        ("rollback", [id, opts @ ..]) => {
            manager.rollback(id, &grants(opts)?)?;
        }
        ("enable" | "disable", [id]) => manager.set_enabled(id, command == "enable")?,
        ("remove", [id]) => manager.remove(id, false)?,
        ("remove", [id, flag]) if flag == "--purge" => manager.remove(id, true)?,
        ("settings", [id]) => println!("{}", manager.settings(id)?),
        ("set", [id, key, input]) => manager.set_setting(id, key, value(input)?)?,
        ("invoke", [id, cmd, opts @ ..]) => invoke(&manager, id, cmd, opts, &cancel)?,
        #[cfg(unix)]
        ("allow-mcp", [id, program, path, argv @ ..]) => {
            require_permission(&manager, id, Permission::RunProcess)?;
            broker::allow_mcp(root, id, program, Path::new(path), argv)?;
        }
        #[cfg(unix)]
        ("revoke-mcp", [id, program]) => broker::revoke_mcp(root, id, program)?,
        #[cfg(unix)]
        ("allow-tool", [id, program, path, argv @ ..]) => {
            require_permission(&manager, id, Permission::RunProcess)?;
            broker::allow_tool(root, id, program, Path::new(path), argv)?;
        }
        #[cfg(unix)]
        ("revoke-tool", [id, program]) => broker::revoke_tool(root, id, program)?,
        #[cfg(unix)]
        ("allow-file", [id, key, kind, path]) => {
            let kind = match kind.as_str() {
                "read_file" => broker::LocalFileKind::ReadFile,
                "sqlite_read" => broker::LocalFileKind::SqliteRead,
                "sqlite_write" => broker::LocalFileKind::SqliteWrite,
                "oracle_client" => broker::LocalFileKind::OracleClient,
                _ => {
                    return Err(
                        "Expected read_file, sqlite_read, sqlite_write, or oracle_client".into(),
                    );
                }
            };
            broker::allow_local_file(root, id, key, Path::new(path), kind)?;
        }
        #[cfg(unix)]
        ("revoke-file", [id, key]) => broker::revoke_local_file(root, id, key)?,
        #[cfg(unix)]
        ("allow-socket", [id, path]) => broker::allow_socket(root, id, Path::new(path))?,
        #[cfg(unix)]
        ("revoke-socket", [id]) => broker::revoke_socket(root, id)?,
        #[cfg(unix)]
        ("connect", [id, name, origin]) => {
            require_permission(&manager, id, Permission::Connections)?;
            let input = std::io::stdin();
            if input.is_terminal() {
                return Err("Pipe the connection token to stdin".into());
            }
            let mut token = String::new();
            input
                .take(8193)
                .read_to_string(&mut token)
                .map_err(|_| "Cannot read token")?;
            if token.len() > 8192 {
                return Err("Connection token too long".into());
            }
            broker::set_connection(root, id, name, origin, token.trim_end_matches(['\r', '\n']))?;
        }
        #[cfg(unix)]
        ("disconnect", [id, name]) => broker::remove_connection(root, id, name)?,
        _ => return Err("Invalid profile command. Run jde-module --help for usage".into()),
    }
    Ok(())
}

#[cfg(unix)]
fn require_permission(manager: &Manager, id: &str, permission: Permission) -> Result<(), String> {
    if !manager
        .installed()?
        .iter()
        .any(|m| m.manifest.id == id && m.manifest.permissions.contains(&permission))
    {
        return Err("Install the module and grant the required permission first".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn permission_names_are_explicit() {
        assert!(grants(&[]).unwrap().is_empty());
        assert_eq!(
            grants(&["--grant".into(), "network,read_project".into()]).unwrap(),
            vec![Permission::Network, Permission::ReadProject]
        );
        for bad in ["*", "", "network,network", "unknown", "network,"] {
            assert!(grants(&["--grant".into(), bad.into()]).is_err());
        }
    }

    #[test]
    #[cfg(unix)]
    fn socket_requires_installation_and_an_explicit_path() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let id = String::from("sample.hello");
        assert!(profile(root, "allow-socket", std::slice::from_ref(&id)).is_err());
        assert!(profile(root, "allow-socket", &[id.clone(), "/socket".into()]).is_err());
        assert!(!root.join("data").exists());
        assert!(profile(root, "revoke-socket", &[id, "/socket".into()]).is_err());
    }

    #[test]
    #[cfg(unix)]
    fn pack_never_replaces_an_existing_package_or_catalog() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let project = root.join("greeting");
        init("hello.jde", &project, None).unwrap();
        let secret = root.join("signing.key");
        let exe = root.join("fixture");
        let out = root.join("greeting.jdemod");
        let index = root.join("greeting.jdemod.json");
        let manifest = project.join("module.json");
        create(&secret, package::generate_key().unwrap().as_bytes(), true).unwrap();
        fs::write(&exe, b"example").unwrap();
        let package = || {
            pack(
                manifest.to_str().unwrap(),
                exe.to_str().unwrap(),
                secret.to_str().unwrap(),
                out.to_str().unwrap(),
            )
        };
        fs::write(&index, b"existing").unwrap();
        assert!(package().is_err());
        assert_eq!(fs::read(&index).unwrap(), b"existing");
        assert!(!out.exists());
        fs::remove_file(&index).unwrap();
        package().unwrap();
        let bytes = fs::read(&out).unwrap();
        fs::write(&exe, b"new").unwrap();
        assert!(package().is_err());
        assert_eq!(fs::read(&out).unwrap(), bytes);
    }

    #[test]
    #[cfg(unix)]
    fn scaffolding_and_key_generation_never_overwrite_existing_files() {
        let temp = tempfile::tempdir().unwrap();
        let secret = temp.path().join("signing.key");
        let project = temp.path().join("greeting");
        init("hello.jde", &project, None).unwrap();
        let manifest: Manifest =
            serde_json::from_slice(&fs::read(project.join("module.json")).unwrap()).unwrap();
        manifest.validate().unwrap();
        assert!(init("hello.jde", &project, None).is_err());
        create(&secret, b"secret", true).unwrap();
        assert!(create(&secret, b"replacement", true).is_err());
        assert_eq!(fs::read(&secret).unwrap(), b"secret");
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&secret).unwrap().permissions().mode() & 0o077,
                0
            );
        }
    }
}
