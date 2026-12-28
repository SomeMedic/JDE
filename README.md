# JDE — Just Development Environment

*Next step ahead of IDE*

**Created by [Maxim Gurevich (@SomeMedic)](https://github.com/SomeMedic)**

JDE is an open-source development environment. Edit code, run tasks and tests, work with Git, and debug your application in one window.

JDE's core engine, **Vesper**, is written in Rust. **Halo** renders the interface using GPUI. Extensions use the VS Code API and run in a separate Bun process.

**[JDE 0.1.10](https://github.com/SomeMedic/JDE/releases/tag/v0.1.10)** · Stable · build 16 · Apple silicon Macs · [Download the DMG](https://github.com/SomeMedic/JDE/releases/download/v0.1.10/JDE-0.1.10-macos-arm64.dmg) · [SHA-256](https://github.com/SomeMedic/JDE/releases/download/v0.1.10/JDE-0.1.10-macos-arm64.dmg.sha256)

JDE requires macOS 13.0 or later. This build uses ad hoc signing. Without a Developer ID signature and Apple notarization, macOS may block the first launch. JDE uses your main `~/.jde` profile. Back it up before replacing the app.

[Install, update, or roll back](docs/JDE-beta.md) · [Release notes](CHANGELOG.md)

[Roadmap](ROADMAP.md) · [Module SDK](docs/modules.md) · [First launch](#first-launch) · [Working with a project](#working-with-a-project) · [Build JDE](#build-jde-on-macos) · [Checks](#checks) · [Contributing](#contributing) · [License](#credits-and-license)

## What’s new in JDE 0.1.10

[Cassini 0.1.0](modules/cassini/README.md) lets you read PDF, DOC, DOCX and ODT files beside your code. Open a trusted folder and choose **Modules → Install Cassini**. Use thumbnails and search to find a page, switch to a two-page spread or bookmark a passage for later. Cassini reads files locally and leaves the originals unchanged.

## Optional tools

If you’re upgrading from 0.1.4, your installed modules keep their IDs and profile data. Use **Manage JDE Modules → Browse Catalog and Updates** to get the new names and icons.

| Module | In JDE 0.1.4 | What you can do |
| --- | --- | --- |
| [Cassini](modules/cassini/README.md) | — | Read project documents, search text and bookmark pages beside your code. |
| [Horizon](modules/horizon/README.md) | — | Browse sites, preview layouts and inspect page activity alongside your code. |
| [Mission](modules/mission/README.md) | — | Plan sprints, track tasks and link files, branches and commits. |
| [Buran](modules/buran/README.md) | — | Run a local Docker engine, manage Compose projects and inspect containers. |
| [Pioneer](modules/pioneer/README.md) | — | Work with SSH terminals, SFTP files and local port forwarding. |
| [Voyager](modules/orbit/README.md) | Orbit | Send API requests, organize collections and run checks with [voyager-run](modules/orbit/CLI.md). |
| [Apollo](modules/relay/README.md) | Relay | Review diffs, stage individual lines and manage branches and GitHub pull requests. |
| [Kepler](modules/strata/README.md) | Strata | Query six SQL engines, inspect plans and review transactions. |
| [Hubble](modules/nexus/README.md) | Nexus | Browse MongoDB collections and Redis keys from the primary sidebar. |

[Update installed modules](docs/modules.md#updating-existing-modules) · [Changes in previous releases](CHANGELOG.md)

## What's new in Beta 3

Press **⇧⌘X** to open the [extension marketplace](docs/JDE.md#extension-marketplace). You can now bookmark extensions, check for updates, and choose from 34 curated collections. They cover 74 distinct extensions for programming languages, databases, web development, and infrastructure. Install just the ones you need.

Press **⌥⌘X** to search for extensions without leaving the editor. Press **Return** to see details or **⌘Return** to request installation. In the new DMG, Vesper shows you where to drag JDE.

## What's new in Beta 2

We tested two scenarios on a MacBook with an Apple M3 Pro, separately from the VS Code comparison. With the Code-OSS project open and no document selected, the background animation eases to a stop after four seconds of inactivity. [All four runs after warm-up](port/results/jde-macos/beta2/empty-editor.tsv) reached low CPU load in 6.42–6.52 s. From 20 to 30 seconds after launch, median CPU usage across all JDE processes was **0.8% of one core**.

In the [typing test](port/results/jde-macos/beta2/input.csv) at the start of a 100 MiB file, median latency from sending a keystroke through macOS to receiving the extension event fell from **1,172 ms to 5.7 ms**. We sent 24 keystrokes per version, 50 ms apart. Across all five Beta 2 runs at the start, middle, and end of the file, the median was **6.7 ms**, the 95th percentile was **18.6 ms**, and the maximum was **73.4 ms**. Each line contained 1,023 ASCII characters followed by LF. The test did not measure when the character appeared on screen.

## JDE and VS Code on the same Mac

We compared JDE **0.1.0-beta.1** with VS Code **1.150.0** on an Apple M3 Pro with 18 GiB of memory. The first window appeared after **570 ms in JDE and 360 ms in VS Code**. At the end of the startup test, the editors and their child processes used **466.5 MiB and 1,248.5 MiB**, respectively. We report medians throughout, with JDE first.

JDE had the lower median on **22 of 24 metrics**. VS Code led on the other **two**. It displayed the first window sooner and used less CPU time at idle.

**Empty editor in Beta 1.** In a separate test with JDE's animated background, CPU usage reached the low-load threshold after 77.51 s on the first measured run. The second run timed out at 180 s before reaching that threshold, ending the series. The tables below cover a working session with `README.md` open. The results do not apply to an empty editor.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="port/results/jde-macos/highlights-dark.svg">
  <img src="port/results/jde-macos/highlights.svg" width="100%" alt="Median times for JDE and VS Code. Undo typing took 0.08 and 2.46 ms, typing a character took 0.09 and 1.88 ms, and switching tabs took 6.98 and 15.03 ms.">
</picture>

We timed editing operations until the API returned or the document changed. In a separate typing test with a 100 MiB file in JDE 0.1.0-beta.1, the median delay from sending a keystroke to receiving the extension event was 1.16 s. Neither test measured when the character appeared on screen.

### Memory

Both editors opened the same Code-OSS project and its `README.md` file. Median peak memory footprints were **478 MiB and 1,466.5 MiB**. JDE used 67.4% less memory at peak and 62.6% less at the end of the test.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="port/results/jde-macos/memory-dark.svg">
  <img src="port/results/jde-macos/memory.svg" width="100%" alt="Memory use over the first 30 seconds. Across the full test, median peaks were 478 MiB for JDE and 1,466.5 MiB for VS Code. Final footprints were 466.5 and 1,248.5 MiB.">
</picture>

### Startup and shutdown

JDE displayed the first window sooner in one of four pairs, and VS Code did so in three. There were no ties. We measured time to first window and time to low CPU load separately. Both can occur before indexing finishes.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="port/results/jde-macos/launch-dark.svg">
  <img src="port/results/jde-macos/launch.svg" width="100%" alt="JDE and VS Code showed their first windows in 570 and 360 ms, reached low CPU load in 2.5 and 4.31 s, and quit in 1.19 and 1.595 s.">
</picture>

<details>
<summary><strong>All startup and memory metrics</strong> · median (minimum–maximum)</summary>

| Metric | JDE | VS Code | Difference |
| :--- | ---: | ---: | ---: |
| Time to first window, s | 0.57 (0.45–0.61) | 0.36 (0.33–0.53) | +58.3% |
| Time to low CPU load, s | 2.5 (2.18–3.17) | 4.31 (4.16–11.51) | −42% |
| CPU time to low load, s | 1.79 (1.77–1.8) | 6.555 (6.31–8.11) | −72.7% |
| Idle CPU use (one core), % | 6.8 (6.4–7.1) | 2.6 (2.4–2.8) | 4.2 percentage points |
| Time to quit, s | 1.19 (1.12–1.25) | 1.595 (1.53–1.8) | −25.4% |
| Peak footprint, MiB | 478 (475–478) | 1,466.5 (1,443–1,484) | −67.4% |
| Final footprint, MiB | 466.5 (464–469) | 1,248.5 (1,225–1,268) | −62.6% |
| Extension host footprint, MiB | 117.5 (117–121) | 192 (191–206) | −38.8% |
| Peak total RSS, MiB | 519 (515–520) | 1,843.5 (1,764–1,904) | −71.8% |
| Final total RSS, MiB | 516 (498–520) | 1,605 (1,563–1,612) | −67.9% |

</details>

### Editing and TypeScript

We tested nine operations in a project with 1,002 TypeScript files. JDE was faster in 34 of 36 paired comparisons and VS Code in two. There were no ties.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="port/results/jde-macos/operations-dark.svg">
  <img src="port/results/jde-macos/operations.svg" width="100%" alt="Nine operations measured through the extension API. JDE and VS Code saved 64 KiB in 4.24 and 7.78 ms and opened 10 MiB in 75.48 and 91.91 ms.">
</picture>

<details>
<summary><strong>All editing workload metrics</strong> · median (minimum–maximum)</summary>

| Metric | JDE | VS Code | Difference |
| :--- | ---: | ---: | ---: |
| Type a character, ms | 0.09 (0.08–0.11) | 1.88 (1.48–2.14) | −95.1% |
| Undo typing, ms | 0.08 (0.06–0.1) | 2.46 (1.67–3.34) | −96.6% |
| Switch tabs, ms | 6.98 (5.96–7.72) | 15.03 (14.36–15.13) | −53.5% |
| Save a 64 KiB file, ms | 4.24 (3.88–7.2) | 7.78 (6.54–8.93) | −45.5% |
| Find 1,000 files, ms | 6.9 (6.29–6.98) | 9.1 (8.16–9.62) | −24.1% |
| TypeScript definition, ms | 0.47 (0.41–0.56) | 0.62 (0.54–0.68) | −24.6% |
| TypeScript completion, ms | 2.85 (2.58–3.21) | 2.93 (2.79–3.25) | −2.5% |
| TypeScript references, ms | 1.12 (1.02–1.38) | 1.31 (1.13–1.5) | −14.6% |
| Open a 10 MiB file, ms | 75.48 (73.54–78.22) | 91.91 (87.04–98.34) | −17.9% |
| Peak workload footprint, MiB | 837 (833–841) | 1,797.5 (1,790–1,813) | −53.4% |
| Final workload footprint, MiB | 739 (718–742) | 1,480 (1,468–1,690) | −50.1% |

We also report the 95th percentile of latency for typing, undoing an edit, and switching tabs. We sort the 20 measurements from each run in ascending order, take the 19th value, and report the median of those values across runs.

| Metric | JDE | VS Code | Difference |
| :--- | ---: | ---: | ---: |
| Type a character · p95, ms | 2.94 (0.17–6.47) | 4.84 (4.16–8.13) | −39.3% |
| Undo typing · p95, ms | 0.14 (0.12–5.91) | 4.96 (4.65–10.16) | −97.1% |
| Switch tabs · p95, ms | 14 (9.43–14.32) | 18.19 (16.74–18.84) | −23% |

</details>

<details>
<summary><strong>Test environment, methodology, and reproduction steps</strong></summary>

### Test environment

| Parameter | Value |
| :--- | :--- |
| Date | 2026-12-17 |
| Mac | Apple M3 Pro, 11 CPU cores, 18 GiB of memory, macOS 26.6.2 (25G83) |
| JDE | Local build of `0.1.0-beta.1`. The executable's SHA-256 digest starts with `4d47982bce4b`. |
| VS Code | Microsoft build 1.150.0, [c1c08d4](https://github.com/microsoft/vscode/commit/c1c08d4bc39acf595a956a93846b9cd257d466af) |
| Built-in extensions | JDE shipped with 92 extension manifests and VS Code with 96. Both used TypeScript 6.0.3. JDE includes a [patch for finding references](port/patches/ts-locations-server.patch). |
| Profiles | Each editor used separate temporary directories for data, settings, and extensions. The [shared settings](port/tools/jde-compare/settings.json) disabled updates, telemetry, the startup page, and AI. |

In each of the two test series, we warmed up both editors and then measured four pairs of runs. JDE ran first in odd-numbered pairs and VS Code in even-numbered pairs. We closed each instance before starting the next one. The macOS file cache stayed warm. Each editor chose its default window size. We disabled workspace trust checks for the test directories and used no personal projects or profiles.

macOS reported elevated memory pressure in 0 of 16 measured runs. The tables include all results.

### How we measured time and memory

- **Startup.** Both editors opened the root `README.md` from the same [Code-OSS 1.150.0](https://github.com/microsoft/vscode/commit/c1c08d4bc39acf595a956a93846b9cd257d466af) source tree with 22,369 regular files and one symbolic link. Each editor used one clean profile for the entire series. The [window timer](port/tools/bench-window.swift) waited for the process to show a window wider than 400 points. We timed shutdown from the quit request until the processes exited.
- **CPU.** The [startup script](port/tools/bench) identifies the first two-second interval after the window appears in which each of four consecutive half-second samples uses less than 0.05 s of CPU time. The start of that interval serves as a proxy for low CPU load. CPU time is the sum across processes still running at that point. We measure idle usage as a percentage of one core over 10 seconds, starting at the 20-second mark or later if CPU load is still high.
- **Memory.** The [macOS sampler](port/tools/bench-memory.swift) reads `ri_phys_footprint` and RSS for the editor and its descendants every 250 ms and whenever the process tree changes. The peak is the highest combined reading in a single sample. RSS can count shared pages more than once. The chart uses the sample closest to each whole second. The table shows the peak over the full run and the last sample before quitting, which can fall after the 30-second mark.
- **Editing.** The [probe](port/tools/jde-compare/probe.js) uses the extension API. The [runner](port/tools/jde-compare/run.py) creates a fresh project and profile for each run and waits at least 15 seconds before starting. Typing and undo timings end at the document change event. Save timings end when the API returns, after which the probe checks the file on disk. File search must return all 1,000 expected paths. TypeScript requests start after the expected diagnostics arrive and verify results across two linked files.
- **Repetitions.** Each run measures typing, undo, and tab switching 20 times each, and saving, file search, and each type of TypeScript request 10 times each. We discard the first iteration of each loop. Each run opens a 10 MiB text file once and checks its entire contents. We measure the final memory footprint three seconds later. For repeated actions, we take the median within each run and then the median across measured runs.
- **Differences.** For time and memory, we use `(JDE median / VS Code median − 1) × 100%`. The multiplier in the first chart divides the VS Code median by the JDE median. We round only after calculating the results. For CPU usage, we report the difference in percentage points. The minimum and maximum show the range across runs.

### How to reproduce

You need both builds, a clean source archive of Code-OSS 1.150.0 or a Git checkout at the specified revision, Swift from Xcode Command Line Tools, Python 3.11 or later, Git, and ripgrep. Close both editors. Run this example from the JDE repository root with `output/JDE.app`, `/Applications/Visual Studio Code.app`, and `upstream/` in place. The test windows take focus.

```sh
JDE_BIN="$PWD/output/JDE.app/Contents/MacOS/jde" JDE_COMPARE_MODE=beta bash port/tools/jde-compare/compare.sh "$PWD/upstream"
```

The command prints the path to the new results directory, generates the charts, and prints the tables. To regenerate the charts and tables from the data in this repository, run `python3 -B port/tools/jde-compare/report.py port/results/jde-macos`.

</details>

**Data and tools** · [Environment](port/results/jde-macos/series.json) · [Startup runs](port/results/jde-macos/startup.tsv) · [Memory by second](port/results/jde-macos/memory.csv) · [All operation samples](port/results/jde-macos/actions.csv) · [Comparison script](port/tools/jde-compare/compare.sh)

These results apply to two specific builds on one Mac with other applications running in the background. Results may differ on other projects, with user-installed extensions, or after a reboot.

## First launch

Open `JDE.app` and choose a project folder. If you built JDE locally, run the following command from the repository root.

```sh
open output/JDE.app
```

JDE includes English and Russian. On first launch, JDE selects Russian on Russian-language systems and English everywhere else. To switch languages, press **⌘⇧P**, search for **Configure Display Language**, choose a language, and confirm the restart. You can search for built-in commands by their English names even when the interface is in Russian.

JDE stores settings and extensions in its own profile. You can [try migrating your settings on a copy](port/tools/jde-migrate/README.md) first. Automatic updates are off. The Git repository contains the source code. You can download a prebuilt app or build it yourself.

## Working with a project

| Scenario | How JDE handles it |
| --- | --- |
| A file changes on disk | Before saving, JDE compares the file on disk with the original version. If they conflict, you can compare changes while keeping your edits in the open tab. |
| The editor crashes | JDE restores drafts from local snapshots. You may lose edits made after the last snapshot. |
| The workspace contains several folders | Tasks and debug configurations use the relevant workspace root. Git shows changes in linked worktrees. |
| You want to check a change | Run the test at the cursor, set a breakpoint, and inspect variables. Install the tools and extensions for your language first. |

For Rust, we test rust-analyzer, Cargo, and CodeLLDB. For JavaScript and TypeScript, we check cross-package navigation, symbol renaming, and Node.js debugging. See the [list of tested extension versions](port/tools/jde-extensions/languages.json) for Python, Go, Kotlin, Swift, Dart, and Dockerfile support. Install language servers and SDKs separately.

## Developing JDE

### Get the source code

This command checks out the latest version of `master` without downloading the full RSCode and VS Code history.

```sh
git clone --depth 1 --branch master https://github.com/SomeMedic/JDE.git jde
cd jde
```

To retrieve the full history later, run `git fetch --unshallow origin` in that checkout. To get it up front, omit `--depth 1` from the clone command.

### Build JDE on macOS

On an Apple silicon Mac, install Xcode and its command line tools, Rust 1.100.0 with rust-src, Bun 1.4.5, Node.js 24, Zig 0.17.1, jq, and Python 3.11 or later. Run these commands from the JDE repository root. If you already have a clean checkout of Code-OSS 1.150.0, skip the clone and set `VSCODE_SRC` to that directory.

```sh
git clone --depth 1 --branch 1.150.0 https://github.com/microsoft/vscode.git upstream
export VSCODE_SRC="$PWD/upstream"
export JDE_MAC_RUNTIME="${CARGO_TARGET_DIR:-$PWD/native/target}/jde-mac-runtime"
bun port/tools/build-exthost
(cd native && cargo build --locked --release -p app --features gpui_platform/runtime_shaders)
OUT="$PWD/output/JDE.app" bun port/tools/package-app --local
codesign --verify --deep --strict output/JDE.app
```

The commands above use runtime Metal shaders. A build or test without `gpui_platform/runtime_shaders` needs Apple's separate Metal compiler component on recent Xcode versions. If `xcrun metal --version` reports a missing toolchain, install it with `xcodebuild -downloadComponent MetalToolchain` as described in [Apple's component installation guide](https://developer.apple.com/documentation/xcode/downloading-and-installing-additional-xcode-components).

The [packaging tool](port/tools/package-app) builds the bundled extensions and native modules from source using the dependency versions pinned in `pnpm-lock.yaml`. The first build requires network access. You can build without an existing copy of the app. For each subsequent build, set `OUT` to a new, unused path. See [versioning, profile migration, and recovery checks](docs/JDE.md#how-to-reproduce).

### Optional modules

The macOS workbench includes a profile-specific module manager. Open **Manage JDE Modules** from the Command Palette or the Extensions header. The catalog starts empty. You choose the source, verify the publisher key and review permissions before installing a package. Installed modules launch on demand.

[Voyager](modules/orbit/README.md) is the first optional API client. On Apple silicon, builds with the publisher key offer **Modules → Install Voyager**. The editor retrieves a signed catalog from the matching GitHub release. The package downloads after approval. Its networking libraries stay out of the editor binary.

[Apollo](modules/relay/README.md), the optional Git client, keeps file review, partial commits, branches, history and GitHub pull requests in an editor tab. It requires JDE 0.1.1 or later within the 0.1 series. The [module guide](docs/modules.md#apollo-git-client) explains installation and permissions. Its signed package is downloaded separately from the JDE release.

[Kepler](modules/strata/README.md), the optional SQL workspace, adds a shared database navigator, prepared SQL, reviewed data edits, explicit transactions, table relationships and execution plans. It requires JDE 0.1.2 or later in the 0.1 series. See the [module guide](docs/modules.md#kepler-sql-workspace) for permissions and file access.

[Hubble](modules/nexus/README.md) is the optional NoSQL workspace for MongoDB and Redis 7 or later. It requires JDE 0.1.3 or later in the 0.1 series. See the [module guide](docs/modules.md#hubble-nosql-workspace) for permissions and the [verification guide](modules/nexus/VERIFICATION.md) for testing with disposable databases.

[Cassini](modules/cassini/README.md) requires JDE 0.1.10 or later in the 0.1 series. Files can be up to 64 MiB each. Office previews may differ from the original layout. See the [local verification guide](modules/cassini/VERIFICATION.md).

[Horizon](modules/horizon/README.md) requires JDE 0.1.9 or later in the 0.1 series. Browse a site beside its source code, compare phone and desktop layouts, and inspect elements without leaving your project. See the [local verification guide](modules/horizon/VERIFICATION.md) for build and signing steps.

[Mission](modules/mission/README.md) requires JDE 0.1.8 or later in the 0.1 series. Export a JSON backup before moving a project or switching profiles. The [verification guide](modules/mission/VERIFICATION.md) covers local builds and the signed package.

[Buran](modules/buran/README.md) requires JDE 0.1.7 or later in the 0.1 series. It can use an existing local Docker engine or run its own Colima VM. Review the container permissions before starting a trusted project. The [setup guide](modules/buran/README.md#start-with-a-project) covers the separate command line tools and optional project sharing.

[Pioneer](modules/pioneer/README.md) requires JDE 0.1.6 or later in the 0.1 series. Verify the SSH host fingerprint before connecting. [Project transfers](docs/modules.md#pioneer-remote-workspace) require separate upload and download permissions.

The [Rust SDK guide](docs/modules.md) walks through building, signing and testing a standalone module. The [example](port/tools/jde-modules/example) counts lines and words in a project document. Its executable and the developer CLI stay outside the application bundle.

### Repository layout

| Location | Contents |
| --- | --- |
| [Editor](native/crates/app/src/editor) and [workbench](native/crates/app/src/workbench) | Input, tabs, commands, panels, and dialogs |
| [Files](native/crates/files), [search](native/crates/search), and [storage](native/crates/storage) | File I/O, project search, and local data |
| [Extension host](native/crates/exthost) and [Code-OSS patches](port/patches) | Communication between the editor and extensions |
| [Product configuration](port/product.json) | JDE's name, authorship, identifiers, and links |

## Checks

[CI](.github/workflows/ci.yml) checks the code and builds the Apple silicon disk image from `master`. The [release workflow](.github/workflows/release.yml) uses artifacts from a successful CI run by default. Maintainers can also build the editor and modules in parallel in a direct release. It publishes the DMG, terminal runner, both checksums and signed packages with catalogs for Voyager, Apollo, Kepler, Hubble, Pioneer, Buran, Mission, Horizon and Cassini. See [Publishing a release](docs/JDE.md#publishing-a-release).

Before changing the editor, choose a relevant scenario from the [JDE test guide](docs/JDE.md). You can reproduce the [workbench checks](port/tools/jde-workflows/README.md) and [performance measurements](port/tools/jde-performance/README.md).

Close JDE before running the required check on the packaged app. It uses temporary profiles and opens one test window at a time.

```sh
python3 port/tools/jde-verify output/JDE.app
```

## Contributing

Before your first change, read the [contributing guide](CONTRIBUTING.md) and [code of conduct](CODE_OF_CONDUCT.md). For UI changes, follow the [accessibility guidelines](docs/accessibility.md).

When [reporting a bug](https://github.com/SomeMedic/JDE/issues/new/choose), include the version shown in **About JDE**, steps to reproduce the problem, and the expected and actual results. Remove tokens and private project data from your example.

For security issues, follow the [private reporting instructions](SECURITY.md).

## Credits and license

JDE builds on Artur Rok's Rust port and Microsoft's [Visual Studio Code](https://github.com/microsoft/vscode) source code. [NOTICE.txt](NOTICE.txt) lists the upstream projects, copyright notices, and MIT license terms for the relevant components.

JDE is licensed under the [Apache License 2.0](LICENSE.txt).
