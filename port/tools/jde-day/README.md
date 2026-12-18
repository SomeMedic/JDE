# Testing a developer's workday in JDE on macOS

This suite launches the JDE build you specify. A temporary extension runs editor commands, queries language services, and checks the results against files, running processes, and Git.

The suite uses isolated data and extension directories, test repositories, and copies of the [sample projects](projects). It opens one window at a time in the background. Workspace trust checks are disabled only for these test runs. [jde-verify](../jde-verify) tests workspace trust separately.

## Prerequisites

You need macOS, Python 3, Git, Node.js, Cargo with rust-src, Go with gopls, JDK 17, kotlinc, kotlin-language-server, Swift with SourceKit-LSP and LLDB, and the Dart SDK. Make sure the executables are on your `PATH`.

If you use rustup, export absolute paths for `RUSTUP_HOME` and `CARGO_HOME` because the suite changes `HOME` for child processes. TypeScript comes from the JDE build under test. [jde-extensions](../jde-extensions) pins VSIX versions and checksums. Downloading and installing extension dependencies for the first time may require network access.

## Run from the repository root

Set `APP` and `PREVIOUS` to the absolute paths of the current and previous JDE.app bundles. The previous build only writes a setting to a temporary profile. Omitting `--previous` skips the cross-version migration check.

For a full run, use a fresh report directory and wait for each command to finish.

```sh
mkdir -p output
OUT="$(mktemp -d "$PWD/output/jde-day.XXXXXX")"
GOBIN="$OUT/bin" GOPATH="$OUT/go-home" GOCACHE="$OUT/go-cache" go install -trimpath github.com/golang/vscode-go/vscgo@v0.58.0
export JDE_DAY_VSCGO="$OUT/bin/vscgo"
python3 -B port/tools/jde-day/projects.py --app "$APP" --out "$OUT"
python3 -Bu port/tools/jde-day/run.py "$APP" --reports "$OUT/day" --vsix "$OUT/vsix" --previous "$PREVIOUS"
python3 -B port/tools/jde-verify "$APP" --reports "$OUT/bundle"
python3 -B port/tools/jde-recovery-check "$APP" --report "$OUT/recovery.json"
```

The `go install` command prepares the Go extension's helper for offline use. If you already have the executable, set `JDE_DAY_VSCGO` to its path. Its version must match `golang.go` in [languages.json](../jde-extensions/languages.json).

When `JDE_DAY_VSCGO` is set, the suite verifies the module name and version and copies the helper only into the temporary extension. Otherwise, the extension tries to download vscgo at startup. With `GOPROXY=off`, it may report an error even if the gopls checks pass.

To run selected suites, pass `--only` to `run.py` followed by one or more names from the table. On slower machines, increase the launch timeout with `--timeout` in seconds.

| Suite | Coverage |
| --- | --- |
| operations | Create, rename, and move a file, undo all three operations, inspect a diff, stage changes, commit locally, revert selected changes, and save, reset, and migrate a setting |
| switch | Switch between two folders and restore the active file and cursor position with a long `TMPDIR` path |
| runtime | Open two terminals, split a terminal, stop one process, hit a Node.js breakpoint, inspect a value, and resume execution |
| extensions | Install two versions of JS Debug, disable it for one session, re-enable it, and uninstall it |
| python, javascript, typescript, rust, go, kotlin, swift, dart | Activate the extension, find a definition, request completions, preview a multi-file rename, check diagnostics after introducing and undoing an error, run tests, and launch the project through a JDE task |

## Read the results

A successful command exits with code `0`. Each report in `day/*.json` records the suite result, the checks it ran, and the executable's SHA-256 digest. Check the `ok` field and the names of the checks. The number of entries varies with the availability of the previous build and the number of extensions installed.

The `sdks.json` report records a separate run of the same projects outside the editor. Each program should print `220`. Additional checks on the packaged app cover search, replacement, applying a TypeScript rename, conflicts, and session restoration. The final command forcibly stops only the test processes and verifies draft recovery and extension host restart.

These automated checks cover application behavior. Review the interface manually to check details such as menu appearance. Logs may contain local paths. Keep them out of Git.
