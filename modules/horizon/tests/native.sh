#!/bin/bash
# macOS only. Compile the actual WebKit adapter, never a test substitute.
set -euo pipefail
cd "$(dirname "$0")/../../.."
temp="$(mktemp -d "${TMPDIR:-/tmp}/jde-horizon.XXXXXXXX")"
trap 'rm -f "$temp/horizon-test"; rmdir "$temp"' EXIT
xcrun clang -fobjc-arc -fmodules -framework AppKit -framework WebKit \
    modules/horizon/tests/native.m native/crates/app/src/webview/horizon.m \
    -o "$temp/horizon-test"
node modules/horizon/tests/serve.cjs "$temp/horizon-test"
