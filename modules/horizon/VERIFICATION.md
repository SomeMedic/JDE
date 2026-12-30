# Verify Horizon on Apple silicon

Run the checks from the repository root using the JDE toolchain, one build at a time. The signed test uses a disposable publisher and temporary directories. No production signing key is needed.

## Module and panel

```sh
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/native/target}"
cargo fmt --manifest-path modules/horizon/Cargo.toml -- --check
cargo test --locked --manifest-path modules/horizon/Cargo.toml
cargo clippy --locked --manifest-path modules/horizon/Cargo.toml --all-targets -- -D warnings
bun port/tools/module-notices.ts modules/horizon jde-horizon --check
node --test modules/horizon/tests/*.test.cjs
```

The Rust tests cover library validation, bounded history, restore settings, common callback parameters, local server suggestions and the offline HTML template. The executable's `--render` option prints the embedded panel for a test harness. Opening that HTML by itself does not provide a browser host.

## Signed package

```sh
cargo build --release --locked --manifest-path modules/horizon/Cargo.toml
export JDE_HORIZON_BIN="$CARGO_TARGET_DIR/release/jde-horizon"
codesign --verify --strict "$JDE_HORIZON_BIN"
"$JDE_HORIZON_BIN" --licenses | cmp - modules/horizon/THIRD-PARTY-NOTICES.txt
(cd native && cargo test --locked -p jde-modules --test horizon -- --ignored --exact horizon_signed_interactive_roundtrip)
```

The integration test covers missing grants, a restricted project, a signed module launch, a bookmark save, invalid URL rejection, revision conflicts and restart. It checks two folders with identical names under different parents.

## Local Preview publisher

The native browser requires a publisher key pinned at build time. For local development use the `jde-module` tool to create a disposable publisher and sign the executable from the previous step. The following subshell exercises the Preview installer with a temporary profile and cleans up the signing material on exit.

```sh
(
  set -eu
  umask 077
  dir=$(mktemp -d "${TMPDIR:-/tmp}/horizon-preview.XXXXXXXX")
  trap 'rm -f "$dir/key" "$dir/JDE-Horizon.jdemod" "$dir/JDE-Horizon.jdemod.json"; rmdir "$dir"' EXIT
  (cd native && cargo build --locked -p jde-modules --bin jde-module)
  tool="$CARGO_TARGET_DIR/debug/jde-module"
  JDE_MODULE_PUBLIC_KEY=$("$tool" keygen "$dir/key")
  export JDE_MODULE_PUBLIC_KEY
  "$tool" pack modules/horizon/module.json "$JDE_HORIZON_BIN" "$dir/key" "$dir/JDE-Horizon.jdemod"
  export JDE_PREVIEW_HORIZON_INDEX="$dir/JDE-Horizon.jdemod.json"
  cd native
  cargo test --locked -p app --bin rscode --features jde-preview signed_horizon_preview_install_requires_review_and_project_trust -- --ignored --test-threads=1
)
```

For a manual Preview, keep the local package and its index together at an absolute path outside the repository. Set the same two public build variables when compiling JDE with `jde-preview`. Keep the private key out of both the package and the app. Delete the disposable key after signing and never use the release signing key for this test.

## Browser checks

Run `bash modules/horizon/tests/native.sh` on macOS in a graphical session for the WebKit test. It uses the native adapter and a temporary loopback server.

For an offline layout check, point `CHROMIUM` at a local Chrome executable and run `node modules/horizon/tests/browser.cjs` with `playwright-core` available to Node. The layout check also accepts `CHROME_BIN`. Set `HORIZON_CAPTURE` to a scratch directory to save panel screenshots. Run `node modules/horizon/tests/links.cjs` in the same environment to exercise Horizon and Voyager together. These checks supply navigation events from a fixture. Use the WebKit test above to verify the remote views, their position and the isolation of website data.

For manual acceptance, use one Preview, a disposable JDE profile and two separate trusted sample directories. Avoid signing into real accounts.

1. Open a local site in Panorama. Follow a link, move back and forward, bookmark the page, reload it and reopen the bookmark. Verify the visible address tracks navigation.
2. Load the same site beside its code. Edit a visible heading, save, reload if needed, and verify the rendered text. Switch back to Files and confirm the browser remains in its own tab.
3. Compare the desktop and phone layouts in Inspector. Pick the heading and check its source link if available. Trigger an intentional console error and a local fetch. Verify the error and request in their respective panels.
4. Store a test cookie in the first project. Open the same origin under the second directory and confirm its session and bookmark list are separate. Switch back to the first project and check the saved library.
5. Repeat in English and Russian at narrow and full widths. Check that opening a menu covers the web page, changing tabs hides old content, and closing Horizon releases the page views.
