# Verify Mission on Apple silicon

Use the pinned JDE toolchain. Run from the repository root with one build at a time. These commands need no production key, Linear account or network connection after dependency setup.

## Model and UI logic

```sh
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/native/target}"
cargo fmt --manifest-path modules/mission/Cargo.toml --check
cargo test --locked --manifest-path modules/mission/Cargo.toml
cargo clippy --locked --manifest-path modules/mission/Cargo.toml --all-targets -- -D warnings
node --test modules/mission/ui/*.test.cjs
bun port/tools/module-notices.ts modules/mission jde-mission --check
bun test ./port/tools/ci-changes.test.ts
(cd native && cargo test --locked -p jde-module-sdk -p jde-modules --lib -- --test-threads=1)
```

## Signed package and workbench

```sh
cargo build --release --locked --manifest-path modules/mission/Cargo.toml
export JDE_MISSION_BIN="$CARGO_TARGET_DIR/release/jde-mission"
codesign --verify --strict "$JDE_MISSION_BIN"
"$JDE_MISSION_BIN" --licenses | cmp - modules/mission/THIRD-PARTY-NOTICES.txt
(cd native && cargo test --locked -p jde-modules --test mission -- --ignored --exact mission_signed_interactive_roundtrip)
(cd native && cargo test --locked -p app --features jde-preview,gpui_platform/runtime_shaders --bin rscode jde_modules:: -- --test-threads=1)
```

The signed roundtrip creates a temporary publisher and repository. It checks permission denial, project trust, the module process, a linked file, local branch creation, sprint closure, undo, restart and project isolation. The GPUI tests check native rows, stale navigation, file opening and installation review. To run the additional signed install probe, compile with `JDE_MODULE_PUBLIC_KEY` and `JDE_PREVIEW_MISSION_INDEX` for a disposable signed local catalog and run the app test `signed_mission_preview_install_requires_review_and_project_trust` with `--ignored`. Keep the preview catalog next to its matching package.

## Interactive panel

On macOS, run `xcrun swift modules/mission/tests/webkit.swift` with `JDE_MISSION_BIN` set as above. This loads the executable's HTML with the workbench content security policy in a nonpersistent WKWebView. It checks the Russian overview, sidebar rows sent to the host, board, Focus, list and new task dialog against a fixture. It needs Node and the macOS command line tools. It does not open a JDE window.

With Playwright available in the test environment, run `node modules/mission/tests/browser.cjs` using the same `JDE_MISSION_BIN`. Optionally set `CHROME_BIN` to a local Chromium executable and `MISSION_CAPTURE` to an output directory. This harness renders the bundled panel offline and speaks the SDK protocol to the real executable. Its small adapter provides a fixture file, temporary storage and the workbench message bridge.

Inspect the English empty state, Russian dashboard, board, settings and Focus at full and narrow widths. The scenarios cover a drag across lanes, undo and redo, comments, persistence, bulk edits, closing a sprint, search, templates, saved views, CSV preview and import, preserving a draft after a conflicting save, and JSON export and restore across multiple protocol frames.

Both harnesses reproduce the workbench’s 20 px document inset. The toolbar and sprint artwork should reach both edges of the editor. Chromium also pauses the entrance animation at the first frame to check that the sprint text and task list remain readable when the window loses focus.

## Desktop acceptance

Use one Preview instance and a disposable profile and repository. Confirm that declining the prompts leaves the project restricted and no code runs. Grant access only in a project you trust. Check that the native sidebar follows the selected tab and switches back to Files. Create a task and sprint, link a text file, open it beside the task and create a local branch. Verify the branch exists without a checkout. Complete the task and restart the application. Verify the board, switch to a second same-named folder and confirm its board is separate. Test a JSON backup and restore on disposable data. Keep Preview and the release profile separate.
