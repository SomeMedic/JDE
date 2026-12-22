//! Access a bearer credential only for its approved HTTPS origin. Resolve it in the host
//! and send it through a private pipe, never in the module protocol or process arguments.

use super::{
    AtomicBool, BTreeMap, Command, DENIED, Deserialize, Duration, FAILED, INVALID, LIMIT, Path,
    Reply, Serialize, TEXT_LIMIT, Value, check_cancel, id, json, process, sha256,
};
use url::Url;

#[cfg(test)]
mod git_tests;

#[derive(Serialize, Deserialize)]
struct Connection {
    origin: String,
    token: String,
}

type Connections = BTreeMap<String, Connection>;

fn service(root: &Path) -> Reply<String> {
    let path = root.canonicalize().map_err(|_| FAILED)?;
    Ok(format!(
        "dev.somemedic.jde.modules.{}",
        sha256(path.as_os_str().as_encoded_bytes())
    ))
}

#[cfg(target_os = "macos")]
mod vault {
    use super::*;
    use security_framework::passwords::{
        delete_generic_password, get_generic_password, set_generic_password,
    };
    const MISSING: i32 = -25300; // errSecItemNotFound

    pub(super) fn load(service: &str, module: &str) -> Reply<Connections> {
        match get_generic_password(service, module) {
            Ok(raw) => serde_json::from_slice(&raw).map_err(|_| FAILED.into()),
            Err(e) if e.code() == MISSING => Ok(Connections::new()),
            Err(_) => Err(FAILED.into()),
        }
    }

    pub(super) fn save(service: &str, module: &str, items: &Connections) -> Reply<()> {
        if items.is_empty() {
            return match delete_generic_password(service, module) {
                Ok(()) => Ok(()),
                Err(e) if e.code() == MISSING => Ok(()),
                Err(_) => Err(FAILED.into()),
            };
        }
        let bytes = serde_json::to_vec(items).map_err(|_| FAILED)?;
        if bytes.len() > 32768 {
            return Err(LIMIT.into());
        }
        set_generic_password(service, module, &bytes).map_err(|_| FAILED.into())
    }
}

#[cfg(not(target_os = "macos"))]
mod vault {
    use super::*;
    pub(super) fn load(_: &str, _: &str) -> Reply<Connections> {
        Err("secure_store_unavailable".into())
    }
    pub(super) fn save(_: &str, _: &str, items: &Connections) -> Reply<()> {
        if items.is_empty() {
            Ok(())
        } else {
            Err("secure_store_unavailable".into())
        }
    }
}

fn https(raw: &str) -> Reply<Url> {
    if raw.len() > 8192
        || raw
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return Err(INVALID.into());
    }
    let url = Url::parse(raw).map_err(|_| INVALID)?;
    if url.scheme() != "https"
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(INVALID.into());
    }
    Ok(url)
}

fn valid_token(secret: &str) -> bool {
    (1..=8192).contains(&secret.len()) && secret.bytes().all(|b| b.is_ascii_graphic())
}

/// Only expose display names and their approved origins to the signed client.
pub fn list_connections(root: &Path, module: &str) -> Reply<Value> {
    id(module)?;
    let connections = vault::load(&service(root)?, module)?;
    Ok(Value::Array(
        connections
            .into_iter()
            .map(|(name, c)| json!({"name": name, "origin": c.origin}))
            .collect(),
    ))
}

/// Bind a user-supplied bearer token to a named origin. Never store this token in settings.
pub fn set_connection(
    root: &Path,
    module: &str,
    name: &str,
    origin: &str,
    secret: &str,
) -> Reply<()> {
    id(module)?;
    id(name)?;
    let url = https(origin)?;
    if url.path() != "/" || url.query().is_some() || !valid_token(secret) {
        return Err(INVALID.into());
    }
    let service = service(root)?;
    let mut connections = vault::load(&service, module)?;
    connections.insert(
        name.to_owned(),
        Connection {
            origin: url.origin().ascii_serialization(),
            token: secret.to_owned(),
        },
    );
    vault::save(&service, module, &connections)
}

/// Remove access to one named credential for this module in this profile.
pub fn remove_connection(root: &Path, module: &str, name: &str) -> Reply<()> {
    id(module)?;
    id(name)?;
    let service = service(root)?;
    let mut connections = vault::load(&service, module)?;
    connections.remove(name);
    vault::save(&service, module, &connections)
}

