# JDE — Just Development Environment

**[JDE 0.2.0, build 17](https://github.com/SomeMedic/JDE/releases/tag/v0.2.0)** is the current stable release. [Install or update JDE on macOS](JDE-beta.md), [set up a new profile](JDE-beta.md#first-run-setup) or [update existing modules](modules.md#updating-existing-modules). See the [release notes](../CHANGELOG.md) for changes since 0.1.10.

Studio helps you choose editor preferences and optional tools. To add tools later, open [Panorama](modules.md#browse-modules-in-panorama) from the activity bar. The [module guide](modules.md#work-across-modules) shows how to move from a task to a branch, a container port to a database or a browser request to an API draft.

Maxim Gurevich (@SomeMedic) created JDE as a fork of RSCode at `f8fa477fa15`, preserving the original Git history. The editor and workbench use Rust and GPUI. Extensions run in a separate Bun process. [PORTING.md](../PORTING.md) compares JDE with the original project.

## Running JDE locally

After installation, launch `/Applications/JDE.app`. If you follow the build instructions below, the app is in `output/JDE.app`. To check the version of that build, run `output/JDE.app/Contents/Resources/app/bin/jde --version` from the repository root. JDE uses your existing main JDE profile. JDE does not copy your RSCode profile automatically. To import selected data, [preview the changes and migrate to a new folder](../port/tools/jde-migrate/README.md).

The local ad hoc signature lets you verify the app's integrity on the build machine. Verifying the developer's identity for distribution and obtaining Apple notarization require a separate signature. The update channel is disabled. Before rolling back, quit JDE and save a separate copy of your user data. Restoring the previous app alone leaves the profile unchanged.

## Display language

JDE checks the `--locale ru` or `--locale en` flag first, then the `locale` field in the current profile's `argv.json`, then the system language. Regional variants of Russian such as `ru-RU` select the Russian interface. Unrecognized languages default to English. Run **Clear Display Language Preference** to return to the system language. A language change takes effect on restart. If you cancel the restart prompt, JDE keeps the previous preference.

Built-in translations work offline. Changing the language leaves project contents, settings keys, command IDs and user profile names intact. Terminal programs, native system dialogs and third-party extensions manage their own translations. The extension host exposes the selected language through `vscode.env.language`.

The [localization directory](../native/i18n/ru/README.md) documents the Russian resources and their sources. To check changes to translated strings, run `cargo test --locked --workspace --features gpui_platform/runtime_shaders -- russian_ nls localization language_packs` from `native`. On a Mac, also test switching languages in a new profile, canceling the restart, searching for commands in both languages, checking menu labels and saving files with parentheses in their names.

## Extension marketplace

Press **⌘⇧X** to open **Extensions**. The **All** tab shows recommendations and popular extensions. The other tabs show **Installed** extensions and **Updates**. Open an extension card to read its description, view available commands or bookmark it for the current profile. To view your bookmarks, use the **…** menu in the catalog header.

Select **Collections** at the bottom of the panel to browse 34 collections containing 74 distinct extensions. The first page features Rust, Web, Python and DevOps. Choose **Languages**, **Web**, **Tools**, **Data** or **Infrastructure**. Use the arrows to change pages in categories with more than four collections. Extensions can share dependencies. Some tools require a separate SDK installation.

Before installing, clear the checkboxes for any packages you do not need. JDE checks availability in the selected marketplace, skips extensions you already have and still prompts you to trust publishers. If you stop the installation queue, JDE finishes the current package first. To install from a local file, select **VSIX**.

Press **⌥⌘X** to open Quick Search over the editor. Use **↑** and **↓** to select a result. **Return** opens the extension card, **⌘Return** requests installation of an available extension and **Esc** returns to the editor. You can also run **Extensions: Quick Search** from the Command Palette.

## 37 workflow checks

The checks retain their original audit numbers. The project owner excluded the long-running test in item 28. AI features, cloud accounts and assistant sign-in are deferred. Items 19 and 22 cover general extension panels. Item 37 covers the local profile and workspace trust. The results apply only to macOS.

| No. | Scenario | Changes and verification |
|---|---|---|
| 01 | External write of the same size | JDE checks the SHA-256 hash of the original bytes before replacing the file. On a conflict, the buffer stays modified and you can compare versions. API and save tests cover this behavior. Another process can still write to the file in the brief interval between the final check and the system's file replacement. |
| 02 | Partial write | JDE creates a file in the same directory, syncs it and renames it. Tests simulate running out of space, access denial and interruption. They also check Unix permissions and symbolic links. Files with multiple hard links require Save As. The privileged path is tested without an actual password prompt. |
| 03 | Restoring a draft after newer edits | The backup stores the original fingerprint. The test changes the original file before and after the snapshot, restarts the editor and checks both versions. |
| 04 | Different document types | Tests cover hidden and unsaved documents, settings, virtual models and safeguards against closing when a backup fails. Third-party editors need their own recovery scenarios. |
| 05 | Settings | A read error blocks overwrites. Tests cover invalid bytes, a missing file and recovery after a fix. |
| 06 | Encoding | JDE checks whether the encoding can represent the text before writing. For Windows-1251 and Windows-1252, users can switch to UTF-8 or cancel. All native dialogs still need testing on the target operating systems. |
| 07 | Save As | The asynchronous handler waits for the operation to finish. Checks cover switching the active tab, cancellation and formatter failure. |
| 08 | Cancellation before debugging | If the user cancels or an input error occurs before the build, JDE will not launch an older artifact. The scenario checks whether the adapter starts and inspects the markers. |
| 09 | Task dependencies | JDE checks for missing tasks and dependency cycles before execution. Tests check that a failed dependency leaves no marker for the parent task. |
| 10 | Multi-root workspaces | Tasks and compound launch configurations use the correct folders. The test defines tasks with identical names in two roots. |
| 11 | Crash recovery | Tests stop the app after 1, 3, 5 and 15 seconds and also cover continuous typing and normal shutdown. Any edit after the last completed snapshot may be lost. |
| 12 | Extension activation | Tests check exact filenames and glob patterns for `workspaceContains` on first launch and after a restart. |
| 13 | Extension input | Tests check input forwarding through `default:type` and Undo history. Checks with VSCodeVim 1.33.1 covered insert mode, Cyrillic input, Escape and Undo. |
| 14 | Page navigation | API tests cover movement and selection commands. Separate checks used the Page Down and Page Up keys in a 600-line document. |
| 15 | Zoom | Checks cover commands, menus and keyboard shortcuts. A GPUI test verifies the zoom level, dimensions and mouse coordinates after zooming in. |
| 16 | Task completion | Tests check active tasks, exit codes and whether background monitoring finishes exactly once. |
| 17 | Git | Checks cover adding a worktree without restarting, two indexes, two roots and an extension host restart. The resource trust response must not wait for the file provider. |
| 18 | Long line in a diff | A regression test grows a line from 50 to 250 characters and checks horizontal offset and wrapping. |
| 19 | WebView focus | A native test checks that refreshing the panel preserves focus. A WebKit check verifies the input field state and update order after switching between the editor and the panel. |
| 20 | Quick Fix | The provider receives the document after the open notification. Tests check the first two requests. |
| 21 | Trust and panels | Checks compare API state and tree visibility in restricted and trusted windows. A separate GPUI test grants and revokes trust. |
| 22 | Embedded panel | Checks cover messaging, content security policy and showing the panel again. A test extension recreates the panel, uses a single-use nonce and verifies that an unauthorized script did not run. |
| 23 | Empty window | Checks covered a normal quit and relaunch without an open folder, with two editor groups and different cursor positions. |
| 24 | Drag and drop | Tests check the drop target over the minimap, the end of the second group and preservation of edit history. |
| 25 | Long lines | JDE avoids repeated scans from the start of the line. Tests cover Unicode, bulk replacement and undoing the replacement in one step. |
| 26 | Large documents | Measurements cover opening, editing, RSS, tab switching and Undo for 10, 50 and 100 MiB files. A SHA-256 check verifies backup contents. |
| 27 | Terminal output | The queue and output per frame are bounded. Tests with two PTYs cover Ctrl+C, input, the final bytes of output and exit statuses. |
| 29 | Git and Problems | The `jde_large_list_frames` test measures preparation, scrolling and updates for lists with 100, 1,000 and 10,000 rows. Headless runs omit frame presentation on a physical display. |
| 30 | Rust | Checks cover two crates, references, hover, navigation, renaming inside a macro, rustfmt, running the test at the cursor, CodeLLDB and rust-analyzer recovery. The selected toolchain requires the matching rust-src component. |
| 31 | TypeScript and JavaScript | Checks cover aliases, references, auto-imports, diagnostics after external edits, previewing and applying a rename, and inspecting a local variable in Node with a source map. |
| 32 | Team tools | Separate checks cover recognition of 42 file types, running 18 tools through tasks, extension activation and real requests to language servers. It runs in isolated profiles. Swift checks use a SwiftPM package. Go and Kotlin require gopls and kotlin-language-server on PATH. |
| 33 | Full Git workflow | Fetch from a local bare repository, stage and discard individual hunks, resolve a conflict, abort a merge, switch branches and work with linked worktrees. Compare the resulting state with the Git CLI. |
| 34 | External changes | Checks cover open and modified tabs, deletion and moves, selecting 128 of 256 edits and undoing changes per file. A check confirmed that a long-running command did not run again after a restart. The shared Undo dialog for multiple files is outside this check. |
| 35 | Editing and search | Checks cover multiple cursors, line operations, Undo/Redo, CRLF, paths containing Cyrillic characters and spaces, replacement previews and exclusions. Tests in the JDE window covered inserting Russian and English text, ⌘Z, ⇧⌘Z and ⌘S. A separate input check used Control + Space to switch from the Russian layout to ABC and back. Pressing the same keys produced `фыasфы` on disk. |
| 36 | Service restarts | Checks interrupt the terminal and rust-analyzer and restart TypeScript and the extension host while a tab has unsaved changes. A nested call retains the disconnect signal if the host crashes. The notification's Restart Extension Host button was also tested. |
| 37 | Sign-in and trust | The profile and `jde://` scheme are isolated. Checks cover Restricted Mode and workspace trust. Git works with a local remote repository independently of extension accounts. |
| 38 | Version and rollback | The source includes the guard1 check. Checks cover the signature, identifier and retention of the previous version. The checks below are mandatory before archiving the macOS build. Migration tests use only synthetic data. |

## How to reproduce

[Set up the macOS build environment](../README.md#build-jde-on-macos). Run these commands from the repository root. On the first run, the packager uses pnpm 12.16.0 to create a separate dependency directory. For a clean build, choose a new path for `JDE_MAC_RUNTIME` and a new output directory. The build uses Code-OSS source files as input. Cargo keeps the binary name `rscode` for compatibility with older scripts. The executable inside the app is named `jde`.

```sh
export JDE_MAC_RUNTIME="${CARGO_TARGET_DIR:-$PWD/native/target}/jde-mac-runtime"
bun port/tools/build-exthost
(cd native && cargo build --locked --release -p app --features gpui_platform/runtime_shaders)
OUT="$PWD/output/JDE.app" bun port/tools/package-app --local
codesign --verify --deep --strict output/JDE.app
python3 -B port/tools/jde-recovery-check output/JDE.app --report output/recovery.json
python3 -B port/tools/jde-verify output/JDE.app
```

To test upgrading from installed build 1 to the new build and rolling back, quit JDE and run the following commands in order. The upgrade script uses copies of the apps, a temporary profile, a test extension and drafts. The input script requires Accessibility permission in macOS. It sends keystrokes only to the running test process and measures the time until the extension event, excluding the time to present the frame on screen.

```sh
python3 -B port/tools/jde-beta-upgrade /Applications/JDE.app output/JDE.app --report output/upgrade.json
python3 -B port/tools/jde-stack/keys.py output/JDE.app/Contents/MacOS/jde --report output/keys.json
python3 -B port/tools/jde-stack/keys.py output/JDE.app/Contents/MacOS/jde --size 100 --position middle --report output/keys-middle.json
python3 -B port/tools/jde-stack/keys.py output/JDE.app/Contents/MacOS/jde --size 100 --position end --report output/keys-end.json
```

The packager verifies profile identity, the signature, native modules and TypeScript reference searches after edits. Once the checks pass, it moves the bundle to an unused destination. Set `SOURCE_DATE_EPOCH` to specify the build date in Unix seconds. The local signature and build tool timestamps can vary between runs.

### Version and profiles

In `port/product.json`, `jdeVersion` specifies the product version. The `release` field is a separate, increasing build number. Report both values, for example `0.2.0` and build `17`. The packaged `version` field (`1.150.0`) comes from Code-OSS and sets extension API compatibility. Update `--local` builds manually. When [rolling back](JDE-beta.md#rollback), keep both app versions and both copies of the data.

JDE and its modules use [Semantic Versioning](https://semver.org/) independently. Write three numbers without leading zeros. A compatible fix increments the patch number (JDE `0.1.1` or Voyager `0.4.1`). A new feature increments the minor number and resets the patch number (JDE `0.2.0` or Voyager `0.5.0`, then `0.6.0`).

The stable download channel and public API stability are separate milestones. During `0.x` development, increment the minor number for breaking changes and document the migration. Release `1.0.0` when the public API is defined and ready for a compatibility commitment. After that, breaking changes require a major version bump, starting with `2.0.0`.

The main build enables `jde-ui` by default and stores data in `~/.jde`. The [separate Preview app](../port/preview/README.md) uses the same interface, its own identifier and `~/.jde-preview`. In a new workspace folder, JDE creates `.jde`. For existing projects, JDE reads settings from `.vscode`, `.vsrustium`, `.rscode` and `.jde` in that order. Later entries take precedence for each key. Existing task and debug files stay in place.

To import data before first launch, close both apps. Start by reviewing the summary without writing any files. You can replace `preview15` with `rscode` or the path to a data directory containing a **User** folder. If the destination already exists, specify a new one with `--destination`. Run the command again with `--apply` to import settings, keybindings and snippets for the main profile and any named profiles. The import excludes extensions, workspace trust decisions, secrets in the system keychain and window state. Review your user settings before migrating.

```sh
python3 -B port/tools/jde-migrate-profile --source preview15
python3 -B port/tools/jde-migrate-profile --source preview15 --apply
```

To undo the import, quit JDE and run `python3 -B port/tools/jde-migrate-profile --rollback --apply` with the same destination directory. The tool moves the imported profile, including any subsequent changes, to a backup directory. The source profile stays in place.

### Tests

Use the default `cargo test` profile for the full test suite. In the `--release` profile, GPUI disables `debug_selector` in `native/vendor/gpui-fast/crates/gpui/src/elements/div.rs`, so the tests cannot retrieve coordinates for UI checks. Use a `--release` build for benchmarks and verification of the packaged app.

```sh
(cd native && cargo test --locked --workspace --features gpui_platform/runtime_shaders --no-fail-fast -- --test-threads=1)
(cd native && cargo clippy --locked --workspace --all-targets --features gpui_platform/runtime_shaders -- -D warnings)
bun test ./port/tools ./port/extensions
bun test --tsconfig-override out-exthost/build/src/tsconfig.base.json ./port/patches/ipc.net.test.ts
bun port/tools/docs-check.ts
bun port/tools/ledger-check.ts
python3 -B -m unittest discover -s port/tools/jde-migrate
git diff --check
```

The [development workflows](../port/tools/jde-workflows/README.md) and [benchmarks](../port/tools/jde-performance/README.md) use temporary files. GUI checks run one at a time. If JDE is open, they stop before launching a second instance. Test extensions and SDKs stay outside the main profile. Sources and checksums are recorded in `port/tools/jde-extensions/run.py` and `port/tools/jde-extensions/languages.json`.

```sh
bin=output/JDE.app/Contents/MacOS/jde
python3 port/tools/jde-extensions/run.py "$bin" --languages --activation full --destination "$TEST_OUTPUT/lang" --report "$TEST_OUTPUT/activation.json"
python3 port/tools/jde-extensions/language-check.py "$bin" --extensions "$TEST_OUTPUT/lang/extensions" --report "$TEST_OUTPUT/providers.json"
python3 port/tools/jde-stack/run.py "$bin" --extensions "$TEST_OUTPUT/lang/extensions" --report "$TEST_OUTPUT/types.json"
python3 port/tools/jde-stack/run.py "$bin" --sdk --report "$TEST_OUTPUT/sdk.json"
```

The `jde-verify` script checks the local signature, migration, core workflows, Git worktrees, recovery and large files. Any failure stops packaging. Check the SDK and debugger and run manual integration tests before distribution. The public DMG contains an ad hoc signed app. Developer ID signing and notarization remain pending. Pushing a commit does not trigger a release.

### Publishing a release

Configure the [module signing identity](../modules/orbit/README.md#publish-from-this-repository) before building the release candidate. The editor embeds the public key from the repository variable. Only the signing step receives the private key from Actions secrets.

1. Set `jdeVersion` in `port/product.json` and both package versions in `native/crates/app/Cargo.toml` and `native/crates/jde-modules/Cargo.toml`. Check the corresponding entries in `native/Cargo.lock`. Increment `release` separately. Use `X.Y.Z` for stable releases and `X.Y.Z-beta.N` for betas. The workflow adds the `v` prefix. Never reuse a published tag.
   - Start `CHANGELOG.md` with a section headed `## X.Y.Z · build N`. The workflow publishes its text up to the next version heading. Use absolute release links there.
   - Check the README, installation guide, bug report form, module manifests, [SDK example](../port/tools/jde-modules/example/module.json) and any versioned instructions inside [DelayKit](examples/DelayKit). Keep the [downloadable example](examples/DelayKit.zip) in sync with its sources.
2. Push the verified commit to `master`. For the default path, wait for [CI](../.github/workflows/ci.yml) to pass. If GitHub cannot allocate macOS 26 runners, run `gh workflow run ci.yml --ref master -f macos_fallback=true` to repeat all checks on Linux and macOS 15 arm64 with Xcode 26.3. CI checks the app, mounts the DMG for verification and retains the disk image, terminal runner, checksums, tested Voyager, Apollo, Kepler, Hubble, Pioneer, Buran, Mission, Horizon and Cassini binaries and public key for seven days. If the artifacts expire, rerun CI for the current commit.
3. In GitHub Actions, choose [Release JDE](../.github/workflows/release.yml) → **Run workflow** → `master`. Enter the numeric ID of the successful CI run from its `actions/runs/…` URL. The equivalent CLI command is `gh workflow run release.yml --ref master -f run_id=ID`.
   - For a direct release, explicitly choose **Build from master** instead of entering a run ID, or run `gh workflow run release.yml --ref master -f direct=true`. This path skips the full CI suite. To skip the automatic push run for a single authorized release, include `[skip ci]` in that commit message. The manual workflow builds the app and three groups of modules on separate Apple silicon runners. Only artifacts produced by this release run enter the signing job.
4. In GitHub Releases, verify the channel (**Latest** for stable releases or **Pre-release** for betas), tag, commit and all 22 assets. Expect a DMG, the terminal runner, their two checksums and a signed package and catalog for each of Voyager, Apollo, Kepler, Hubble, Pioneer, Buran, Mission, Horizon and Cassini. Only the current commit on `master` in `SomeMedic/JDE` is eligible. The workflow compares SHA-256 checksums before and after upload, publishes the release and checks that the tag points to that commit. If a failure occurs after upload, inspect any remaining draft before retrying. This build ships with an ad hoc signature and requires manual updates.
