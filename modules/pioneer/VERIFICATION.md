# Checking Pioneer

Run each stage separately from the repository root on an Apple silicon Mac. Set `CARGO_BUILD_JOBS=1` to bound compilation. Keep all tests in temporary profiles and use a fresh test key for packaging. No release credentials, installed JDE or real server are needed.

## Module and host

```sh
export CARGO_BUILD_JOBS=1
export CARGO_TARGET_DIR="$PWD/output/pioneer/target"
manifest=modules/pioneer/Cargo.toml
cargo gc fmt --manifest-path "$manifest" -- --check
cargo gc test --locked --manifest-path "$manifest"
cargo gc clippy --locked --manifest-path "$manifest" --all-targets -- -D warnings
node --test modules/pioneer/ui/*.test.cjs
bun port/tools/module-notices.ts modules/pioneer jde-pioneer --check
port/tools/cargo-test -p jde-module-sdk
port/tools/cargo-test -p jde-modules project_io
port/tools/cargo-test -p jde-modules pioneer
port/tools/cargo-test -p app pioneer
```

The signed interactive test builds a local catalog with a fresh signing identity, rejects incomplete grants and untrusted invocation, reopens in another language and round-trips binary project files. Use the executable produced by the module build.

```sh
cargo gc build --locked --manifest-path "$manifest"
export JDE_PIONEER_BIN="$CARGO_TARGET_DIR/debug/jde-pioneer"
codesign --verify --strict "$JDE_PIONEER_BIN"
"$JDE_PIONEER_BIN" --licenses | cmp - modules/pioneer/THIRD-PARTY-NOTICES.txt
(cd native && cargo gc test --locked -p jde-modules --test pioneer -- --ignored --exact pioneer_signed_interactive_roundtrip)
```

## Isolated OpenSSH

The fixture expects a non-root account, Python 3, OpenSSH, a C compiler and Make. It starts a temporary SSH listener and echo socket on IPv4 loopback with generated keys, a fixed session launcher and a temporary home. It does not change system Remote Login. The tests exercise real sessions, so run them only on a machine where loopback listeners are permitted.

```sh
python3 modules/pioneer/tests/isolated.py cargo gc test --locked --manifest-path "$manifest" --test live -- --ignored --test-threads=1
(cd native && python3 ../modules/pioneer/tests/isolated.py cargo gc test --locked -p jde-modules --test pioneer -- --ignored --test-threads=1)
python3 modules/pioneer/tests/isolated.py cargo gc test --locked --manifest-path "$manifest" --bin jde-pioneer remote_docker_over_pinned_ssh -- --ignored --test-threads=1
```

The first test rejects a changed server key, checks PTY resize, builds a small C object, tests a tunnel and verifies multi-chunk data, cancellation, rename, mode preservation and save conflicts. Dropping a disposable TCP relay interrupts the first connection. A new connection must succeed. The second command verifies that expired session IDs cannot open a terminal or end the current session. It holds a metrics sample until the terminal opens, sends a binary file across the signed module, the project broker and SFTP, then tests the loopback listener from outside the module sandbox.

The third command checks Buran requests over the pinned SSH transport. The disposable server returns fixed Docker inventory, log, success and failure responses. It never runs Docker or touches a daemon socket.

## View and native integration

The Rust test `offline_view_fits_wire_budget` measures the assembled document with the bundled terminal. The Node test `modules/pioneer/ui/template.test.cjs` also reports its byte count. Both reserve at least 20% of the host's 800 KiB limit and check that all three offline fonts fit in the initial state alongside a full server list.

On macOS, run `node modules/pioneer/tests/view.cjs --webkit` for a smoke test in a nonpersistent, offscreen WKWebView. It checks both languages, the connection dashboard, xterm, both file panes and the port dock using the host content policy and fixture responses.

For keyboard interaction, editor conflicts, reconnect and resizing, run `node modules/pioneer/tests/view.cjs` with an existing Playwright installation and Chromium. Set `BROWSER_BIN` for another local Chrome binary and `PIONEER_SNAPSHOTS` to an existing output directory for screenshots. Both scripts use a simulated host bridge. Native sidebar geometry and focus still need a visible window.

The browser fixture checks the final connection field and icon hints at 480 × 410 with a 20 px interface font. It also delays a remote pause, sends a second request, revokes the first grant and releases the late response. Only one pause should reach SSH and no result should cross the revoked grant.

For a full Preview review, use an isolated project and profile with a locally signed catalog. Compile the host with `jde-preview`, the disposable public key in `JDE_MODULE_PUBLIC_KEY` and the absolute catalog path in `JDE_PREVIEW_PIONEER_INDEX`. Open the shared module menu. Verify review, refusal, explicit trust, automatic opening, a single shared sidebar, window resizing, restoration of the Files explorer and both languages. Test key persistence only with disposable credentials.