/// Remove all of this module's credential grants without affecting other profiles.
pub fn purge_connections(root: &Path, module: &str) -> Reply<()> {
    id(module)?;
    vault::save(&service(root)?, module, &Connections::new())
}

/// A credential is resolved anew for every operation, under this profile and
/// module's namespace. No caller-supplied token, alternate account or fallback.
#[allow(
    clippy::too_many_arguments,
    reason = "Keep the existing broker call context explicit at the credential boundary"
)]
pub(super) fn git(
    root: &Path,
    module: &str,
    project: &Path,
    name: &str,
    origin: &str,
    operation: &str,
    args: &Value,
    cancel: &AtomicBool,
) -> Reply<Value> {
    id(name)?;
    check_cancel(cancel)?;
    let credential = vault::load(&service(root)?, module)?
        .remove(name)
        .ok_or(DENIED)?;
    let auth = GitAuth::new(origin, credential)?;
    super::git::handle_connected(project, operation, args, &auth, cancel)
}

/// Opaque host-only authorization. Never derive Debug or serialize this type.
pub(super) struct GitAuth {
    credential: Connection,
}

impl GitAuth {
    fn new(expected: &str, credential: Connection) -> Reply<Self> {
        let expected = https(expected)?;
        if expected.path() != "/"
            || expected.query().is_some()
            || credential.origin != expected.origin().ascii_serialization()
            || !valid_token(&credential.token)
        {
            return Err(DENIED.into());
        }
        Ok(Self { credential })
    }

    fn remote(&self, remote: &str) -> Reply<Url> {
        let remote = https(remote)?;
        if remote.query().is_some() || remote.path() == "/" {
            return Err(INVALID.into());
        }
        let expected = if self.credential.origin == "https://api.github.com" {
            "https://github.com"
        } else {
            &self.credential.origin
        };
        if remote.origin().ascii_serialization() != expected {
            return Err(DENIED.into());
        }
        Ok(remote)
    }

    fn basic(&self) -> String {
        encode64(format!("x-access-token:{}", self.credential.token).as_bytes())
    }

    fn config(&self, remote: &Url) -> Vec<(String, String)> {
        let mut config: Vec<(String, String)> = [
            ("credential.helper", ""),
            ("credential.interactive", "false"),
            ("core.hooksPath", "/dev/null"),
            ("core.fsmonitor", "false"),
            ("core.askPass", "/usr/bin/false"),
            ("http.extraHeader", ""),
            ("http.followRedirects", "false"),
            ("http.sslVerify", "true"),
            ("http.proxy", ""),
            ("http.cookieFile", "/dev/null"),
            ("http.saveCookies", "false"),
            ("submodule.recurse", "false"),
            ("fetch.recurseSubmodules", "false"),
            ("push.recurseSubmodules", "no"),
            ("push.gpgSign", "false"),
            ("protocol.allow", "never"),
            ("protocol.https.allow", "always"),
        ]
        .into_iter()
        .map(|(key, value)| (key.into(), value.into()))
        .collect();
        config.push((
            format!(
                "http.{}/.extraHeader",
                remote.origin().ascii_serialization()
            ),
            format!("Authorization: Basic {}", self.basic()),
        ));
        config
    }

    fn redact(&self, output: &mut std::process::Output) {
        for secret in [
            self.credential.token.clone(),
            self.basic(),
            encode64(self.credential.token.as_bytes()),
        ] {
            output.stdout = replace_secret(&output.stdout, secret.as_bytes());
            output.stderr = replace_secret(&output.stderr, secret.as_bytes());
        }
    }

