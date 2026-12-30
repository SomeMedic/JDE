# JDE modules and Rust SDK

JDE for macOS includes the module manager. JDE 0.1.10 offers Voyager, Apollo, Kepler, Hubble, Pioneer, Buran, Mission, Horizon and Cassini as separate downloads. A clean profile has no module sources, packages or running module processes. The sample and test probe live outside the editor workspace. No account or onboarding is required.

A JDE module is a separately distributed executable. A VS Code extension continues to use the extension host. JDE modules use the Rust SDK in `jde-module-sdk/src/lib.rs` and a versioned protocol. A module declares commands and settings that the workbench can show before the module runs. It can ask JDE for input, call an approved service or another module and present results without linking against GPUI.

## Updating existing modules

The packages in this source tree target `>=0.1.10, <0.3.0` on Apple silicon. Voyager 0.5.0 and the other eight modules at 0.2.0 add the first version of the link protocol. Published releases may offer older packages. Update each endpoint before using links. An older host can still open compatible packages without providing links. If a host update leaves a package incompatible, use **Find Update** to review a compatible signed version. Keep the existing profile and its data when the catalog is offline.

After upgrading the editor to a compatible version, open **Manage JDE Modules → Browse Catalog and Updates**. Review each module update and reopen its tab. Older modules may still show their original names inside the tab until you update them. Keep your existing profile and installations.

| Through 0.1.4 | Current name | Package version | Persistent module ID |
| --- | --- | --- | --- |
| Orbit | Voyager | 0.5.0 | `jde.orbit` |
| Relay | Apollo | 0.2.0 | `jde.relay` |
| Strata | Kepler | 0.2.0 | `jde.strata` |
| Nexus | Hubble | 0.2.0 | `jde.nexus` |

Profile storage, workspace permissions, pins and Keychain references use the persistent IDs. The editor follows a subscribed release catalog under its new filename only with the same publisher key. Removing a source still stops updates. Custom sources retain their own URLs. A package update can require fresh consent for access tied to the exact installed binary.

## Install Voyager

On Apple silicon, a release with a configured publisher key offers **Modules → Install Voyager**. Only this action adds the built-in source for a new profile. JDE fetches the signed metadata for its release first. Canceling the review leaves the source in place and the binary undownloaded. Review or remove sources through the manager. See [Voyager](../modules/orbit/README.md) for local packages, supported transports and the release procedure.

**Install and Open Voyager** combines the first installation and the request to open the editor. Project trust remains a separate decision. If the project is restricted, check the project path before accepting **Trust and Open Voyager**. Canceling at this point keeps the installed module and leaves the project restricted. Switching projects or profiles interrupts the pending launch. Selecting a running Voyager instance returns to its existing tab.

## Apollo Git Client

[Apollo](../modules/relay/README.md) is the optional Git client introduced in JDE 0.1.1. Its manifest requires host `>=0.1.10, <0.3.0`. **Modules → Install Apollo** follows the same signed-catalog, permission and project-trust review as Voyager. A canceled prompt never grants trust. Each module has its own tab and invocation, so opening Apollo does not replace Voyager's editor or message channel.

Apollo uses the existing index and working tree. Changes made in the terminal or built-in Git view remain visible to the module. Repository removal unregisters a folder without deleting its files. History rewriting and discard require an explicit review; cancellation cannot reverse a completed mutation. The signed package and catalog are attached to the matching JDE release; installation does not replace the existing VS Code Git extension.

## Hubble NoSQL Workspace

Choose **Modules → Install Hubble** in JDE 0.1.10 to add [Hubble 0.2.0](../modules/nexus/README.md) for MongoDB and Redis on Apple silicon. Its standalone Cargo workspace contains both database drivers. A Preview can embed a local signed catalog path through `JDE_PREVIEW_NEXUS_INDEX` at build time. Published builds use the release catalog. The package requests `interactive`, `outbound` and `secrets`. It has no project file access or local listener permission.

JDE 0.1.5 and Hubble 0.1.2 retain the native database tree in the primary sidebar. The module sends display rows and keeps the actions in the tab. Clicks carry the tab's current tree revision so a late click cannot act on a different collection. Older pairs retain the in-tab navigator.

