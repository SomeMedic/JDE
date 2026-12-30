# JDE for Mac

## Stable release 0.2.0

For build 17, open the **Assets** section of [release v0.2.0](https://github.com/SomeMedic/JDE/releases/tag/v0.2.0). Download `JDE-0.2.0-macos-arm64.dmg` and the matching file ending in `.sha256` to the same folder. Automatic updates are disabled.

| What to check | Details |
|---|---|
| Mac | Requires Apple silicon. Choose Apple menu → **About This Mac** and look for an Apple M-series chip. |
| Operating system | The bundle specifies macOS 13.0 or later. The build remains untested on a second Mac and on the minimum supported version of macOS. |
| Signing | The build has a local ad hoc signature. It lacks a Developer ID signature and Apple notarization. |
| Data | JDE 0.2.0, previous stable releases and earlier betas share `~/.jde`. The separate JDE Preview app uses `~/.jde-preview`. |

**If you already have JDE installed, [make a backup](#backup) first.** If you have only used JDE Preview, its settings and extensions will not transfer automatically.

## Installation

1. In Terminal, go to the folder containing the disk image and run `shasum -a 256 -c JDE-0.2.0-macos-arm64.dmg.sha256`. You should see `OK` for the disk image from the same release. If the checksum differs, stop and request a new copy.
2. Open the disk image in Finder and drag `JDE.app` onto the **Applications** shortcut. If Finder asks you to replace an existing copy, follow the [manual update instructions](#manual-update).
3. Wait for the copy to finish, eject the JDE disk and open the app from **Applications**.
4. If macOS blocks the app, save the warning text and contact the build author. Leave system security protections enabled.

Press **⌘,** to open Settings. On the standard macOS Russian keyboard layout, **⇧6** types a comma, so press **⌘⇧6**. The bottom-right corner of the main Settings window shows the version and build number of the running app. You can also find them in **About JDE**. To check the version in Terminal, run `/Applications/JDE.app/Contents/Resources/app/bin/jde --version`. For issue reports, use **0.2.0, build 17**. The `1.150.0` value in the app metadata indicates Code-OSS extension API compatibility.

## First-run setup

On a new profile, launch JDE without opening a file or folder to see **Studio**. Opening a project, restoring a session or passing `--skip-welcome` bypasses setup. Existing profiles keep their preferences.

1. **Welcome.** Choose English or Russian. Skip setup to go straight to Station, the project picker.
2. **Editor.** Compare five themes, set the code font size and show or hide the minimap.
3. **Extensions.** Select individual suggestions or start with a Web, Backend or Mobile bundle.
4. **Modules.** Explore the nine tools in [Panorama](modules.md#browse-modules-in-panorama). All optional packages start unselected.
5. **Review.** Go back to change a selection, then apply your choices. Skipping discards the pending changes.

You can finish offline with no account or downloads. If you request packages, the installers run after confirmation. Review each publisher and module permission. Installing a module during setup leaves it closed and grants no project trust. To change your choices later, use Settings, Extensions and Modules.

## Optional tools

Select **Modules** in the activity bar. Pick a card, choose **Install** and review the publisher, package size and permissions. When you open a tool in a restricted project, check the project path and trust its authors only if you know what their code does. Canceling a trust prompt keeps the project restricted. To return to an installed tool, choose **Open** on its card.

| Module | First task |
| --- | --- |
| [Voyager](../modules/orbit/README.md) | Create a request in a collection. The [command-line runner](../modules/orbit/CLI.md) is a separate download. |
| [Apollo](../modules/relay/README.md) | Review a local diff and stage a change. GitHub sign-in is optional for local repositories. |
| [Kepler](../modules/strata/README.md) | Choose **New Connection** and a SQL engine. For SQLite, select an existing database in the file picker. Connections start read-only. |
| [Hubble](../modules/nexus/README.md) | Test a MongoDB or Redis connection. Keep **Read Only** enabled while exploring. |
| [Pioneer](../modules/pioneer/README.md) | Enter an SSH host, port and username. Verify the host fingerprint independently before connecting. |
| [Buran](../modules/buran/README.md#start-with-a-project) | Install Docker CLI, Compose and Buildx. Choose a local engine or use Colima for a dedicated VM. Check the engine before starting a stack. |
| [Mission](../modules/mission/README.md) | Start a personal board or import a Linear CSV. Export a JSON backup before moving the folder or switching profiles. |
| [Horizon](../modules/horizon/README.md) | Start a local server, open its address and press **⌥⌘I** to compare desktop and phone layouts. |
| [Cassini](../modules/cassini/README.md) | Open a PDF, DOC, DOCX or ODT file up to 64 MiB. Office pagination and formatting can differ from the original. |

With both tools installed, try [creating a branch in Apollo from a Mission task](modules.md#work-across-modules).

## Earlier releases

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

**Moving from 0.1.x?** An older package may reject the new host version. In **Manage JDE Modules → Browse Catalog and Updates**, [review each update](modules.md#updating-existing-modules) and reopen the affected tabs. Choose **Find Update** for an incompatible package. If the catalog is unavailable, keep the profile intact and try again when online.

## Rollback

Restore the app and profile from the same backup. Earlier hosts may lack the module or link support that your current setup uses. Save web forms and remote drafts, export your Mission board and check any running containers. Containers can continue running after JDE closes.

1. Save everything you have changed since updating, including new drafts. Quit JDE.
2. Move the current `JDE.app` and `~/.jde` into a separate empty folder to preserve your new settings and local snapshots. If you specified a custom data directory, use its original location.
3. Copy the previous `JDE.app` back into **Applications** and the backed-up `.jde` folder into your home folder. If the previous version never created a profile, skip restoring the folder. If Finder asks to merge folders, cancel the copy and check the paths.
4. Open the previous version of JDE and check the version, settings and files. Changes to projects on disk will remain in place. If you need a version of a file from the backup, compare it with the current version before saving.

## Uninstalling JDE

Save your files, quit JDE and move only `JDE.app` from **Applications** to the Trash. You can remove the DMG separately. Leave `~/.jde` and your project folders in place for reinstallation. If you need to free up space, verify your backups on another drive first.

## Reporting an issue

[File a bug report](https://github.com/SomeMedic/JDE/issues/new/choose). Include the version and build number, Mac chip, macOS version, JDE display language, steps to reproduce, expected result and actual result. For extension issues, include the extension name and version. Remove tokens, personal file paths and private code from examples.

Report suspected vulnerabilities privately to the author following the [security policy](../SECURITY.md). You do not need to send your entire profile.