    /// Authenticate in a disposable bare repository that contains only a host
    /// config, object snapshot and refs. Live config/includes, worktree settings,
    /// filters and hooks are never read by a secret-bearing process. All transfer
    /// and checkout/integration phases run later with the ordinary token-free env.
    pub(super) fn run(
        &self,
        cmd: Command,
        input: &[u8],
        remote: &str,
        cancel: &AtomicBool,
        timeout: Duration,
    ) -> Reply<std::process::Output> {
        self.run_with(
            cmd,
            input,
            remote,
            cancel,
            timeout,
            |cmd, config, cancel, timeout| {
                process::run_git_connected(cmd, config, &[], cancel, timeout)
            },
        )
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "Keep the existing broker call context explicit at the credential boundary"
    )]
    fn run_with(
        &self,
        cmd: Command,
        input: &[u8],
        remote: &str,
        cancel: &AtomicBool,
        timeout: Duration,
        mut perform: impl FnMut(
            Command,
            &[(String, String)],
            &AtomicBool,
            Duration,
        ) -> Reply<std::process::Output>,
    ) -> Reply<std::process::Output> {
        let url = self.remote(remote)?;
        let source = cmd.get_current_dir().ok_or(INVALID)?;
        let args = network_args(&cmd, remote)?;
        if !input.is_empty() {
            return Err(INVALID.into());
        }
        let temp = tempfile::Builder::new()
            .prefix("jde-git-transport-")
            .tempdir()
            .map_err(|_| FAILED)?;
        let transport = temp.path().join("transport.git");
        let mut output = if args[0] == "clone" {
            let destination = args.last().ok_or(INVALID)?;
            let mut network = Command::new("/usr/bin/git");
            network
                .current_dir(temp.path())
                .args([
                    "clone",
                    "--bare",
                    "--no-checkout",
                    "--no-recurse-submodules",
                    "--template=/dev/null",
                    "--",
                    remote,
                ])
                .arg(&transport);
            let mut result = perform(network, &self.config(&url), cancel, timeout)?;
            self.redact(&mut result);
            if !result.status.success() {
                return Ok(result);
            }
            // No credential is in this child's environment, command or config.
            let result = local_git(
                source,
                &[
                    "clone",
                    "--no-checkout",
                    "--no-recurse-submodules",
                    "--template=/dev/null",
                    "--",
                    transport.to_str().ok_or(INVALID)?,
                    destination,
                ],
                cancel,
            )?;
            if !result.status.success() {
                return Ok(result);
            }
            let target = source.join(destination);
            let result = local_git(&target, &["remote", "set-url", "origin", remote], cancel)?;
            if !result.status.success() {
                return Ok(result);
            }
            result
        } else {
            // --dissociate materializes borrowed objects and removes alternates;
            // local immutable object hardlinks avoid another full object copy.
            let seeded = local_git(
                temp.path(),
                &[
                    "clone",
                    "--mirror",
                    "--local",
                    "--dissociate",
                    "--template=/dev/null",
                    "--",
                    source.to_str().ok_or(INVALID)?,
                    transport.to_str().ok_or(INVALID)?,
                ],
                cancel,
            )?;
            if !seeded.status.success() {
                return Ok(seeded);
            }
            sanitize_transport(&transport, cancel)?;
            let mut network = Command::new("/usr/bin/git");
            network
                .current_dir(&transport)
                .arg("--git-dir")
                .arg(&transport)
                .args(&args);
            let mut result = perform(network, &self.config(&url), cancel, timeout)?;
            self.redact(&mut result);
            if result.status.success() && args[0] == "fetch" {
                integrate_fetch(source, &transport, &args, cancel)?;
            }
            result
        };
        self.redact(&mut output);
        Ok(output)
    }
}

fn network_args(cmd: &Command, remote: &str) -> Reply<Vec<String>> {
    if cmd.get_program() != "/usr/bin/git" || cmd.get_envs().next().is_some() {
        return Err(INVALID.into());
    }
    let args: Vec<String> = cmd
        .get_args()
        .map(|arg| arg.to_str().map(str::to_owned).ok_or(INVALID))
        .collect::<Result<_, _>>()?;
    let prefix = [
        "--no-pager",
        "--literal-pathspecs",
        "-c",
        "color.ui=false",
        "-c",
        "core.quotepath=false",
    ];
    if args.len() <= prefix.len()
        || !args
            .iter()
            .zip(prefix)
            .all(|(arg, expected)| arg == expected)
    {
        return Err(INVALID.into());
    }
    let args = args[prefix.len()..].to_vec();
    let separator = args.iter().position(|arg| arg == "--").ok_or(INVALID)?;
    if args.get(separator + 1).map(String::as_str) != Some(remote)
        || !matches!(args[0].as_str(), "clone" | "fetch" | "push")
        || args[1..separator].iter().any(|arg| {
            !matches!(arg.as_str(), "--no-checkout" | "--prune" | "--tags")
                && !arg.starts_with("--force-with-lease=refs/heads/")
        })
    {
        return Err(INVALID.into());
    }
    if args[0] == "clone" && args.len() != separator + 3 {
        return Err(INVALID.into());
    }
    Ok(args)
}

