# Russian resources for JDE

The base catalog comes from [Microsoft vscode-loc, Russian language pack 1.148](https://github.com/microsoft/vscode-loc/tree/8f05b2d576e6f40c77fd6b4c9750774fe57adbff/i18n/vscode-language-pack-ru). The [MIT notice](LICENSE.md) accompanies the resources in the repository and as `LICENSE-vscode-loc.txt` in the application.

- `main.i18n.json` is the original workbench catalog. `native/crates/app/build.rs` uses `compile_russian` to match its keys against the checked-out Code-OSS sources and compile sorted tables. Russian startup needs no download or workbench JSON parse.
- `extensions.json` contains the Russian `contents` objects of the bundled extensions, indexed by lowercase extension ID. JDE supplements these for the bundled versions, including PDF preview, Markdown, and literal labels of manifests without translation keys. The extension host receives the same `contents.bundle` structure as in Code-OSS.
- [JDE additions](../../crates/app/i18n) cover native controls, corrections, and newer commands. Each `*.ru.json` maps an English literal or a contextual `vs/module#key` to its Russian translation. Shared literals go in `common.ru.json`. Keep `{0}` placeholders, setting keys, markup, links, and keyboard shortcut references intact.

Use `nls::tr` for a static UI label, `nls::format` for indexed parameters, and `nls::localize_key` or `nls::localize_in` where context matters. Never run arbitrary paths, user content, command IDs, terminal output, or extension-supplied strings through the literal dictionary. Changes to labels must preserve the underlying values used for execution and persistence.

During a Code-OSS upgrade, refresh the upstream catalogs together, review JDE overrides and extension IDs, and run the Russian coverage tests and the English regression suite. The tests in `native/crates/app/src/nls/tests.rs` check command and menu coverage, nonempty core setting descriptions and numbered arguments in JDE's literal translations. They cannot assess linguistic quality or discover every unmarked literal in Rust. Review the language picker, long dialogs, navigation, settings and file operations visually in both languages.
