# JDE desktop workflow checks

These are interactive desktop integration tests for a packaged native editor on macOS. A temporary extension uses the real VS Code API over the editor's extension host. The default run opens four editor windows in sequence and may take focus. Use a dedicated test desktop when other work is in progress.

The runner requires Python 3, Git, a graphical session, the packaged Git and TypeScript extensions and the packaged extension host runtime. Pass the executable inside the app bundle, without a CLI wrapper or an existing window.

```sh
python3 port/tools/jde-workflows/run.py "$APP/Contents/MacOS/jde" --report "$TEST_OUTPUT/workflows.json"
```

For the full language checks, prepare a directory of trusted unpacked extensions, with one subdirectory per extension containing its package.json. The tested versions are rust-lang.rust-analyzer 0.4.3153 with its native server, vadimcn.vscode-lldb 1.12.3 and ms-vscode.js-debug 1.151.0. Use the packages appropriate for the test machine. Include Node.js, Cargo, rustc and rustfmt on PATH, with a working local Rust toolchain including rust-src. The runner preserves the selected PATH using `--force-disable-user-env`. Without matching library sources, rust-analyzer may silently miss references inside standard macros. Use `--require-rust --rename-only` for the isolated regression.

```sh
python3 port/tools/jde-workflows/run.py "$APP/Contents/MacOS/jde" \
  --extensions-dir "$TEST_EXTENSIONS" --require-rust --require-debug \
  --timeout 220 --report "$TEST_OUTPUT/languages.json"
```

`--require-rust` enables the Rust build, tests, language service and its recovery check. `--require-debug` enables the Node debugger and, together with `--require-rust`, the Rust debugger. Omitted options omit those checks entirely. The runner does not fetch extensions or install anything into the user's editor. It copies the supplied extensions, which execute with the permissions of the current user. Only use packages you trust.

## What runs

1. A temporary Git folder contains a TypeScript project with a path alias, a Cargo workspace with two crates, a local bare remote, a second clone, a conflicting branch and a set of small text fixtures. The runner checks Git discovery and commands, language providers, quick fixes, editing, search exclusions, task events and failed dependencies. It also checks dirty buffers across external edits, renames, deletions, branch changes, terminal replacement and a TypeScript restart.
2. Before stopping the editor the probe waits up to five seconds for a backup containing the draft. It records how long it took to observe that backup. The runner sends SIGTERM to its own editor, changes the file on disk and reopens the same profile. A conflicting save must leave both versions intact. This sample does not establish a worst-case data-loss window.
3. A multi-root workspace must discover both clones. The extension requests a host restart. The new host must have a different process ID, register the probe command once and preserve the dirty editor.
4. A separate restricted profile opens the fixture without disabling trust. The probe compares the API trust flag and the visibility of an Explorer view guarded by `isWorkspaceTrusted`. The first three phases disable the trust prompt only for the synthetic workspace.

With the optional language checks, Rust uses two tests that write distinct markers. Running the test at the cursor must write only its own marker. A small stdio wrapper interrupts only the rust-analyzer subprocess it launched. The probe verifies a different server process, a single correct cross-crate definition and an intact draft. The result records whether restart was automatic or explicitly requested. Each debugger must stop at a source breakpoint, report the expected source file and line, evaluate the local variable `answer` to 42 and resume. The fixture writes a JavaScript file, its TypeScript source and a matching source map for Node.

## Additional regressions

The main run also checks a freshly created WebKit panel twice with a nonce-based CSP and 12 round trips. It starts a 15-second task just before shutdown and checks the start count and running tasks on the next launch.

- `--empty-only` opens a window without a folder, makes two groups with separate cursor positions, quits normally and checks session restoration.
- `--panel-only` tests panel focus, script restrictions, message ordering and reopening.
- `--restart-only --require-rust --extensions-dir "$TEST_EXTENSIONS"` interrupts the isolated rust-analyzer server. The probe requires one correct definition, a new process and an intact draft.
- `--keys-only` waits for Page Down, Page Up, ⌘=, ⌘-, paste of `Привет JDE` at column zero, ⌘Z, ⇧⌘Z and ⌘S in page.txt. Use macOS with the editor focused.
- `--vim-only --extensions-dir "$VIM_EXTENSIONS"` expects a separate folder containing unpacked [VSCodeVim 1.33.1](https://open-vsx.org/api/vscodevim/vim/1.33.1/file/vscodevim.vim-1.33.1.vsix) (VSIX SHA-256 `3fcba1b50e7e98cb01969a88542c377b08fe932d0814ae1beb649b56714cd48f`). It enters insert mode, types Cyrillic and Latin text, exits insert mode and undoes the change.

## Interactive host crash test

The separate mode below opens one temporary window and deliberately terminates that window's extension host. Select **Restart Extension Host** in its notification. The replacement host must rediscover the repository and verify the same dirty editor and a single command registration. No external extensions are loaded from the test extension directory in this mode.

```sh
python3 port/tools/jde-workflows/run.py "$APP/Contents/MacOS/jde" --crash-host
```

## Reading the result

The program returns a nonzero exit code for a failed assertion, premature exit, timeout or setup failure. The timeout applies to each editor launch. Closing the test editor before its phase finishes stops subsequent launches. Ctrl+C stops the runner. Use `--keep` to retain the printed fixture directory, its per-phase JSONL events, editor logs and temporary profiles for inspection. Logs and reports may contain machine-specific paths. Keep them out of source control.

The checks cover the extension API. Physical keyboard layout switching, rendered menus, modal multi-file undo confirmation, browser login, in-place trust changes and the extension gallery's install, upgrade and rollback UI still need separate checks. The default Git fixtures are independent clones. Run with only the binary and `--worktrees` for linked checkouts. This adds a second root at runtime and compares staging and unstaging against each index. The search check uses an explicit exclusion. The debugger check validates Debug Adapter Protocol events and frames. It does not inspect the breakpoint gutter.

The probe follows the extension-host pattern in `port/fixtures/extensions/linux-smoke-tests/tests/index.js`. For upstream contracts see `extensions/git/src/commands.ts` (`CommandCenter.stageChange` and `CommandCenter.revertChange`), `src/vs/workbench/api/common/extHostApiCommands.ts` (`vscode.executeCodeActionProvider`) and `extensions/vscode-api-tests/src/singlefolder-tests/debug.test.ts` (`debug.startDebugging`) in the VS Code source checkout.