fn local_git(dir: &Path, args: &[&str], cancel: &AtomicBool) -> Reply<std::process::Output> {
    let mut cmd = Command::new("/usr/bin/git");
    cmd.current_dir(dir).args(args);
    process::run_git(cmd, &[], cancel, Duration::from_secs(120))
}

fn sanitize_transport(dir: &Path, cancel: &AtomicBool) -> Reply<()> {
    for path in [
        "commondir",
        "config.worktree",
        "objects/info/alternates",
        "objects/info/http-alternates",
    ] {
        if dir.join(path).exists() {
            return Err("git_transport_isolation_failed".into());
        }
    }
    let format = local_git(dir, &["rev-parse", "--show-object-format"], cancel)?;
    let config = match std::str::from_utf8(&format.stdout).unwrap_or("").trim() {
        "sha1" => "[core]\nrepositoryformatversion = 0\nbare = true\n",
        "sha256" => {
            "[core]\nrepositoryformatversion = 1\nbare = true\n[extensions]\nobjectformat = sha256\n"
        }
        _ => return Err("git_transport_isolation_failed".into()),
    };
    std::fs::write(dir.join("config"), config).map_err(|_| FAILED.into())
}

fn integrate_fetch(
    source: &Path,
    transport: &Path,
    args: &[String],
    cancel: &AtomicBool,
) -> Reply<()> {
    let separator = args.iter().position(|arg| arg == "--").ok_or(INVALID)?;
    let mut refs = Vec::new();
    for arg in &args[separator + 2..] {
        let (_, target) = arg.split_once(':').ok_or(INVALID)?;
        if !target.starts_with("refs/") {
            return Err(INVALID.into());
        }
        refs.push(format!("+{target}:{target}"));
    }
    if refs.is_empty() {
        return Err(INVALID.into());
    }
    let mut transfer = vec![
        "fetch",
        "--no-tags",
        "--no-recurse-submodules",
        "--no-write-fetch-head",
    ];
    if args[..separator].iter().any(|arg| arg == "--prune") {
        transfer.push("--prune");
    }
    transfer.extend(["--", transport.to_str().ok_or(INVALID)?]);
    transfer.extend(refs.iter().map(String::as_str));
    let output = local_git(source, &transfer, cancel)?;
    if !output.status.success() {
        return Err("git_local_integration_failed".into());
    }
    // Transport may have auto-followed newly advertised tags even without
    // --tags. Transfer them without force or prune: existing or concurrently
    // created local tags must never be replaced/deleted by this integration.
    let tags = local_git(
        source,
        &[
            "fetch",
            "--no-tags",
            "--no-recurse-submodules",
            "--no-write-fetch-head",
            "--",
            transport.to_str().ok_or(INVALID)?,
            "refs/tags/*:refs/tags/*",
        ],
        cancel,
    )?;
    if !tags.status.success() {
        return Err("git_local_integration_failed".into());
    }
    let head = local_git(transport, &["rev-parse", "--verify", "FETCH_HEAD"], cancel)?;
    let oid = std::str::from_utf8(&head.stdout).unwrap_or("").trim();
    if head.status.success()
        && matches!(oid.len(), 40 | 64)
        && oid.bytes().all(|b| b.is_ascii_hexdigit())
    {
        let output = local_git(
            source,
            &[
                "fetch",
                "--no-tags",
                "--no-recurse-submodules",
                "--",
                transport.to_str().ok_or(INVALID)?,
                oid,
            ],
            cancel,
        )?;
        if !output.status.success() {
            return Err("git_local_integration_failed".into());
        }
    }
    Ok(())
}

fn encode64(bytes: &[u8]) -> String {
    const DIGITS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut encoded = String::new();
    for part in bytes.chunks(3) {
        encoded.push(DIGITS[(part[0] >> 2) as usize] as char);
        encoded.push(
            DIGITS[(((part[0] & 3) << 4) | (part.get(1).copied().unwrap_or(0) >> 4)) as usize]
                as char,
        );
        encoded.push(if part.len() > 1 {
            DIGITS[(((part[1] & 15) << 2) | (part.get(2).copied().unwrap_or(0) >> 6)) as usize]
                as char
        } else {
            '='
        });
        encoded.push(if part.len() > 2 {
            DIGITS[(part[2] & 63) as usize] as char
        } else {
            '='
        });
    }
    encoded
}

