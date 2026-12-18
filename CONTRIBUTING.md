# Contributing to JDE

[JDE — Just Development Environment](README.md) is a Rust editor built with [GPUI](https://www.gpui.rs). The editor and workbench live in `native/`. Build tools, compatibility notes and patches live in `port/`. JDE uses Code-OSS 1.150.0 as its compatibility reference. The extension host runs in a separate Bun process.

Fork [SomeMedic/JDE](https://github.com/SomeMedic/JDE), make your changes on a branch and open a pull request against `master`. Follow the [JDE Code of Conduct](CODE_OF_CONDUCT.md). Use the [issue templates](https://github.com/SomeMedic/JDE/issues/new/choose) for bugs and feature requests. Report potential vulnerabilities privately through the [security policy](SECURITY.md).

Write project documentation in English. For user-facing changes, keep the English and Russian interface translations in sync.

## Setup

Follow the [macOS build instructions](README.md#build-jde-on-macos) for the toolchain and the Code-OSS checkout. The repository test wrapper also uses [cargo-gc](https://cargo-gc.leostera.dev) 0.2.0 to limit the size of `native/target`. Install it with `cargo install cargo-gc --version 0.2.0 --locked`.

Keep the Code-OSS checkout in `upstream/` or the directory named by `VSCODE_SRC` unchanged. Put upstream changes in `port/patches/` and JDE product settings in [port/product.json](port/product.json). The extension host build applies the patches to a copy. After changing either, rebuild from the JDE repository root.

```sh
bun port/tools/build-exthost
(cd native && cargo gc build --locked --release -p app --features gpui_platform/runtime_shaders)
```

For a first macOS bundle, see the prerequisites in [package-app](port/tools/package-app). With the default output path, launch the packaged editor with `open native/target/JDE.app`. If you already have a trusted JDE bundle, follow the [local rebuild and verification steps](docs/JDE.md#how-to-reproduce). The [Linux packaging script](port/tools/package-linux) lists its own options.

## How the code is built

- [ARCHITECTURE.md](ARCHITECTURE.md) is the map: the crates, the processes, the path of a key and of a frame, and the invariants. Read it first.
- [docs/](docs/README.md) goes one level deeper per area: the [workbench](docs/workbench.md), the [editor](docs/editor.md), the [extension host](docs/extension-host.md) and [testing](docs/testing.md). Its index lists the areas that have no document yet.
- [docs/memory-safety.md](docs/memory-safety.md) has the rules for `unsafe` code and the inventory of every file that has it.
- [docs/performance.md](docs/performance.md) has the budgets, the rules for hot paths and the gates.

## How work is tracked

- `port/ledger.md` and `port/ledger/` are the one source of truth. The Work table holds decisions and milestones with their "done when" checks: the open rows in `port/ledger.md`, the closed ones in `port/ledger/done.md`. The Units table, one file per area in `port/ledger/units`, has one row per upstream folder, with its status, open gaps and the narrowest check that proves it. Search it, it is large: `rg -n '^\| workbench/contrib/scm ' port/ledger/units`.
- `port/notes.md` holds decisions, traps and findings per milestone, reached from the ledger rows.
- A gap leaves its cell, and a row turns `verified`, in the commit that closes it. `bun port/tools/ledger-check.ts` checks that the tables agree.

## The bar for a change

- For compatibility changes, cite the upstream 1.150.0 file and match its behavior, appearance and tests. Record deliberate JDE differences in `port/notes.md`.
- A fix comes with a test that fails without it (`port/tools/cargo-test <name>`).
- Check UI changes against the [accessibility guide](docs/accessibility.md) and review both English and Russian labels. For comparisons with VS Code, use `port/tools/pixel-check` for still windows and `port/tools/ui-pair` for states reached by clicks and keys.
- An `unsafe` block has a `// SAFETY:` comment and its file a row in the inventory of [docs/memory-safety.md](docs/memory-safety.md). `cargo gc clippy --workspace --all-targets --locked -- -D warnings` fails without the comment, `bun port/tools/docs-check.ts` without the row.
- A change to a hot path comes with the numbers of its gate from before and after ([docs/performance.md](docs/performance.md)).
- Start the commit message with the reason for the change. Use trailers such as `Tested` and `Not-tested` to record the checks and any remaining gaps.
- Markdown: one paragraph per source line, no hard wrapping. UI labels use title-style capitalization, as upstream's.

## License

Contributions to JDE are licensed under the [Apache License 2.0](LICENSE.txt). Preserve the attribution and third-party notices in [NOTICE.txt](NOTICE.txt).
