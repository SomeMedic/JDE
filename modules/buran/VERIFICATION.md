# Verify Buran on Apple silicon

Run the following from the repository root with JDE's pinned toolchain. Use a single build at a time. The first group does not start a VM, connect to a registry or contact any Docker socket.

```sh
cargo fmt --manifest-path modules/buran/Cargo.toml -- --check
cargo clippy --locked --manifest-path modules/buran/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path modules/buran/Cargo.toml
node --test modules/buran/ui/*.test.cjs
bun port/tools/module-notices.ts modules/buran jde-buran --check
(cd native && cargo test --locked -p jde-module-sdk -p jde-modules --lib)
```

## Preview links

The Node tests cover driver and port matching, safe local container references, stale replies, session closure and timeouts. To test the UI with fixture messages in English and Russian, set `BURAN_PLAYWRIGHT_PATH` to an existing Playwright install and `BURAN_CHROMIUM` to a Chromium executable, then run `node modules/buran/ui/links.smoke.cjs`. Set `BURAN_SCREENSHOT_DIR` to an existing directory to save dialog and remote view captures. This check uses no Docker, SSH or application profiles.

The browser fixture checks PostgreSQL, Redis, HTTPS on port 8443 and manual TLS on a custom port. It closes the Pioneer grant during a stop operation and then delivers late replies before and after the return to local Docker. Check the warning about the unknown result, the fresh local inventory and the absence of a local stop or remote retry.

## Signed module

Use a separate build directory or an existing JDE build cache. This test creates a temporary key and profile, refuses incomplete grants and an untrusted project, opens the signed binary in the macOS sandbox, checks both locales and verifies that persistent preferences omit the project share. It does not need release keys.

```sh
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/output/buran/target}"
cargo build --locked --release --manifest-path modules/buran/Cargo.toml
export JDE_BURAN_BIN="$CARGO_TARGET_DIR/release/jde-buran"
codesign --verify --strict "$JDE_BURAN_BIN"
"$JDE_BURAN_BIN" --licenses | cmp - modules/buran/THIRD-PARTY-NOTICES.txt
(cd native && cargo test --locked -p jde-modules --test buran -- --ignored --exact buran_signed_interactive_roundtrip)
```

For a GPUI install check, use a disposable catalog signed by a temporary test key. Set `JDE_MODULE_PUBLIC_KEY` to its public key and `JDE_PREVIEW_BURAN_INDEX` to the absolute local catalog path. Run `signed_buran_preview_install_requires_review_and_project_trust` in the `rscode` test binary with `jde-preview` and `gpui_platform/runtime_shaders` enabled and `--ignored`. Never use a production signing key.

## Live workloads

Use an isolated, running `jde-buran` Colima profile without a shared folder. Do not run the following on a profile that holds work. The test requires Compose, Buildx and the `nginx:alpine`, `redis:alpine` and `registry:2` images. Use the [managed shell environment](README.md#use-the-managed-engine-from-a-shell) and verify the socket before loading the images.

```sh
(
  set -eu
  unset DOCKER_CONTEXT
  export DOCKER_HOST="unix://$HOME/.colima/jde-buran/docker.sock"
  export DOCKER_CONFIG="$HOME/.colima/jde-buran/jde-docker"
  test -S "$HOME/.colima/jde-buran/docker.sock"
  docker info --format '{{.Name}}'
  docker pull nginx:alpine
  docker pull redis:alpine
  docker pull registry:2
  export JDE_BURAN_LIVE=1
  cd native
  cargo test --locked -p jde-modules --test buran_live -- --ignored --test-threads=1
  id=$(docker run --rm --network none -d nginx:alpine)
  trap 'docker stop --timeout 3 "$id" >/dev/null' EXIT
  export JDE_BURAN_CONTAINER="$id"
  cargo test --locked -p jde-modules --test buran -- --ignored --exact buran_live_terminal_roundtrip
)
```

The lifecycle tests create uniquely named fixtures and remove their own resources. They verify that Compose preserves a Redis value across removal and recreation, check preflight without exposing a port, exercise container and resource operations, and check that missing trust or grants prevent access. A disposable loopback registry checks a scratch build, push approval, image removal and pull by tag. The signed terminal test opens a PTY, resizes it, sends input, waits for the computed result and closes the session. Base images stay in the test VM.

## Interactive acceptance

1. With a temporary profile and trusted fixture folder, start Buran while Docker Desktop is closed. Confirm `docker context show` is unchanged. Check the offline state, engine selection, VM start and stop.
2. Review a three-service Compose project with two dependencies, a loopback port and a named volume. Confirm the project and service selection persists across Overview, Containers and Dependencies. Check logs, terminal input, inspect redaction and live statistics.
3. With file sharing off, check the error for a project bind mount. Explicitly share the test folder on restart and verify a read-only mount from inside a test container. Stop the stack before revoking the share.
4. Build a scratch image containing a test file. Check the layer history, build duration and build log. Confirm a push requires an explicit destination and approval. Never push test images to a production registry.
5. Run the views at wide and narrow sizes in English and Russian. Cancel resource forms, switch engines and verify that no pending action reaches another engine.
6. Remove only fixture resources. Stop the isolated VM without file sharing and verify that the initial global context is still selected. No global cleanup or changes to installed JDE are needed.