fn replace_secret(bytes: &[u8], secret: &[u8]) -> Vec<u8> {
    if secret.is_empty() {
        return bytes.to_vec();
    }
    let mut output = Vec::new();
    let mut rest = bytes;
    while let Some(index) = rest.windows(secret.len()).position(|part| part == secret) {
        output.extend_from_slice(&rest[..index]);
        output.extend_from_slice(b"[redacted]");
        rest = &rest[index + secret.len()..];
    }
    output.extend_from_slice(rest);
    output
}

fn config_value(value: &str) -> Reply<String> {
    let mut out = String::new();
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\r' => out.push_str("\\r"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => return Err(INVALID.into()),
            c => out.push(c),
        }
    }
    Ok(out)
}

fn config(url: &Url, method: &str, body: &str, connection: Option<&Connection>) -> Reply<String> {
    if !matches!(
        method,
        "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "OPTIONS"
    ) || body.len() > TEXT_LIMIT
    {
        return Err(INVALID.into());
    }
    let mut config = format!(
        "url = \"{}\"\nrequest = \"{method}\"\n",
        config_value(url.as_str())?
    );
    if let Some(connection) = connection {
        if connection.origin != url.origin().ascii_serialization()
            || !valid_token(&connection.token)
        {
            return Err(DENIED.into());
        }
        config.push_str(&format!(
            "header = \"Authorization: Bearer {}\"\n",
            config_value(&connection.token)?
        ));
    }
    if !body.is_empty() {
        // data-raw treats an initial '@' as data. It cannot cause curl to read a local file.
        config.push_str(&format!("data-raw = \"{}\"\n", config_value(body)?));
    }
    Ok(config)
}

fn response(mut bytes: Vec<u8>, credential: Option<&Connection>) -> Reply<Value> {
    let index = bytes.iter().rposition(|b| *b == b'\n').ok_or(FAILED)?;
    let status: u16 = std::str::from_utf8(&bytes[index + 1..])
        .map_err(|_| FAILED)?
        .parse()
        .map_err(|_| FAILED)?;
    bytes.truncate(index);
    let body = String::from_utf8(bytes).map_err(|_| "invalid_utf8")?;
    if credential.is_some_and(|c| body.contains(&c.token)) {
        return Err(DENIED.into());
    }
    Ok(json!({ "status":status, "body":body }))
}

fn header_config(headers: &Value) -> Reply<String> {
    if headers.is_null() {
        return Ok(String::new());
    }
    let mut out = String::new();
    for (name, value) in headers.as_object().ok_or(INVALID)? {
        let value = value.as_str().ok_or(INVALID)?;
        if name.is_empty()
            || name.len() > 128
            || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || matches!(
                name.to_ascii_lowercase().as_str(),
                "host"
                    | "authorization"
                    | "proxy-authorization"
                    | "content-length"
                    | "transfer-encoding"
                    | "connection"
                    | "upgrade"
            )
            || value.contains(char::is_control)
            || value.len() > 8192
        {
            return Err(INVALID.into());
        }
        out.push_str(&format!("header = \"{name}: {}\"\n", config_value(value)?));
        if out.len() > 32 * 1024 {
            return Err(LIMIT.into());
        }
    }
    Ok(out)
}