Within the Hubble tab, a single session owns the driver, a cancellable operation and a single-use write review. Ordered arguments and results cross the webview bridge as JSON strings to preserve compound sort and index order. See [the test guide](../modules/nexus/VERIFICATION.md) for protocol, sandbox and UI checks.

## Kepler SQL Workspace

[Kepler](../modules/strata/README.md) is the optional SQL workspace introduced in JDE 0.1.2. It adds PostgreSQL, MySQL, MariaDB, SQLite, SQL Server and Oracle adapters, reviewed data edits, explicit transactions, table relationships and execution plans. It uses the same signed catalog, project trust and per-profile installation flow. Choose **Modules → Install Kepler** to review permissions and install Kepler 0.2.0 in the current profile.

Kepler requires the new `local_files` and `secrets` host capabilities. The native picker grants one existing SQLite file, one bounded certificate/key file or an explicitly selected Oracle client directory. Changing file grants requires a module restart because the process sandbox is fixed at launch. JDE saves the connection description and draft before that restart. Saved credentials use profile/publisher/module-scoped macOS Keychain entries and never enter ordinary JSON storage.

## Pioneer Remote Workspace

[Pioneer](../modules/pioneer/README.md) requires JDE 0.1.10 or later in the 0.1 or 0.2 series and its own signed catalog. Open **Modules → Install Pioneer** in a build with a published catalog or a configured Preview. The tab owns one SSH session. Its native navigator shows connection groups, host status, remote bookmarks and favorite commands in the primary sidebar. A stale row revision cannot execute actions against a different server.

The SSH transport, SFTP client and vendored terminal run in Pioneer. The host brokers local files and optional Keychain storage. The host never restores a shell or tunnel by replaying commands at startup. See [Pioneer verification](../modules/pioneer/VERIFICATION.md) for local and loopback checks.

## Buran Container Workspace

[Buran](../modules/buran/README.md) requires a signed catalog and JDE 0.1.10 or later in the 0.1 or 0.2 series on Apple silicon. Open a trusted project, choose **Modules → Install Buran** and review the **Containers** grant. Select a running local engine or start the dedicated Colima profile with Docker CLI, Compose and Buildx installed. Buran never switches the global Docker context.

The native navigator and interactive tab share the selected engine, project and service. Use **Overview**, **Containers** and **Dependencies** for status, logs, interactive shells, inspection and statistics. Opening a port launches the requested local URL only after a user action. Changing engines disconnects the shell. VM management is restricted to `jde-buran`. Share the current project explicitly at startup for Compose bind mounts. See [Buran verification](../modules/buran/VERIFICATION.md).

## Mission task tracker

[Mission 0.2.0](../modules/mission/README.md) requires JDE 0.1.10 or later in the 0.1 or 0.2 series on Apple silicon. Choose **Modules → Install Mission** to download the signed package from the matching JDE release. Review the interactive tab, project read and Git permissions. Grant trust only for a project whose code you trust. The workbench continues to the task tab after approval.

Mission uses the native navigator for project tasks and a single tab for Overview, Board, List and Focus. It works offline. The local Git broker can create a branch at HEAD without switching branches or requiring Apollo. Opening a file uses the editor’s project path checks.

The Rust SDK adds `Context::workspace_load` and `Context::workspace_save` in `native/crates/jde-module-sdk/src/runtime/workspace.rs`. These require a trusted local project with either `read_project` or `read_documents`. The host binds one nonsecret JSON document to the profile, module ID, publisher and canonical project directory. First load returns revision 0 with a null value. Pass the last read revision when saving. Treat a conflict as a request to reload and reconcile. No automatic last-writer-wins retry is safe. The SDK chunks up to 8 MiB of compact JSON and the host publishes only a complete, validated document.

## Cassini document viewer

[Cassini](../modules/cassini/README.md) requires JDE 0.1.10 or later in the 0.1 or 0.2 series. Open a trusted folder and choose **Modules → Install Cassini**. Cassini requests `interactive` and `read_documents`. It receives document bytes from the first trusted local project folder. The native panel supplies the Files switch, navigation, page previews and editor groups.

