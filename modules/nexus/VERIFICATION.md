# Verifying Hubble

Run these commands from the repository root with the repository Rust toolchain. Run one Cargo job at a time. Hubble keeps its own lockfile and target directory under `modules/nexus`.

```sh
export CARGO_BUILD_JOBS=1
cargo gc fmt --manifest-path modules/nexus/Cargo.toml -- --check
cargo gc clippy --locked --manifest-path modules/nexus/Cargo.toml --all-targets -- -D warnings
cargo gc test --locked --manifest-path modules/nexus/Cargo.toml
node --test modules/nexus/ui/*.test.cjs
bun port/tools/module-notices.ts modules/nexus jde-nexus --check
```

## Disposable databases

Install MongoDB and Redis 7 or newer on the test machine. The wrapper starts private loopback instances with temporary storage and stops the processes it created on exit. The ignored tests perform writes and deletions. Use disposable instances only.

```sh
python3 modules/nexus/tests/isolated.py cargo gc test --locked --manifest-path modules/nexus/Cargo.toml -- --ignored live_ --test-threads=1
```

The driver tests cover bounded paging, aggregation, conflict detection, typed writes, TTL preservation and Redis edge cases. The protocol tests use the executable, including its read-only and review checks.

## Editor bridge and rendering

Set `JDE_NEXUS_BIN` to the absolute path of a freshly built executable. The macOS test creates a temporary signing identity, catalog and profile. It exercises permission and trust checks and the interactive process sandbox.

```sh
cargo gc build --locked --manifest-path modules/nexus/Cargo.toml
export JDE_NEXUS_BIN="$PWD/modules/nexus/target/debug/jde-nexus"
(cd native && python3 ../modules/nexus/tests/isolated.py cargo gc test --locked -p jde-modules --test nexus -- --ignored --test-threads=1)
```

For browser checks, make Playwright with Chromium, mongosh and redis-cli available. Set `NEXUS_PW` to the Playwright package directory and `NEXUS_CHROME` to a Chromium executable if needed. Override `JDE_NEXUS_BIN` when using a custom Cargo target directory. Set `NEXUS_OUT` to an existing directory to keep screenshots.

```sh
NEXUS_LOCALE=ru python3 modules/nexus/tests/isolated.py node modules/nexus/tests/browser.cjs
NEXUS_NAVIGATOR=native NEXUS_LOCALE=ru python3 modules/nexus/tests/isolated.py node modules/nexus/tests/browser.cjs
NEXUS_NAVIGATOR=native NEXUS_LOCALE=en python3 modules/nexus/tests/isolated.py node modules/nexus/tests/browser.cjs
```

The first run covers the in-tab fallback. The other two simulate the native navigator protocol. In JDE Preview, check that the sidebar divider runs from the start of the tab strip to the status bar. Resize the sidebar, open Files and Search, switch back to Hubble and confirm the same tab and selection remain. Toggle the sidebar, leave Hubble and verify the original file layout returns.

The browser harness runs the real module and drivers with simulated host storage and message delivery. For a native acceptance pass, open the signed catalog from a separate Preview profile. Check Panorama, the compact Modules menu, the trust prompt, navigator alignment, keyboard focus, copy/export dialogs, reconnect and remembered credentials. Check TLS with an authenticated test server before using a remote deployment.