#[allow(
    clippy::too_many_arguments,
    reason = "The broker validates the individual wire fields before accessing credentials"
)]
pub(super) fn http(
    root: &Path,
    module: &str,
    raw_url: &str,
    method: &str,
    body: &str,
    name: Option<&str>,
    headers: &Value,
    cancel: &AtomicBool,
) -> Reply<Value> {
    let url = https(raw_url)?;
    let connection = if let Some(name) = name {
        id(name)?;
        Some(
            vault::load(&service(root)?, module)?
                .remove(name)
                .ok_or(DENIED)?,
        )
    } else {
        None
    };
    check_cancel(cancel)?;
    let mut config = config(&url, method, body, connection.as_ref())?;
    config.push_str(&header_config(headers)?);
    // --disable must be the first flag, to inhibit ~/.curlrc. Do not follow redirects
    // or inherit ambient proxy credentials, certificate overrides, cookies or headers.
    let mut cmd = Command::new("/usr/bin/curl");
    cmd.current_dir("/").args([
        "--disable",
        "--silent",
        "--globoff",
        "--proto",
        "=https",
        "--connect-timeout",
        "5",
        "--max-time",
        "20",
        "--max-filesize",
        &TEXT_LIMIT.to_string(),
        "--write-out",
        "\n%{http_code}",
        "--config",
        "-",
    ]);
    let output = process::run(cmd, config.as_bytes(), cancel, Duration::from_secs(22))?;
    if !output.status.success() {
        return Err(FAILED.into());
    }
    response(output.stdout, connection.as_ref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "uses a disposable macOS Keychain entry with synthetic data"]
    fn disposable_profile_keychain_round_trip() {
        let root = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let name = service(root.path()).unwrap();
        let account = "test.ephemeral";
        assert!(vault::load(&name, account).unwrap().is_empty());
        struct Cleanup<'a>(&'a Path, &'a str);
        impl Drop for Cleanup<'_> {
            fn drop(&mut self) {
                let _ = purge_connections(self.0, self.1);
            }
        }
        let _cleanup = Cleanup(root.path(), account);
        let origin = "https://testing.invalid";
        set_connection(root.path(), account, "demo", origin, "synthetic-only").unwrap();
        let items = vault::load(&name, account).unwrap();
        assert_eq!(items["demo"].origin, origin);
        assert!(items["demo"].token == "synthetic-only");
        assert!(
            vault::load(&service(other.path()).unwrap(), account)
                .unwrap()
                .is_empty()
        );
        assert!(root.path().read_dir().unwrap().next().is_none());
        remove_connection(root.path(), account, "demo").unwrap();
        assert!(vault::load(&name, account).unwrap().is_empty());
        set_connection(
            root.path(),
            account,
            "demo",
            origin,
            "another-synthetic-value",
        )
        .unwrap();
        purge_connections(root.path(), account).unwrap();
        assert!(vault::load(&name, account).unwrap().is_empty());
    }

    #[test]
    fn credentials_are_bound_to_origin_and_redacted_from_replies() {
        let c = Connection {
            origin: "https://example.test".into(),
            token: "opaque-test-token".into(),
        };
        let allowed = https("https://example.test:443/api").unwrap();
        assert!(
            config(&allowed, "GET", "", Some(&c))
                .unwrap()
                .contains("Authorization: Bearer opaque-test-token")
        );
        for dest in ["https://example.test.other/", "https://example.test:444/"] {
            assert_eq!(
                config(&https(dest).unwrap(), "GET", "", Some(&c)).unwrap_err(),
                DENIED
            );
        }
        assert_eq!(
            response(b"echo opaque-test-token\n200".to_vec(), Some(&c)).unwrap_err(),
            DENIED
        );
        assert_eq!(
            response(b"one\ntwo\n202".to_vec(), Some(&c)).unwrap(),
            json!({"body":"one\ntwo","status":202})
        );
    }

    #[test]
    fn protected_request_headers_cannot_override_the_origin_or_credential() {
        for name in ["Host", "authorization", "Transfer-Encoding", "@path", "X:"] {
            assert!(header_config(&json!({(name):"value"})).is_err());
        }
        assert!(header_config(&json!({"X-Name":"value\nlocation=true"})).is_err());
        assert_eq!(
            header_config(&json!({"Content-Type":"application/json"}))
                .unwrap()
                .lines()
                .count(),
            1
        );
    }

    #[test]
    fn curl_config_rejects_url_credentials_and_never_treats_body_as_a_flag_or_filename() {
        for url in [
            "file:///tmp/private",
            "http://example.test",
            "https://u:p@example.test",
            "https://x/\nnext",
            "https://example.test#x",
        ] {
            assert!(https(url).is_err());
        }
        let url = https("https://example.test").unwrap();
        assert!(config(&url, "GET\nlocation", "", None).is_err());
        let request = config(&url, "POST", "@file\"\nlocation = true\r\n\\", None).unwrap();
        assert_eq!(request.lines().count(), 3);
        assert!(
            request
                .lines()
                .last()
                .unwrap()
                .starts_with("data-raw = \"@file")
        );
    }
}
