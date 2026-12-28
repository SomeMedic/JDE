# JDE for Mac

## Stable release 0.1.10

For build 16, open the **Assets** section of [release v0.1.10](https://github.com/SomeMedic/JDE/releases/tag/v0.1.10). Download `JDE-0.1.10-macos-arm64.dmg` and the matching file ending in `.sha256` to the same folder. Automatic updates are disabled.

| What to check | Details |
|---|---|
| Mac | Requires Apple silicon. Choose Apple menu → **About This Mac** and look for an Apple M-series chip. |
| Operating system | The bundle specifies macOS 13.0 or later. The build remains untested on a second Mac and on the minimum supported version of macOS. |
| Signing | The build has a local ad hoc signature. It lacks a Developer ID signature and Apple notarization. |
| Data | JDE 0.1.10, previous stable releases and earlier betas share `~/.jde`. The separate JDE Preview app uses `~/.jde-preview`. |

**If you already have JDE installed, [make a backup](#backup) first.** If you have only used JDE Preview, its settings and extensions will not transfer automatically.

## Installation

1. In Terminal, go to the folder containing the disk image and run `shasum -a 256 -c JDE-0.1.10-macos-arm64.dmg.sha256`. You should see `OK` for the disk image from the same release. If the checksum differs, stop and request a new copy.
2. Open the disk image in Finder and drag `JDE.app` onto the **Applications** shortcut. If Finder asks you to replace an existing copy, follow the [manual update instructions](#manual-update).
3. Wait for the copy to finish, eject the JDE disk and open the app from **Applications**.
4. If macOS blocks the app, save the warning text and contact the build author. Leave system security protections enabled.

Press **⌘,** to open Settings. On the standard macOS Russian keyboard layout, **⇧6** types a comma, so press **⌘⇧6**. The bottom-right corner of the main Settings window shows the version and build number of the running app. You can also find them in **About JDE**. To check the version in Terminal, run `/Applications/JDE.app/Contents/Resources/app/bin/jde --version`. For issue reports, use **0.1.10, build 16**. The `1.150.0` value in the app metadata indicates Code-OSS extension API compatibility.

If you already use optional modules, [update them in place](modules.md#updating-existing-modules) and reopen their tabs. You can keep your current profile.

### Optional API client

Open a local project, choose **Modules → Install Voyager**, review permissions and select **Install and Open Voyager**. For a restricted project, check the path and choose **Trust and Open Voyager** only if you trust the authors. If you cancel, you can reopen Voyager from **Modules → Voyager · API**.

To update an existing installation of the API client, choose **Manage JDE Modules → Browse Catalog and Updates** in JDE 0.1.10 and review Voyager 0.4.1. JDE fetches the signed package from the matching release. The [command-line runner](../modules/orbit/CLI.md) is a separate download.

### Optional Git client

Choose **Modules → Install Apollo** in JDE 0.1.10, review the signed package and its permissions, and select **Install and Open Apollo**. For a restricted project, verify the path before approving trust. Apollo 0.1.1 opens in its own editor tab and keeps Voyager available independently. GitHub connections are optional for local repositories. See [Apollo](../modules/relay/README.md) for supported operations and limits.

### Optional SQL workspace

Choose **Modules → Install Kepler** and review the package and permissions. Grant project trust only after checking the folder path and its authors. Open **New Connection** and select an engine. For SQLite, select an existing database file in the native file picker. Connections start read-only. See the [Kepler guide](../modules/strata/README.md) for driver requirements and access controls.

### Optional NoSQL workspace

Choose **Modules → Install Hubble** and review the permissions. Open **New Connection**, choose MongoDB or Redis and test the connection before saving. Keep **Read Only** enabled while you explore. See the [Hubble guide](../modules/nexus/README.md) for supported queries, deployment limits and write reviews.

Already using Nexus? After updating JDE, choose **Manage JDE Modules → Browse Catalog and Updates** and update Hubble to 0.1.2. Reopen the module to use the **Files** and **Hubble** controls above the sidebar.

### Optional remote workspace

Open a trusted local project and choose **Modules → Install Pioneer**. Review the permissions for network access, local ports, credential storage and file transfers. Select **New connection** and enter the SSH host, port and username. Compare the host fingerprint with a copy supplied independently by the server administrator before you connect. The [Pioneer guide](../modules/pioneer/README.md) covers terminal sessions, editing, SFTP transfers and port forwarding.

### Optional container workspace

Follow the [Buran setup guide](../modules/buran/README.md#start-with-a-project) to install Docker CLI, Compose and Buildx. Use a local Docker engine or install Colima for a dedicated VM. Open a trusted project, choose **Modules → Install Buran** and review the container permission. Check the selected engine before starting a stack. Share the project folder only if a container needs a bind mount.

### Optional task tracker

Open a trusted local folder and choose **Modules → Install Mission**. Review the permissions for the interactive tab, project files and Git, then choose **Install and Open Mission**. Start a board or import a Linear CSV from [Mission settings](../modules/mission/README.md). Export a JSON backup before moving the folder or switching profiles.

### Optional browser

Open a trusted folder and choose **Modules → Install Horizon**. Review the publisher and permissions for the browser tab, project reads and network access. Start your development server separately, then enter its address in [Horizon](../modules/horizon/README.md). Press **⌥⌘I** to compare the page at desktop and phone sizes.

### Optional document viewer

In a trusted local folder, choose **Modules → Install Cassini**. Review the tab and document permissions, then choose **Install and Open Cassini**. Select a PDF, DOC, DOCX or ODT file in the [Cassini library](../modules/cassini/README.md). The viewer reads documents locally, up to 64 MiB per file. Office pagination and formatting can differ from the original.

### Installing Beta 4

For [Beta 4, build 5](https://github.com/SomeMedic/JDE/releases/tag/v0.1.0-beta.4), download `JDE-0.1.0-beta.4-macos-arm64.dmg` and its matching checksum. That release offers Orbit 0.3.0. Open it manually after installation from **Modules → Orbit · API**.

### Installing Beta 3

For [Beta 3, build 4](https://github.com/SomeMedic/JDE/releases/tag/v0.1.0-beta.3), use the matching `JDE-0.1.0-beta.3-macos-arm64.dmg` and checksum. Beta 3 predates the module manager. Follow the same backup and manual installation steps as above.

### Installing Beta 2

For [Beta 2, build 3](https://github.com/SomeMedic/JDE/releases/tag/v0.1.0-beta.2), download `JDE-0.1.0-beta.2-macos-arm64.dmg` and its matching `.sha256` file from **Assets**. Back up your profile and run `shasum -a 256 -c JDE-0.1.0-beta.2-macos-arm64.dmg.sha256` in the download folder. Continue with [installation](#installation) from step 2 only if the checksum matches. The same [manual update](#manual-update) and [rollback](#rollback) steps apply. Report the installed version as **0.1.0-beta.2, build 3**.

## First launch offline

1. Create an empty test folder and open it in JDE. You can work with local files without an account or extensions. Keep unfamiliar projects in Restricted Mode until you have reviewed their contents.
2. Create `hello.txt`, type a line containing both Russian and English text and press **⌘S** to save. Press **⇧⌘F** to search the project for a word.
3. Press **⌘Q** to quit. Reopen JDE and check the file contents. If window restoration is disabled, open the folder manually.

To switch languages, press **⇧⌘P** to open the Command Palette, search for **Configure Display Language** in either language, select a language and confirm the restart. JDE includes both English and Russian.

Use **F6** and **⇧F6** to move between areas of the window. In Settings, you can increase the interface font size, set `workbench.reduceMotion` to `on` to reduce motion and set `editor.accessibilitySupport` to `on` when using VoiceOver. See the [accessibility guide](accessibility.md).

### Working without developer tools

You can read, edit and save text without an SDK. Once you are online, install an extension for your language from **Extensions**. Check which tool versions your project requires. An extension may rely on a separate compiler, interpreter, language server or debugger.

| Task | What to check in the integrated terminal |
|---|---|
| Work with a repository | `git --version` |
| Run Python | `python3 --version` |
| Run a Node.js project | `node --version` |
| Build a Rust project | `cargo --version` |
| Build a Go, Kotlin, Swift or Dart project | Run `go version`, `kotlinc -version`, `swift --version` or `dart --version` for the language you use. |

If a command is missing, check that the tool is installed and inspect `PATH` in the integrated terminal. After changing the environment, quit JDE completely and reopen it. You may need a network connection to download extensions and missing project dependencies.

## Backup

1. Save your changes. Save important drafts as separate files. If JDE reports a change on disk, compare the versions or save yours under a different name. Back up your projects separately.
2. Stop running tasks and press **⌘Q** to quit JDE. Close any other instances that use the same profile.
3. In Finder, create a dated backup folder outside your projects and `~/.jde`. Use **⌘C** and **⌘V** to copy the existing `JDE.app` from **Applications** into that folder.
4. Press **⇧⌘H** to open your home folder and **⇧⌘.** to show hidden files. Copy the entire `.jde` folder into the same backup folder. If you specified a custom user data directory, back it up too, including any separate extension and shared data directories.
5. Check that the copy finished without errors, the app is present and the profile backup contains the original data, including `User`. If you do not have a profile yet, JDE will create one on first launch. Keep your backup private.

Project data usually lives outside the profile. A `.jde` folder **inside a project** contains settings for that workspace. The profile backup excludes system keychain entries.

## Manual update

Back up JDE and keep it closed. Verify the disk image as you did during installation. Drag the app into **Applications** and confirm the replacement. Eject the disk image and open the installed copy. Check the version, settings, extensions and most recently saved files. Keep the previous app and profile until you finish these checks.

## Rollback

Cassini requires JDE 0.1.10 or later in the 0.1 series. Horizon requires JDE 0.1.9 or later in the 0.1 series. Save any work in open web forms before rolling back.

Kepler (formerly Strata) requires JDE 0.1.2 or later in the 0.1 series. Hubble (formerly Nexus) requires 0.1.3 or later in the same series. Its native sidebar requires JDE 0.1.4 and module version 0.1.1 or later. Pioneer requires JDE 0.1.6 or later in the 0.1 series. Save remote drafts before closing the tab or rolling back. Buran requires JDE 0.1.7 or later in the 0.1 series. Containers can keep running after JDE closes. Mission requires JDE 0.1.8 or later in the 0.1 series. Export your board before rolling back. Restore the matching profile backup when returning to a version that predates an installed module.

1. Save everything you have changed since updating, including new drafts. Quit JDE.
2. Move the current `JDE.app` and `~/.jde` into a separate empty folder to preserve your new settings and local snapshots. If you specified a custom data directory, use its original location.
3. Copy the previous `JDE.app` back into **Applications** and the backed-up `.jde` folder into your home folder. If the previous version never created a profile, skip restoring the folder. If Finder asks to merge folders, cancel the copy and check the paths.
4. Open the previous version of JDE and check the version, settings and files. Changes to projects on disk will remain in place. If you need a version of a file from the backup, compare it with the current version before saving.

## Uninstalling JDE

Save your files, quit JDE and move only `JDE.app` from **Applications** to the Trash. You can remove the DMG separately. Leave `~/.jde` and your project folders in place for reinstallation. If you need to free up space, verify your backups on another drive first.

## Reporting an issue

[File a bug report](https://github.com/SomeMedic/JDE/issues/new/choose). Include the version and build number, Mac chip, macOS version, JDE display language, steps to reproduce, expected result and actual result. For extension issues, include the extension name and version. Remove tokens, personal file paths and private code from examples.

Report suspected vulnerabilities privately to the author following the [security policy](../SECURITY.md). You do not need to send your entire profile.
