# Verify Cassini on Apple silicon

Run from the repository root with the JDE toolchain, one build at a time. Use a disposable project, profile and publisher. No production key, real client document, network service or desktop office suite is required to run Cassini.

## Parser, broker and panel

```sh
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/native/target}"
cargo fmt --manifest-path modules/cassini/Cargo.toml -- --check
cargo clippy --locked --manifest-path modules/cassini/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path modules/cassini/Cargo.toml
bun port/tools/module-notices.ts modules/cassini jde-cassini --check
node --test modules/cassini/tests/*.test.cjs
(cd native && cargo test --locked -p jde-module-sdk -p jde-modules --lib)
(cd native && ZED_HEADLESS=1 cargo test --locked -p app --features gpui_platform/runtime_shaders jde_modules)
```

The Rust suites cover supported extensions, broker access, revision conflicts, invalid packages, image limits, text pieces, Cyrillic character encodings, PDF cropping, outlines, rotated coordinates and chunked messages. The workbench tests exercise editor routing, session changes, split ownership and sidebar navigation. They require the normal JDE app build inputs, including the Ghostty source, Zig and the Code OSS checkout. The Node tests cover result ranges, spread boundaries, zoom geometry and restoring a changed document.

## Signed package

```sh
cargo build --release --locked --manifest-path modules/cassini/Cargo.toml
export JDE_CASSINI_BIN="$CARGO_TARGET_DIR/release/jde-cassini"
codesign --verify --strict "$JDE_CASSINI_BIN"
"$JDE_CASSINI_BIN" --licenses | cmp - modules/cassini/THIRD-PARTY-NOTICES.txt
(cd native && cargo test --locked -p jde-modules --test cassini -- --ignored --exact cassini_signed_interactive_roundtrip)
```

The signed round trip generates a temporary publisher, installs into an isolated profile and invokes the module through the macOS sandbox. It checks missing grants, refusal in a restricted project, PDF access, an invalid Word file, stale writes and saved reading state across two invocations. It also opens an unrelated folder with the same name to check isolation.

## Real documents

Create a two-page test document with the word **Сатурн** on page one, a table containing **Второй**, an embedded PNG and a hard page break. Put **Проверка** on page two only. Export copies named `probe.doc`, `probe.docx`, `probe.odt` and `probe.pdf` into the same directory. Use Word 97–2003 for the binary DOC copy. Set `CASSINI_FIXTURES` to the absolute path of that directory.

```sh
cargo test --locked --manifest-path modules/cassini/Cargo.toml office_and_pdf_fixtures -- --ignored
node modules/cassini/tests/browser.cjs
```

For the second command, keep `JDE_CASSINI_BIN` set, make the optional test harness dependency `playwright-core` available to Node and set `CHROME_BIN` to a local Chrome executable. Set `CASSINI_CAPTURE` to a scratch directory to save screenshots. The test generates an additional eight-page PDF and supplies the four fixture files through an in-memory adapter. It executes the actual panel from the compiled Rust binary with the JDE content policy and host insets. It checks thumbnail generation, search, text selection, page changes, bookmarks, Russian and English UI, a 380-pixel viewport, damaged input and reopening the saved document in a new process. The browser adapter simulates the project broker and the native sidebar. The signed test and GPUI suites cover those separately.

## Test the Preview install action

This headless test builds a Preview test binary with a pinned local catalog, follows the actual install command, checks the document permission and declines project trust. It runs in an isolated profile.

```sh
(
  set -eu
  umask 077
  dir=$(mktemp -d "${TMPDIR:-/tmp}/cassini-preview.XXXXXXXX")
  trap 'rm -f "$dir/key" "$dir/JDE-Cassini.jdemod" "$dir/JDE-Cassini.jdemod.json" && rmdir "$dir"' EXIT
  (cd native && cargo build --locked -p jde-modules --bin jde-module)
  tool="$CARGO_TARGET_DIR/debug/jde-module"
  JDE_MODULE_PUBLIC_KEY=$("$tool" keygen "$dir/key")
  export JDE_MODULE_PUBLIC_KEY
  "$tool" pack modules/cassini/module.json "$JDE_CASSINI_BIN" "$dir/key" "$dir/JDE-Cassini.jdemod"
  export JDE_PREVIEW_CASSINI_INDEX="$dir/JDE-Cassini.jdemod.json"
  cd native
  ZED_HEADLESS=1 cargo test --locked -p app --bin rscode --features gpui_platform/runtime_shaders,jde-preview signed_cassini_preview_install_requires_review_and_project_trust -- --ignored --test-threads=1
)
```

## Manual Preview check

Keep the test package and its signed catalog together at an absolute path. Pin the temporary public key and catalog at build time using the same two variables as in the test above. Keep the private key out of the app, source tree and captures. Delete it after signing.

1. Confirm an untrusted project cannot start Cassini. Review the two grants in a disposable trusted project. Confirm an explicit editor association still wins.
2. Open a source file, then a document from Files. Try all four formats. Check Cyrillic text, an image, the table, page navigation and selecting text with the mouse. Paste a short selection into an untitled editor.
3. In Atlas, select a thumbnail, an outline entry and a search match. Bookmark it, change zoom, close the tab and restart the Preview. Reopen Cassini and check the saved position, query, zoom and bookmark.
4. In Spread, check the cover, both sheets and the final page. In Side by Side, check the existing code editor and sash. Rearrange groups and verify returning to Atlas preserves user changes.
5. Try a damaged copy, a modified document and an image-only PDF. Check that warnings do not cover the page. Verify the original four files remain unchanged and that a second project does not inherit the reading list.
