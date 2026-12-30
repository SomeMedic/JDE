<picture>
  <source media="(max-width: 640px)" srcset="docs/images/compact.webp">
  <img src="docs/images/workbench.webp" width="100%" alt="JDE — Just Development Environment. Next step ahead of IDE. An illustration of the Rust editor, project tree and terminal.">
</picture>

# JDE · Just Development Environment

Keep a PDF spec beside your code, run tests and review the fix in Git. **JDE is an open-source IDE built with Rust and GPUI.** Start with the editor, debugger and terminal. Add [Cassini](modules/cassini/README.md) to read documents alongside your code.

**[Download JDE 0.2.0](https://github.com/SomeMedic/JDE/releases/download/v0.2.0/JDE-0.2.0-macos-arm64.dmg)** · [SHA-256](https://github.com/SomeMedic/JDE/releases/download/v0.2.0/JDE-0.2.0-macos-arm64.dmg.sha256) · [Installation](docs/JDE-beta.md#installation) · [Release notes](https://github.com/SomeMedic/JDE/releases/tag/v0.2.0) · [Build from source](#build-jde-on-macos)

**[New in 0.2.0](CHANGELOG.md)** · [Set up JDE](docs/JDE-beta.md#first-run-setup) on first launch, explore nine tools in [Panorama](docs/modules.md#browse-modules-in-panorama) and [link work across tabs](docs/modules.md#work-across-modules).

**Build 17 requires macOS 13 or later on Apple silicon.** The app is ad hoc signed and lacks Apple notarization. macOS may block the first launch. Updates are manual. [Back up your profile](docs/JDE-beta.md#backup) and [update existing modules](docs/modules.md#updating-existing-modules) when moving from 0.1.x.

[Maxim Gurevich](https://github.com/SomeMedic) created JDE on top of Artur Rok’s [RSCode](https://github.com/rokartur/rscode) and Microsoft’s [Code-OSS](https://github.com/microsoft/vscode). JDE’s **Vesper** core is written in Rust. **Halo** renders the interface with GPUI.

## Two seconds, one line

A job should retry after two seconds. The scheduler tries again after two **milliseconds**. Compare the [API contract](docs/examples/DelayKit/contract.pdf) with [the function](docs/examples/DelayKit/retry.mjs) and see if you can spot the bug.

<picture>
  <source media="(max-width: 640px) and (prefers-reduced-motion: reduce)" srcset="docs/images/retry-small-still.svg">
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/retry-still.svg">
  <source media="(max-width: 640px)" srcset="docs/images/retry-small.svg">
  <img src="docs/images/retry.svg" width="100%" alt="DelayKit walkthrough. The API returns a delay in seconds. Converting that delay to milliseconds fixes the failing test while zero and null still pass.">
</picture>

**[Download the example](https://raw.githubusercontent.com/SomeMedic/JDE/master/docs/examples/DelayKit.zip)** · [Browse the four files](docs/examples/DelayKit) · [Read the tests](docs/examples/DelayKit/checks.mjs)

Open the example folder and run `node --test checks.mjs` with Node.js 22 or later. One test fails on purpose. Fix `retry.mjs` and run the checks again. To keep the PDF in view, choose **Modules → Cassini → Install** in a trusted folder, then **Side by Side**. The tests run offline with no package installation.

## Optional tools

Open **Modules** to browse [Panorama](docs/modules.md#browse-modules-in-panorama). Try each demo offline, then install only the tools you want. Review the publisher and permissions before installing. Each card below opens its guide.

<p align="center">
  <a href="modules/orbit/README.md"><picture><source media="(max-width: 640px)" srcset="docs/images/voyager-small.webp"><img src="docs/images/voyager.webp" width="32%" alt="Voyager — API requests and collections"></picture></a>
  <a href="modules/relay/README.md"><picture><source media="(max-width: 640px)" srcset="docs/images/apollo-small.webp"><img src="docs/images/apollo.webp" width="32%" alt="Apollo — Git and GitHub"></picture></a>
  <a href="modules/strata/README.md"><picture><source media="(max-width: 640px)" srcset="docs/images/kepler-small.webp"><img src="docs/images/kepler.webp" width="32%" alt="Kepler — SQL databases"></picture></a><br>
  <a href="modules/nexus/README.md"><picture><source media="(max-width: 640px)" srcset="docs/images/hubble-small.webp"><img src="docs/images/hubble.webp" width="32%" alt="Hubble — MongoDB and Redis"></picture></a>
  <a href="modules/pioneer/README.md"><picture><source media="(max-width: 640px)" srcset="docs/images/pioneer-small.webp"><img src="docs/images/pioneer.webp" width="32%" alt="Pioneer — SSH and SFTP"></picture></a>
  <a href="modules/buran/README.md"><picture><source media="(max-width: 640px)" srcset="docs/images/buran-small.webp"><img src="docs/images/buran.webp" width="32%" alt="Buran — Docker containers"></picture></a><br>
  <a href="modules/mission/README.md"><picture><source media="(max-width: 640px)" srcset="docs/images/mission-small.webp"><img src="docs/images/mission.webp" width="32%" alt="Mission — Tasks and sprints"></picture></a>
  <a href="modules/horizon/README.md"><picture><source media="(max-width: 640px)" srcset="docs/images/horizon-small.webp"><img src="docs/images/horizon.webp" width="32%" alt="Horizon — Web browser"></picture></a>
  <a href="modules/cassini/README.md"><picture><source media="(max-width: 640px)" srcset="docs/images/cassini-small.webp"><img src="docs/images/cassini.webp" width="32%" alt="Cassini — PDF and Office documents"></picture></a>
</p>

[Manage installed modules](docs/modules.md#updating-existing-modules) · [Write a module in Rust](docs/modules.md#build-a-first-module) · [Run Voyager from the terminal](modules/orbit/CLI.md)

**[Work across modules](docs/modules.md#work-across-modules)** · Turn a Mission task into a Git branch in Apollo. Open a container’s web port from Buran in Horizon, then open a request from the network inspector as a draft in Voyager.

<details>
<summary><strong>See Voyager, Hubble and Pioneer in JDE Preview</strong></summary>

These captures use sample projects and test data.

**Voyager** · Send a request and inspect the response.

![Voyager API client showing a test request](docs/images/voyager-request.png)

**Hubble** · Inspect the fields in a MongoDB collection.

![Hubble showing the schema of a sample collection](docs/images/hubble-schema.png)

**Pioneer** · Check a remote connection and manage its use by Buran.

![Pioneer showing an SSH connection in a local test project](docs/images/pioneer-overview.png)

</details>

## Working with a project

<details>
<summary><strong>First launch, shortcuts and extensions</strong></summary>

On a fresh profile, open `JDE.app` to [set up your workspace](docs/JDE-beta.md#first-run-setup) or skip straight to project selection. Use **⌘,** for settings or **⇧⌘P** for commands. Run **Configure Display Language** to switch between English and Russian. English command names work in both languages.

Use **⇧⌘X** for the [extension marketplace](docs/JDE.md#extension-marketplace) or **⌥⌘X** for Quick Search. VS Code extensions run in a separate Bun process. Compatibility varies. Check the [tested extensions](port/tools/jde-extensions/languages.json) and install language servers and SDKs separately.

JDE keeps settings and extensions in `~/.jde`. You can [try migration on a copy](port/tools/jde-migrate/README.md) before switching.

</details>

<details>
<summary><strong>Editing, recovery and debugging</strong></summary>

JDE compares the on-disk file with its original version before saving. If another tool changed the file, you can compare versions with your edits still open. After a crash, JDE can restore drafts up to the last local snapshot.

Tasks and debug configurations follow the active workspace folder. Git recognizes linked worktrees. Run a test at the cursor or set a breakpoint to inspect a variable. The [workflow guide](docs/JDE.md#37-workflow-checks) covers multi-root workspaces, language tools and recovery.

</details>

## Performance on Apple silicon

In four paired runs on one **M3 Pro with 18 GiB**, JDE had a lower peak memory footprint. VS Code opened its first window sooner and used less CPU at idle. These are medians for **JDE 0.1.0-beta.1** and **VS Code 1.150.0** opening the same Code-OSS project. The results apply to these builds only.

<picture>
  <source media="(max-width: 640px)" srcset="docs/images/benchmarks-small.svg">
  <img src="docs/images/benchmarks.svg" width="100%" alt="Median peak footprint was 478 MiB in JDE and 1,466.5 MiB in VS Code. Median time to first window was 570 ms in JDE and 360 ms in VS Code. Lower is better for both.">
</picture>

[Full comparison and methodology](port/results/jde-macos/README.md#jde-and-vs-code-on-the-same-mac) · [Raw samples](port/results/jde-macos/startup.tsv) · [Beta 2 follow-up](port/results/jde-macos/README.md#whats-new-in-beta-2)

## Build JDE on macOS

<details>
<summary><strong>Get the source, package the app and check the build</strong></summary>

This command checks out the latest version of `master` without downloading the full RSCode and VS Code history.

```sh
git clone --depth 1 --branch master https://github.com/SomeMedic/JDE.git jde
cd jde
```

To retrieve the full history later, run `git fetch --unshallow origin` in that checkout. To get it up front, omit `--depth 1` from the clone command.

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

After packaging, close any running copy of JDE. The verification script opens one window at a time with temporary profiles.

```sh
python3 port/tools/jde-verify output/JDE.app
open output/JDE.app
```

[Architecture](ARCHITECTURE.md) · [Workbench checks](port/tools/jde-workflows/README.md) · [Performance tests](port/tools/jde-performance/README.md) · [Module SDK example](port/tools/jde-modules/example)

</details>

## Contributing

Start with the [roadmap](ROADMAP.md), [contributing guide](CONTRIBUTING.md) and [code of conduct](CODE_OF_CONDUCT.md). For UI changes, see [accessibility](docs/accessibility.md). [Report bugs](https://github.com/SomeMedic/JDE/issues/new/choose) with your version and a minimal example. [Report vulnerabilities privately](SECURITY.md).

[Apache License 2.0](LICENSE.txt) · [Upstream credits and license notices](NOTICE.txt) · [Changelog](CHANGELOG.md)
