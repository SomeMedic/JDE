# JDE changelog

## 0.2.0 · build 17

JDE 0.2.0 brings first-run setup, a visual catalog and links between all nine optional modules to the stable channel.

- **Set up your editor.** Choose a language and theme, adjust the editor, then pick extensions and modules. Review the selection before installing anything, or skip setup and start with the editor alone.
- **Explore [Panorama](https://github.com/SomeMedic/JDE/blob/v0.2.0/docs/modules.md#browse-modules-in-panorama).** Open Modules to search and preview tools offline. Right-click the same icon for the compact menu.
- **[Work across tabs](https://github.com/SomeMedic/JDE/blob/v0.2.0/docs/modules.md#work-across-modules).** Create a Git branch from a Mission task, open a container port in the browser or a database client, or turn a network request into an editable API draft. Attach a page in Cassini to a task so you can return to the exact passage.

### Upgrading from 0.1.x

Back up `~/.jde` before replacing the app. Keep your profile and [update installed modules](https://github.com/SomeMedic/JDE/blob/v0.2.0/docs/modules.md#updating-existing-modules) through **Manage JDE Modules → Browse Catalog and Updates**. If an older package cannot start, choose **Find Update**. Reopen the tabs once both ends of a link are up to date.

This release provides Voyager 0.5.0 and Apollo, Kepler, Hubble, Pioneer, Buran, Mission, Horizon and Cassini 0.2.0 as separate downloads. Each module still requires your approval.

### Download

[Get JDE 0.2.0](https://github.com/SomeMedic/JDE/releases/download/v0.2.0/JDE-0.2.0-macos-arm64.dmg) · [SHA-256](https://github.com/SomeMedic/JDE/releases/download/v0.2.0/JDE-0.2.0-macos-arm64.dmg.sha256) · [Installation and recovery](https://github.com/SomeMedic/JDE/blob/v0.2.0/docs/JDE-beta.md#installation)

The disk image requires macOS 13 or later on Apple silicon. The app is ad hoc signed and lacks Apple notarization. Updates are manual.

## 0.1.10 · build 16

**[Cassini 0.1.0](https://github.com/SomeMedic/JDE/blob/v0.1.10/modules/cassini/README.md)** brings a read-only document viewer to JDE on Apple silicon. In a trusted local project, choose **Modules → Install Cassini** and review the permission to read PDF, DOC, DOCX and ODT files up to 64 MiB each.

Read a document beside your code, switch to a two-page spread or jump to a page from the sidebar. Search the text, add bookmarks and resume reading when you return to the project. Cassini processes documents locally. Office previews may differ from the original layout.

Back up `~/.jde` before replacing JDE. The app uses ad hoc signing and lacks Apple notarization.

## 0.1.9 · build 15

**[Horizon 0.1.0](https://github.com/SomeMedic/JDE/blob/v0.1.9/modules/horizon/README.md)** adds an optional WebKit browser for Apple silicon Macs. Choose **Modules → Install Horizon** in a trusted project. Open a site in Panorama or move it beside the editor to check your changes as you work.

Press **⌥⌘I** to compare desktop and phone layouts, inspect elements and styles, and check console messages, request timings and storage keys. For local sites, jump to the matching project file when the page provides a source path.

Tabs, bookmarks and browsing history stay separate for each project and profile. On macOS 14 and later, WebKit also keeps website data between sessions. On macOS 13, website data is temporary.

Back up `~/.jde` before replacing JDE. The app uses ad hoc signing and lacks Apple notarization.

## 0.1.8 · build 14

**Mission 0.1.0** adds an optional offline task tracker for Apple silicon Macs. Open a trusted folder and choose **Modules → Install Mission**. Plan a sprint, drag tasks across the board, save a filtered list or open Focus to work alongside a linked source file. Creating a branch leaves your current checkout in place.

Import issues from a Linear CSV export or start from an empty board. Tasks stay in your local JDE profile, with a separate board for each project folder and publisher. Export a JSON backup before moving a project or switching from Preview to the release profile.

Back up `~/.jde` before replacing JDE. The app uses ad hoc signing and lacks Apple notarization.

## 0.1.7 · build 13

**Buran 0.1.0** adds an optional container workspace for Apple silicon Macs. Choose **Modules → Install Buran** to work with Compose projects, images, volumes, networks and Buildx. Use the native sidebar to select services and switch between the overview, container list and dependency map. Logs, terminal sessions, inspection and statistics follow the selection.

Use a running local Docker engine or start the dedicated `jde-buran` VM with [Colima and the Docker command line tools](https://github.com/SomeMedic/JDE/blob/v0.1.7/modules/buran/README.md#start-with-a-project). These tools install separately. Grant container access only to trusted code. File sharing is opt-in and switching engines keeps their data separate.

Back up `~/.jde` before replacing JDE. The app uses ad hoc signing and lacks Apple notarization.

## 0.1.6 · build 12

**Pioneer 0.1.0** adds an optional remote workspace for Apple silicon Macs. Choose **Modules → Install Pioneer**, review its permissions and verify the SSH host fingerprint before connecting. Use the native sidebar to switch servers, open project terminals, edit files over SFTP and forward local ports. The module downloads separately.

Project uploads and new downloads have separate grants. Existing modules keep their current file permissions. A lost SSH connection leaves an unsaved remote draft in the open tab. Reconnect to the same server before closing JDE.

Back up `~/.jde` before replacing JDE. The app uses ad hoc signing and lacks Apple notarization.

## 0.1.5 · build 11

JDE gives its four optional modules new names and matching icons in English and Russian. **Voyager** (formerly Orbit) handles APIs, **Apollo** (Relay) handles Git, **Kepler** (Strata) handles SQL and **Hubble** (Nexus) handles MongoDB and Redis.

After upgrading JDE, use **Manage JDE Modules → Browse Catalog and Updates**. Review Voyager 0.4.1, Apollo 0.1.1, Kepler 0.1.1 and Hubble 0.1.2, then reopen the updated modules. Existing installations keep their module IDs, profile storage and publisher pins. No reinstall is required.

The standalone API collection runner is now `voyager-run-macos-arm64`. Older releases retain their original filenames. The `orbit-run` Cargo target remains available to local scripts.

Back up `~/.jde` before replacing JDE. The Apple silicon build uses an ad hoc signature and lacks Developer ID signing and Apple notarization.

## 0.1.4 · build 10

JDE 0.1.4 and [Nexus 0.1.1](https://github.com/SomeMedic/JDE/blob/v0.1.4/modules/nexus/README.md) bring the MongoDB and Redis navigator into JDE’s primary sidebar on Apple silicon Macs.

- Switch between **Files** and **Nexus** above the sidebar. Open Search or Source Control without closing your query or losing the selected collection.
- Drag the standard sidebar divider to resize the tree. The header aligns with the editor tabs, and the selection fills the row.
- Browse large branches in pages of up to 120 entries. Each branch keeps its own page.

### Install or update

Back up `~/.jde`, quit JDE and verify the disk image with `JDE-0.1.4-macos-arm64.dmg.sha256`. Follow the [installation guide](https://github.com/SomeMedic/JDE/blob/v0.1.4/docs/JDE-beta.md) to replace the app. Updates are manual. This build uses an ad hoc signature and lacks Developer ID signing and Apple notarization. macOS may block the first launch.

**Already using Nexus?** After updating JDE, choose **Manage JDE Modules → Browse Catalog and Updates**, update Nexus to 0.1.1 and reopen it. For a first installation, choose **Modules → Install Nexus**. The new sidebar requires both updates. Older combinations keep the navigator inside the tab.

Orbit 0.4.0, Relay 0.1.0, Strata 0.1.0 and Nexus 0.1.1 are separate signed downloads. Nexus requests the same permissions as before.

## 0.1.3 · build 9

JDE 0.1.3 adds [Nexus 0.1.0](https://github.com/SomeMedic/JDE/blob/v0.1.3/modules/nexus/README.md), an optional MongoDB and Redis workspace for Apple silicon Macs. Choose **Modules → Install Nexus** to review its permissions. Both database drivers run in the module process and stay out of the base editor.

### Explore documents and keys

- Filter MongoDB documents, inspect nested fields and view sampled schemas, indexes and collection statistics.
- Run queries in the console, chart numeric results and inspect execution plans. Switch between code and visual aggregation stages, then save queries for later.
- Browse Redis keys in batches, inspect typed values and edit supported types while preserving the original expiration time. Redis streams are read-only.
- Start with read-only connections. If you enable writes, review the target and proposed changes before applying them. Nexus checks for conflicting edits to documents and keys.

Nexus supports direct connections to MongoDB and Redis 7 or later. See the [connection guide](https://github.com/SomeMedic/JDE/blob/v0.1.3/modules/nexus/README.md#connect) for authentication, TLS and deployment limits.

### Install or update

Back up `~/.jde`, quit JDE and verify `JDE-0.1.3-macos-arm64.dmg.sha256`. Follow the [installation guide](https://github.com/SomeMedic/JDE/blob/v0.1.3/docs/JDE-beta.md) to replace the app. Updates are manual. The app uses an ad hoc signature and lacks Developer ID signing and Apple notarization. macOS may block the first launch.

Orbit 0.4.0, Relay 0.1.0, Strata 0.1.0 and Nexus 0.1.0 are separate signed downloads. This release fixes downloads of the Strata catalog and package through GitHub redirects. Nexus requires JDE 0.1.3 or later in the 0.1 series. Restore the matching profile backup if you roll back to an earlier editor.

## 0.1.2 · build 8

JDE 0.1.2 brings [Strata 0.1.0](https://github.com/SomeMedic/JDE/blob/v0.1.2/modules/strata/README.md) to Apple silicon Macs. Choose **Modules → Install Strata** to add the SQL workspace. Orbit 0.4.0, Relay 0.1.0 and Strata are separate, signed downloads. The base editor includes no SQL drivers from Strata.

### Work with databases

- Connect to PostgreSQL, MySQL, MariaDB, SQLite, SQL Server or Oracle. The connection wizard supports English and Russian, SSH tunnels and TLS. Oracle requires a separate Instant Client installation.
- Browse schemas, inspect table relationships, run parameterized SQL and explore query plans. Queries run on a separate worker so you can cancel them.
- Start in read-only mode. When you enable writing, you can review grid edits as SQL, apply them in a transaction and choose whether to commit or roll back.
- Approve individual local files and revoke access when you finish. Saved passwords use the macOS Keychain. Each JDE profile keeps its own approvals and credentials.

Local checks covered SQLite, PostgreSQL 16 and MariaDB 11.8. MySQL 8, SQL Server and Oracle still need live server verification. See the [verification report](https://github.com/SomeMedic/JDE/blob/v0.1.2/modules/strata/VERIFICATION.md) for coverage and limits.

### Install or update

Back up `~/.jde`, quit JDE and verify `JDE-0.1.2-macos-arm64.dmg.sha256`. Follow the [installation guide](https://github.com/SomeMedic/JDE/blob/v0.1.2/docs/JDE-beta.md) to replace the app. Updates are manual. The app uses an ad hoc signature and lacks Developer ID signing and Apple notarization. macOS may block the first launch.

Review the module permissions and confirm the project path before granting trust. Strata needs JDE 0.1.2 or later in the 0.1 series. If you roll back to an older version, restore the matching pre-upgrade profile.

## 0.1.1 · build 7

JDE 0.1.1 adds [Relay 0.1.0](https://github.com/SomeMedic/JDE/blob/v0.1.1/modules/relay/README.md), an optional Git client for Apple silicon Macs. Orbit 0.4.0 remains compatible and available as a separate download. Both modules are excluded from the base installation.

- Add the optional Relay Git client with its own signed package and host Git capability. Review text and raster-image diffs, stage files, hunks or lines, prepare commits, manage branches, history, stashes and tags, resolve conflicts, and work with GitHub pull requests.
- Keep Orbit and Relay in independent editor sessions and continue module opening after installation and trust approval.
- Keep interactive module commands responsive during Git and HTTPS jobs, retain bounded errors without closing the protocol, and support offline raster-image comparisons.
- Integrate Relay into JDE's work area with one compact toolbar, consistent Changes/History pane order, narrow-window navigation and shared interface typography. Interface font changes also update open embedded views without changing editor or terminal metrics.
- Expose element-hosted module and extension panels through macOS accessibility while preserving native JDE controls and overlay hit testing.
- Verify both optional module binaries in CI and publish their signed packages and catalogs alongside the tested JDE disk image. Release dispatch remains manual.

### Install or update

Back up the existing profile, quit JDE, verify `JDE-0.1.1-macos-arm64.dmg.sha256`, and replace the app using the [installation guide](https://github.com/SomeMedic/JDE/blob/v0.1.1/docs/JDE-beta.md). This release keeps the main `~/.jde` profile. Choose **Modules → Install Relay**, review its Git, network, connection and interactive permissions, and trust only a project whose authors you trust. JDE opens the module after the required approvals. Existing Orbit installations can stay on 0.4.0.

GitHub connections are optional and remain in the host's macOS Keychain. Local checks use disposable repositories and synthetic credentials; they do not establish full GitHub Desktop parity or validate every private GitHub Enterprise deployment. See [Relay's operating limits](https://github.com/SomeMedic/JDE/blob/v0.1.1/modules/relay/README.md#operating-limits). The app remains ad hoc signed, without Developer ID signing or Apple notarization. Updates are manual.

## 0.1.0 · build 6

JDE 0.1.0 is the first stable release for Apple silicon Macs running macOS 13 or later. This release brings [Orbit 0.4.0](https://github.com/SomeMedic/JDE/blob/v0.1.0/modules/orbit/README.md) into the editor's existing layout. Orbit remains an optional download.

### Work with APIs in the editor

- Open collections from the Orbit toolbar, search for a request and return to the editor without keeping a second sidebar open.
- Choose **Modules → Install Orbit**, review permissions and select **Install and Open Orbit**. If the project is restricted, check the folder path before choosing **Trust and Open Orbit**. Only trust projects whose authors you trust.
- JDE opens Orbit once the required approvals are in place. Cancelling the trust prompt leaves the folder restricted. Switching projects or profiles cancels the pending launch.

### Install or update

1. [Back up your profile](https://github.com/SomeMedic/JDE/blob/v0.1.0/docs/JDE-beta.md#backup). JDE uses the same `~/.jde` directory as Beta 4.
2. Download `JDE-0.1.0-macos-arm64.dmg` and its `.sha256` file from **Assets**. Run `shasum -a 256 -c JDE-0.1.0-macos-arm64.dmg.sha256` in the download folder. After an `OK` result, quit JDE and drag the app into Applications. Updates are manual.
3. Already using Orbit? In the new JDE, choose **Manage JDE Modules → Browse Catalog and Updates** and review the update to 0.4.0. JDE downloads the signed module and catalog for you. The [terminal runner](https://github.com/SomeMedic/JDE/blob/v0.1.0/modules/orbit/CLI.md) is a separate download.

The app is signed ad hoc. It lacks a Developer ID signature and Apple notarization, so macOS may block the first launch.

## 0.1.0-beta.4 · build 5

Beta 4 brings optional native modules to JDE. The editor works on its own. Install [Orbit 0.3.0](https://github.com/SomeMedic/JDE/blob/v0.1.0-beta.4/modules/orbit/README.md) when you want to test APIs alongside your code.

### Get started

1. Download `JDE-0.1.0-beta.4-macos-arm64.dmg` and its `.sha256` file from **Assets**. This beta requires an Apple silicon Mac with macOS 13 or later. Updates are manual. [Back up your profile before replacing JDE](https://github.com/SomeMedic/JDE/blob/v0.1.0-beta.4/docs/JDE-beta.md#backup).
2. To add Orbit, open a trusted project, choose **Modules → Install Orbit** and review the requested permissions. JDE verifies the signed catalog and package for this release. You can leave both `.jdemod` files on GitHub.
3. Choose **Modules → Orbit · API** to send your first request. Pin Orbit to the activity bar for direct access.

### What's new

- The module manager handles installation, permissions, updates, rollback and removal per profile. Developers can build their own tools with the [Rust SDK](https://github.com/SomeMedic/JDE/blob/v0.1.0-beta.4/docs/modules.md).
- Orbit supports HTTP, GraphQL, WebSocket, gRPC, MQTT, Kafka and more. Import Postman v2.1 collections, run approved scripts, inspect responses, create local mocks and test loopback services under load. [Compatibility limits](https://github.com/SomeMedic/JDE/blob/v0.1.0-beta.4/modules/orbit/README.md#known-compatibility-limits) apply.
- For terminal and CI workflows, [orbit-run](https://github.com/SomeMedic/JDE/blob/v0.1.0-beta.4/modules/orbit/CLI.md) is a separate download with JSON, JUnit XML and offline HTML reports.
- JDE now uses Wasmtime 48.0.12 for WebAssembly grammars.

The macOS binaries use ad hoc signatures and lack Developer ID signing and Apple notarization. macOS may block the first launch. The module publisher signature is separate from Apple signing.

## 0.1.0-beta.3 · build 4

This public beta requires an Apple silicon Mac running macOS 13 or later. Download the DMG and its SHA-256 checksum from **Assets**. This build has an ad hoc signature and lacks both a Developer ID signature and Apple notarization. macOS may block the first launch.

Updates are manual. Back up your main `~/.jde` profile before replacing JDE. See [installation, updates, and rollback](https://github.com/SomeMedic/JDE/blob/master/docs/JDE-beta.md).

### What's new

- The marketplace now has extension cards, per-profile bookmarks, and separate sections for installed extensions and updates. Press **⌥⌘X** to open quick search, **Return** to see an extension's details, or **⌘Return** to request installation.
- Choose from 74 distinct extensions across 34 collections. Install just the ones you need. JDE checks the selected marketplace for compatible versions and skips installed packages. You can stop the queue after the current installation finishes.
- The buttons for running tests and choosing a test profile now have separate click targets.
- In Finder, Vesper stands between the JDE icon and the Applications folder. Drag the app in the direction of the arrow. The installer leaves your Finder preferences unchanged.

## 0.1.0-beta.2 · build 3

Beta 2 was the first private beta distributed through GitHub Releases for Apple silicon Macs. The bundle requires macOS 13 or later. We tested it on macOS 26.6.2. Download the DMG and its SHA-256 checksum from **Assets**. This build has an ad hoc signature and lacks both a Developer ID signature and Apple notarization. macOS may block the first launch. Updates are manual.

Back up your `~/.jde` profile before replacing the app. See [installation and rollback for Beta 2](https://github.com/SomeMedic/JDE/blob/master/docs/JDE-beta.md#installing-beta-2).

This build includes the JDE workbench, five themes, English and Russian interfaces, an integrated terminal, Git, debugging, extensions, and draft recovery. Some language features require separate SDKs. See the [Beta 2 benchmark results](port/results/jde-macos/README.md#whats-new-in-beta-2).

### Changes since the local Beta 1 build

- In an empty editor, the background animation eases to a stop after four seconds of inactivity. Moving the pointer over the editor or returning to the window resumes the animation where it left off.
- The editor tracks Unicode line and paragraph separators when opening and editing a file. Typing, pasting, undoing, and redoing no longer require a full scan for those characters.
- JDE caches line lengths in UTF-16 code units to recalculate cursor positions and send changes to extensions. Edits update only the affected lines. Changing the line ending format clears the cached offsets.
- JDE searches for links, color codes, and completion candidates in the background. The editor sends text in small chunks and cancels preparation if the document changes.
- The keyboard input test now covers the first, middle, and last nonempty lines of a file. Timing ends when the extension receives the change event. The test does not measure when the character appears on screen.

## 0.1.0-beta.1 · build 2

The first private JDE beta for Apple silicon Macs was a local test build. We did not publish it on GitHub Releases.

[Installation and first launch](docs/JDE-beta.md#installation) · [Backup and rollback](docs/JDE-beta.md#backup) · [Report an issue](docs/JDE-beta.md#reporting-an-issue)

### What's included

- The workbench includes a file tree, project search, tabs, an integrated terminal, and configurable panels. Open a local project without creating an account.
- Choose from five JDE themes, custom fonts and icons, and adjustable interface fonts and sizes. Settings include a preview, basic options, and an advanced mode. The version and build number remain visible at the bottom of basic settings as you scroll.
- The interface supports English and Russian, including messages about large files, save conflicts, shell startup, tasks, profiles, and extension installation.
- Search and replace across files, basic Git operations, tasks, debugging, and extension management are available. Language features depend on the tools you install.
- JDE can compare conflicting versions, restore drafts from local snapshots, save sessions, and restart the extension host. Scrolling through large files is smoother.
- You can build the app from source and create a Finder disk image. The standard build includes the JDE interface. Use the Preview configuration to experiment with a separate profile.

### Fixes before Beta 1

- When you move the bottom panel to either side, the editor respects its minimum width. The file tree keeps its configured width when there is enough room.
- On macOS, JDE treats a duplicate file creation event as a change. It still detects file replacement and recreation after deletion.

### Limitations

- This beta uses your main `~/.jde` profile. Back up the existing app, profile, and projects before replacing JDE. Updates are manual.
- The build has a local ad hoc signature and lacks both a Developer ID signature and Apple notarization. macOS may block the first launch. This round of testing did not include a second Mac.
- If JDE crashes, you may lose changes made after the last completed snapshot. Save important edits to disk.
- With a project open and no tabs, the animated background can keep CPU usage high. In one run, CPU usage stayed above the idle threshold for the full three minutes.
- JDE may disable some highlighting and navigation features in large files. During continuous typing in a 100 MiB file, extensions received change events after a median delay of 1.16 s. This test measured time to the extension event and did not measure when the character appeared on screen.
- External programs and extensions may display messages in the language their authors use.
- The base package excludes language SDKs and the planned [optional modules](ROADMAP.md#ten-modules). The extension API version is `1.150.0`.