JDE routes an explicit Explorer open through `native/crates/app/src/workbench/jde_modules/cassini_explorer.rs` (`Workbench::try_open_cassini_document`) when the signed built-in module is enabled. Existing text editors and explicit file associations retain priority. Files outside the project and remote providers keep the normal resolver. The module command also opens a project library. See [verification](../modules/cassini/VERIFICATION.md) for packaging, offline tests and the release checklist.

## Horizon browser

[Horizon](../modules/horizon/README.md) requires JDE 0.1.10 or later in the 0.1 or 0.2 series on macOS. In a trusted local project, open **Modules → Install Horizon**. Review the signed publisher, interactive view, outbound network and project read permissions. The browser uses the shared sidebar for tabs, the library, local servers and the element tree. The editor can split to show code and a web page together.

The Rust module stores a revisioned library through the workspace broker. WebKit keeps site data separately. Clear website data in Horizon to sign out of sites in this project. A local development server must already be running. Choosing a suggestion opens the address without executing a package script.

Only a built-in module matching the pinned publisher can use the native browser integration. See [WebKit guest views](webviews.md#horizon-guest-views) and the [package and install checks](../modules/horizon/VERIFICATION.md).

## Work across modules in macOS Preview

These shortcuts require the Preview build and matching versions of the optional tools in the same profile. Install and enable each tool in Panorama. Start in a trusted project. Opening a link focuses the destination tab or starts the installed module. It never grants access or installs another tool.

| Start here | What happens next |
| --- | --- |
| Mission → task → Create branch | Review or edit the proposed branch in Apollo. Confirm creation in the project repository. Mission then offers to link the branch to the original task. |
| Buran → running container → published TCP port | Pick Kepler for PostgreSQL, MySQL, MariaDB, SQL Server or Oracle. Pick Hubble for MongoDB or Redis. Review the connection draft with the host port, enter credentials in the destination and connect when ready. |
| Buran → published web port → Horizon | Open the service on the local loopback address. Only ports bound to IPv4 loopback or all IPv4 interfaces are offered. |
| Horizon → Inspector → Network → request → Voyager | Check the HTTP method and open an editable draft. The inspector sees resource timings, so the method starts at GET. The draft uses the origin and path. Query strings, fragments, credentials, headers, cookies and bodies stay out of the transfer. Nothing is sent until you choose Send. |
| Pioneer → connected server → Docker in Buran | Approve sharing for this SSH session. Inspect containers, read recent logs and confirm start, stop, restart, pause or resume operations. The remote host needs the Docker CLI and access to the default Unix socket. Close either module, disconnect or revoke sharing to end access. |
| Any other tool → Link to Mission task | Choose a task in Mission. Reopen or unlink the resource from its details. Unlinking preserves the original resource. |

Task links cover Apollo branches and commits, Voyager saved requests, Kepler and Hubble connections, Hubble saved queries, Pioneer servers, Buran local containers, Horizon bookmarks and Cassini document pages. They store a resource reference and a display label. Use names appropriate for the task board. Reopening a saved resource does not run queries, submit requests, sign in to a server or change branches. If a resource has been removed or replaced, unlink it and attach the current one.

The workbench checks the publisher and both module sessions, restricts each direction to specific data and expires a pending launch after 30 seconds. The SSH session and keys stay in Pioneer. The bridge in `native/crates/app/src/workbench/jde_modules/links/mod.rs` (`Workbench::route_link`) is limited to these built-in panels. Third-party commands continue to use the SDK permission checks described below.

## Browse modules in Panorama

Click **Modules** in the activity bar or focus its icon and press Enter. The catalog opens in a single editor tab. Click the icon again to return to the same tab. Right-click the icon for the compact menu, including other modules installed in the current profile.

Hover over a card to bring its scene into the banner. Use the arrows to browse, or search for a name or technology in English or Russian. **Installed** and **Available** use the active profile. Select a card or **Details** to see a short demonstration. **Replay** repeats it and Escape closes it. The demos use illustrations and example data, so exploring a module requires no installation, project trust or network connection.

**Install** starts the usual package review. **Open** starts an enabled module. In its details, use **Pin** to keep it on the activity bar. Use the gear beside the search field for sources, permissions, updates and other management actions.

## Use the manager

1. Open **Manage JDE Modules** from the Command Palette, the gear in Panorama or the modules action in the Extensions header. The Russian command is **Управление модулями JDE**. This works independently of the extension marketplace.
2. Select **Add a Module Source**. Supply an absolute local path to a catalog JSON file or an HTTPS URL and the publisher's 64-character hexadecimal Ed25519 public key. Verify the key through a separate trusted channel. Adding a source records a pin for this profile.
3. Select **Browse Catalog and Updates** to fetch metadata. Open an entry to review identity, version, package size, dependencies and access. Cancel to leave the existing installation alone. Install only software from publishers you trust.
4. Open an installed entry to run a command or change its settings. Commands also appear under their localized titles in the palette. Suggested shortcuts have lower priority than existing JDE shortcuts and user overrides. Use **Cancel Module Operation** to stop a job.
5. Update or roll back from the manager. New access requires approval on both paths. Disabling a module removes its commands, shortcuts and result views. Uninstalling offers to keep local data or purge it. Removing a catalog source stops discovery from that source and leaves installed packages intact.

Profiles keep independent source pins, packages, settings and storage. The manager uses the active profile's `modules` directory. For the default profile this is normally `~/.jde/User/modules`. Pass the exact directory to the CLI. Reopen Manage JDE Modules after changes from another window or the CLI. Project configuration cannot install a module or approve access.

## Build a first module

Use Rust 2024 and the toolchain pinned by this checkout. Run these commands from the repository root on a Mac. They create an isolated profile, package, key and source tree in a private temporary directory. If you already set `CARGO_TARGET_DIR`, point `cli` to that directory's `debug/jde-module`.

```sh
(cd native && cargo build --locked -p jde-modules --bin jde-module)
cli="$PWD/native/target/debug/jde-module"
demo="$(mktemp -d)"
profile="$demo/profile/modules"
"$cli" init demo.hello "$demo/hello" "$PWD/native/crates/jde-module-sdk"
cargo build --manifest-path "$demo/hello/Cargo.toml" --target-dir "$demo/build"
key="$("$cli" keygen "$demo/publisher.key")"
"$cli" pack "$demo/hello/module.json" "$demo/build/debug/jde-module-example" \
    "$demo/publisher.key" "$demo/hello.jdemod"
"$cli" --root "$profile" source add "$demo/hello.jdemod.json" "$key"
"$cli" --root "$profile" catalog
"$cli" --root "$profile" install demo.hello 0.1.0
"$cli" --root "$profile" invoke demo.hello hello
"$cli" --root "$profile" invoke demo.hello hello --ru
```

The two commands return `"Hello from JDE!"` and `"Привет от JDE!"`. To try the same artifact in the workbench, add the generated `hello.jdemod.json` and the printed public key to a test profile. Keep the private key out of source control and away from catalog hosting. A real publisher should maintain its signing identity separately from disposable test keys.

```sh
"$cli" --root "$profile" disable demo.hello
"$cli" --root "$profile" enable demo.hello
"$cli" --root "$profile" remove demo.hello --purge
"$cli" --root "$profile" source remove "$demo/hello.jdemod.json"
```

The temporary directory still contains your sources and private key. Remove it once you are done. The README statistics module in `port/tools/jde-modules/example/src/main.rs::main` demonstrates typed settings, progress, reading a project document, persistent state and localized results. Its [manifest](../port/tools/jde-modules/example/module.json) targets Apple silicon. The companion probe is for automated testing only.

## Write commands

Call `serve` once from `main`. The SDK reads the handshake, supplies a `Context` and an `Invocation` and writes the result. Reserve stdin and stdout for the transport. Keep user data and secrets out of diagnostics. JDE discards child stderr.

```rust
use jde_module_sdk::{json, serve};

fn main() -> std::io::Result<()> {
    serve(|ctx, task| {
        if task.command != "hello" {
            return Err("unknown_command".into());
        }
        let ru = task.is_russian();
        let Some(name) = ctx.prompt(if ru { "Ваше имя" } else { "Your name" })? else {
            return Ok(json!(null));
        };
        ctx.check_cancelled()?;
        let greeting = if ru { "Привет" } else { "Hello" };
        Ok(json!(format!("{greeting}, {name}!")))
    })
}
```

The example can replace the starter's main function. To exercise prompts without a window, pass `--answers '["Ada"]'` to `invoke`. The CLI dismisses unanswered prompts. Treat both answers and `--args` JSON as untrusted input. Never pass credentials through either option.

### Manifest

`jde-module-sdk/src/manifest.rs::Manifest` validates the declarations and rejects unknown fields. All IDs are lowercase ASCII letters, digits, dots, underscores or hyphens, at most 80 bytes, with alphanumeric endpoints and no consecutive dots. Choose a stable, publisher-qualified module ID.

| Field | Contract |
| --- | --- |
| `id`, `version`, `protocol` | Stable module ID, semantic version and integer protocol version, currently `1`. Bump the package version for each update. |
| `jde`, `os`, `arch` | Semver requirement and exact Rust target OS and architecture names. The default `*` includes prereleases. Explicit requirements must opt into the desired beta. |
| `name`, `description` | Objects with `en` and `ru` plain text. Both are required. |
| `requires` | Names of external tools or services that the user provisions separately. These entries never install or authorize software. |
| `permissions` | Requested host capabilities listed below. The package needs approval for every new capability. |
| `commands` | Each command has a unique `id`, bilingual `title`, optional `shortcut` such as `cmd+alt+shift+r` and optional `surface`. JDE registers `jde.module.<module>:<command>`. |
| `settings` | Each setting has an `id`, bilingual `title` and a string, number or boolean `default`. Changing a setting to JSON `null` through the CLI resets it. Unknown or incompatible overrides stay out of the invocation. |

### API and interaction

| SDK operation | Behavior |
| --- | --- |
| `task.command`, `task.args`, `task.setting::<T>(id)` | Handle a declared command, decode JSON arguments and read effective settings for this invocation. |
| `task.is_russian()`, `ctx.allows(permission)` | Choose the display language and inspect the negotiated grants. The host checks access on each operation. |
| `ctx.progress(percent, message)`, `ctx.check_cancelled()` | Report 0–100 percent and check for cancellation during long computations. |
| `ctx.prompt(label)`, `ctx.choose(label, items)` | Request non-secret text or a searchable choice. Dismissal returns `None`. A choice is one of the original strings. Up to 100 unique choices and eight prompts per call chain. |
| `ctx.load(key)`, `ctx.store(key, value)` | Store JSON in the module's private profile namespace. Missing keys return null. Total storage is bounded to 512 KiB. Use a schema version when changing your data format. |
| `ctx.workspace_load()`, `ctx.workspace_save(revision, value)` | Read and atomically replace a project-specific JSON document of up to 8 MiB. Requires a trusted local folder with either `read_project` or `read_documents`. A stale revision fails with `conflict`. |
| `ctx.available(module, command)`, `ctx.invoke(module, command, args)` | Discover and invoke another module through the host. A nested result goes to the caller. |
| `ctx.open_view(html)`, `ctx.post_message(value)` | Open one isolated editor and exchange JSON objects for the lifetime of the tab. |
| `ctx.secret_get(key)`, `ctx.secret_store(key, value)`, `ctx.secret_delete(key)` | Access only the active module and publisher's Keychain namespace in this profile. Values are bounded; credentials never pass through a text prompt. |
| `ctx.file_grants()`, `ctx.read_granted_file(key)` | List approved exact file grants and read a selected bounded UTF-8 PEM file. SQLite grants authorize direct sandboxed driver access; they do not authorize a text read. |
| `ctx.job_start(request)`, `ctx.job_poll(id)`, `ctx.job_cancel(id)` | Run one authorized Git, container or HTTPS operation on an invocation-owned worker while the interactive channel continues handling drafts and cancellation. |

The `message` surface uses notifications for short results. `panel` and `tab` use the Output panel and a read-only editor respectively. Text renders directly and structured JSON renders as text. Each command replaces its previous snapshot in memory. Long messages open a tab. For an interactive tab, call `ctx.open_view` in a top-level invocation with the interactive permission. Use the returned receiver for incoming messages. A nested call cannot open a view. There are no persistent module daemons.

### Interactive editor

See `modules/orbit/src/main.rs::template` and `modules/orbit/ui/app.js` for the two sides. Embed resources in the executable. Start the UTF-8 document with `<!DOCTYPE html><html><head><!--CSP-->` and give trusted inline scripts the attribute `nonce="JDE_NONCE"`. JDE supplies the Content Security Policy and a fresh nonce. The template is limited to 800 KiB. Use the host bridge for JSON messages. Install the message listener before announcing readiness.

```js
const host = acquireVsCodeApi();
window.addEventListener('message', ({ data }) => {
    if (data.kind === 'status') document.querySelector('output').textContent = data.body;
});
host.postMessage({ action: 'ready' });
```

JDE reserves `copy`, `export`, `connect` and `disconnect` actions for host-controlled clipboard, file and credential interactions. Apollo additionally uses `relay_open_file`, `relay_open_external` and `relay_open_project` for validated native handoffs. Use your own actions for other messages. Render data as text. Never interpret response content as HTML or commands. Images can use offline `data:` or `blob:` URLs; the policy does not allow network connections or remote images. The tab keeps its context when hidden. On close, profile switch or trust loss, release resources and exit. The CLI has no interactive tab surface.

Interactive invocations use recoverable per-second request limits instead of a lifetime call allowance. A busy worker rejects another operation rather than blocking the channel. Job identifiers belong to one invocation; closing it cancels its worker. Polling, posting view messages and saving a bounded draft do not consume privileged-operation slots. Noninteractive and delegated calls retain their bounded call-chain budget. The host checks complete serialized reply size, including JSON escaping, before sending it; oversized results return `limit_exceeded` without terminating the editor.

### Access and trust

The broker in `jde-modules/src/broker.rs::handle` uses the first workspace folder if it is local. In restricted mode or without a local root, commands can use their own storage and UI but have no file, HTTPS, tool or credential access. A module requesting direct outbound or listening sockets cannot start in a restricted workspace. CLI runs require both `--project DIR` and `--trusted` for those operations. Use a disposable project for testing.

| Permission | Host operation and limits |
| --- | --- |
| `project_upload` | `ctx.project_io("list", args)` lists eligible entries under a trusted project. `read` takes a relative path and offset and returns at most 64 KiB as Base64 along with size and EOF. Read one file at a time, starting at zero. A new read at zero replaces the cursor. A changed file or discontinuous offset returns `conflict`. |
| `project_download` | `ctx.project_io("mkdir", args)` creates one directory. `write` stages sequential Base64 chunks until `last` publishes a new file. `cancel` drops the pending write. Existing files are never replaced. |
| `read_documents` | `ctx.project_io("list", args)` lists permitted directories and PDF, DOC, DOCX or ODT files. `ctx.project_io("read", args)` reads these files by relative path and byte offset, up to 64 KiB per request and 64 MiB per file. This permission also allows per-project module state. |
| `read_project` | `ctx.read(relative_path)` returns UTF-8 text and its SHA-256 digest. The file is the on-disk version. Unsaved editor text is outside this API. |
| `write_project` | `ctx.write(relative_path, text, expected)` creates a file with `None` or compares a digest from a read with `Some(digest)`. On `conflict`, show the user the difference or read again. Never retry a write blindly. |
| `interactive` | A trusted, offline tab with the module's own script and an isolated event channel. |
| `outbound` | Native network clients can initiate IP connections, including to local services. Unix sockets require a separate exact path grant. |
| `loopback_listener` | Allow a local listener for incoming requests. Voyager binds its webhook and mock server to IPv4 loopback. |
| `network` | `ctx.http(url, method, body, connection)` supports HTTPS GET, POST, PUT, PATCH, DELETE and OPTIONS. The host uses the system curl without redirects or ambient configuration. Granting this capability allows outbound requests to HTTPS hosts. |
| `connections` | In addition to `network`, authorize a named bearer credential for one HTTPS origin. The host retrieves the token from macOS Keychain. Use a narrowly scoped token and trust the destination service. |
| `local_files` | Native user-approved exact files. SQLite write access includes only the approved database and its fixed journal/WAL/SHM sidecars. Grants are bound to profile, module, publisher and file identity. |
| `secrets` | Host-brokered Keychain access in the active profile/publisher/module namespace. Ordinary storage and browser state do not receive saved values. |
| `run_process` | `ctx.run(program, args)` needs a separate approval for an exact executable, digest and argument vector. JDE clears the inherited environment. The approved program runs with the user's OS rights in the project directory. Verify tools and project-controlled configuration carefully. |
| `invoke_module` | The target must be enabled and its required permissions a subset of the caller's. Delegation to modules that use connections or approved tools is blocked. |
| `containers` | Named Docker, Compose, Buildx and dedicated Colima operations on a selected local engine. Requires project trust. Includes running code in containers, publishing ports and images, reading logs, using mounts and modifying or removing engine resources. Terminal handles belong to one invocation. The host chooses the executable and local socket. |
| `git` | Fixed, validated repository operations in the trusted project. The broker owns arguments, bounds output and serializes mutations per repository. This grant includes configured Git hooks, filters, signing tools and ordinary remote authentication; it is broader than reading a diff. It never accepts a shell command or unrestricted argument vector. |

Use `jde-module --root DIR allow-tool ID PROGRAM EXE [ARG...]` to approve a specific tool. Revoke with `revoke-tool ID PROGRAM`. For a connection, pipe a token from a trusted secret source to `jde-module --root DIR connect ID NAME HTTPS_ORIGIN`. Use `disconnect ID NAME` to revoke it. Use `allow-mcp` and `revoke-mcp` for stdio servers, and `allow-socket` and `revoke-socket` for local Unix sockets. A tool grant does not authorize an MCP conversation. Voyager can also request a Keychain connection through the editor. Do not put secrets in settings, command arguments, the storage API or prompt text. Canceling a command cannot undo work already performed by a remote service or an external tool.

### Call another module

The test probe in `port/tools/jde-modules/example/src/bin/jde-module-probe.rs::main` shows how a caller with `read_project` and `invoke_module` can reuse the command from `sample.readme`.

```rust
if ctx.available("sample.readme", "summary")? {
    return ctx.invoke("sample.readme", "summary", jde_module_sdk::Value::Null);
}
Ok(jde_module_sdk::json!("unavailable"))
```

A missing peer stays uninstalled. Treat availability as a hint and handle errors from the invocation itself. Use a fallback that is safe after a partial failure. Never repeat a request that may already have changed external state. Version your own JSON arguments and results when publishing an integration.

## Linked tabs and workspace recovery

The native host checks the installed module ID, publisher, version and active job. A page binds its receiver and advertises protocol version 1. The host waits up to 30 seconds for a pending handoff. Closing the tab or changing projects invalidates pending requests. Opening a database or HTTP draft does not execute it. Check the target and complete missing fields before sending a request.

A project move or publisher change may leave a previous workspace in the same profile. Mission, Horizon and Cassini can recover saved workspace data. Review the source and destination first. The host never grants new permissions or copies credentials as part of this operation. Import into an empty destination only. The original workspace remains intact.

For explicit recovery, set `ROOT` to this profile's modules directory and `PROJECT` to the trusted destination folder. Inspect the sources, export the one you recognize and review its metadata. Use its confirmation value only if you intend to import that version into this destination. Keep the export private.

```sh
jde-module --root "$ROOT" workspace-list jde.mission --project "$PROJECT" --trusted
jde-module --root "$ROOT" workspace-export jde.mission "$SOURCE" --project "$PROJECT" --trusted
jde-module --root "$ROOT" workspace-import jde.mission --project "$PROJECT" --trusted --confirm "$CONFIRMATION"
```

Check the returned revision and link counts. An unavailable link may need its target module, a new document revision or a new connection. Confirm the new target in the relevant module before using it.

## Packages and isolation

`jde-modules/src/catalog.rs::sign_entry` signs the original metadata payload. A catalog contains an `entries` array of signed payloads under a single pinned publisher key. To serve several versions, combine their entries and keep each referenced package beside the JSON under its original filename. Use a new filename for each version. The host accepts up to 16 sources, 256 entries per catalog and 1 MiB per index. Both the CLI and the workbench filter out incompatible targets, JDE versions and protocol revisions before download. A broken source cannot supply partially verified entries.

`jde-modules/src/package.rs::pack` writes `JDEMOD01`, a big-endian manifest length, the SHA-256 executable digest, the JSON manifest, an Ed25519 signature over the preceding bytes and one executable. The package is limited to 128 MiB. There are no install scripts. The manager checks the signed entry, exact size, package digest, publisher, platform, protocol and compatibility. The staged executable is checked again before switching generations in `jde-modules/src/package/store.rs::Store`. The previous generation remains available for rollback. Existing module data belongs to the pinned identity until purged. Rollback switches code and declarations. It cannot reverse changes to user data or external systems.

`jde-modules/src/runtime.rs::Session` starts the verified executable through macOS `sandbox-exec` with a restrictive policy. An unsupported launcher or policy fails closed. This depends on a [deprecated macOS utility](https://keith.github.io/xcode-man-pages/sandbox-exec.1.html) and an OS-provided loader profile. Revalidate each macOS release before distribution. A signature identifies the publisher. Review the publisher, the code and the grants before running native software. This launcher has no Windows implementation.

The SDK and host exchange newline-delimited JSON over private pipes. `jde-module-sdk/src/protocol.rs::HostFrame` sends `hello` with the protocol and capabilities. `ModuleFrame` answers `ready`. The host sends `invoke` with command, arguments, settings and locale. A child can emit progress or make numbered calls starting at one. Each call receives a reply. A final `done` and clean exit finish the command. The manager rejects malformed or oversized frames, cycles and privilege escalation. No command is automatically replayed.

Each frame is limited to 1 MiB. File and HTTP text have a 128 KiB budget, as does combined tool output. A chain can use up to eight processes at a time and 512 broker calls. Interactive message delivery and tab-local load and store operations do not consume that budget. The initial handshake has five seconds. A command has five minutes to finish or open its interactive tab. Once open, a tab remains available until it closes or its invocation is canceled. The handshake and command deadlines still apply to new invocations. After cancellation the host allows 250 ms for exit before killing a stuck process. One foreground job runs per window and a module has one invocation lease per profile across windows and the CLI. Changes to workspace trust or profile cancel active invocations.

## Check a change

Run from the repository root on macOS with the editor's normal build prerequisites. The integration checks generate disposable signing keys and profiles. They do not use production credentials or a hosted catalog.

```sh
export CARGO_TARGET_DIR="$PWD/native/target"
port/tools/cargo-test -p jde-module-sdk
port/tools/cargo-test -p jde-modules
(cd native && cargo build --locked -p jde-modules --bin jde-module)
cargo build --locked --manifest-path port/tools/jde-modules/example/Cargo.toml --bins
python3 -B port/tools/jde-modules/check.py --cli "$CARGO_TARGET_DIR/debug/jde-module" --example "$CARGO_TARGET_DIR/debug/jde-readme"
export JDE_MODULE_TEST_PROBE="$CARGO_TARGET_DIR/debug/jde-module-probe"
(cd native && cargo test --locked -p app --features gpui_platform/runtime_shaders -- --include-ignored --test-threads=1 jde_module)
```

The CLI check includes profile isolation, consent, both languages, prompts, peer calls, cancellation, disabled peers, crash recovery, package corruption, update permissions, conflicts, rollback and data retention. The GPUI probe approves a signed package, starts it through a shortcut and checks a dirty editor and test terminal across a crash. For an optional live HTTPS test, pass `--live-https` to the Python check. It requests the public example.com page without credentials. For an optional macOS Keychain round trip, run `cargo test --locked -p jde-modules --lib -- disposable_profile_keychain_round_trip --ignored` from the native workspace. It uses a synthetic value under a fresh profile and deletes the entry. Test each production service and its authorization separately before distribution.
