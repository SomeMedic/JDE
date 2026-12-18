# VS Code porting report

These tables come from the original porting ledger. The percentages reflect how the ledger classifies work and how the tooling counts translatable strings. To assess JDE itself, see the [workflow checks](docs/JDE.md#37-workflow-checks).

## Porting status

After changing the ledger, run `bun port/tools/readme-coverage.ts` to refresh the table.

<!-- coverage:start -->
**633 of 633 items done (100%).** 442 of the 442 parts of VS Code 1.150.0 the port covers match upstream 1:1. 156 more parts are left out on purpose. A part is one upstream folder: a feature, a service or a built-in extension; a work item is one row of a milestone's work (Linux, Windows, the uplift). Both are counted from the port's ledger, [port/ledger.md](port/ledger.md) and [port/ledger/](port/ledger).

```mermaid
%%{init: {"theme": "base", "themeVariables": {"pie1": "#2da44e", "pie2": "#d4a72c", "pie3": "#cf222e", "pie4": "#8c959f", "pieStrokeColor": "#ffffff", "pieOuterStrokeColor": "#ffffff", "pieSectionTextColor": "#ffffff", "pieLegendTextColor": "#8c959f", "pieTitleTextColor": "#8c959f"}}}%%
pie showData
    "Matches VS Code 1:1" : 442
    "Works, with open gaps" : 0
    "Work items still open" : 0
    "Left out on purpose" : 156
```

<details><summary>By area</summary>

| What | Matches 1:1 | With gaps | Left out | Done |
|---|---:|---:|---:|---|
| Platform services: files, configuration, keybindings, windows, updates | 69 | 0 | 43 | `████████████████████` 100% |
| Workbench features: debug, Git, terminal, search, settings, extensions view | 73 | 0 | 34 | `████████████████████` 100% |
| Workbench services: editors, views, layout, themes, storage | 67 | 0 | 30 | `████████████████████` 100% |
| Built-in extensions: languages, themes, Git, Markdown, npm | 90 | 0 | 6 | `████████████████████` 100% |
| Extension API: the calls extensions make into the editor | 59 | 0 | 31 | `████████████████████` 100% |
| Editor features: find, folding, suggest, hover, multi-cursor | 57 | 0 | 3 | `████████████████████` 100% |
| Window parts: title bar, activity bar, side bar, panel, status bar | 12 | 0 | 2 | `████████████████████` 100% |
| Extension host: runs unmodified VS Code extensions | 7 | 0 | 0 | `████████████████████` 100% |
| Base library | 0 | 0 | 5 | all left out |
| Whole-app checks: look, memory, no telemetry, Open VSX gallery | 5 | 0 | 0 | `████████████████████` 100% |
| Text editor core: model, view, cursor | 2 | 0 | 2 | `████████████████████` 100% |
| Port-only features: settings import from VS Code | 1 | 0 | 0 | `████████████████████` 100% |
| **All** | **442** | **0** | **156** | `████████████████████` 100% |

"Matches 1:1" means upstream's tests or a named check against VS Code pass. No part works with open gaps.

| Milestone work | Done | Open | Progress |
|---|---:|---:|---|
| M23 Linux | 29 | 0 | `████████████████████` 100% |
| M24 Windows | 36 | 0 | `████████████████████` 100% |
| M21 uplift | 54 | 0 | `████████████████████` 100% |
| M29 uplift | 72 | 0 | `████████████████████` 100% |

</details>
<!-- coverage:end -->

## Localization coverage

JDE ships with English and Russian. This historical comparison of upstream language packs does not measure the completeness of JDE's bundled translations. Counts depend on the Code-OSS and language pack versions. Run `bun port/tools/readme-translation.ts` to refresh the comparison with data from Open VSX.

<!-- translation:start -->
**1534 of 3162 matching UI strings use the display language (48%).** This estimate counts strings in the port that match a `localize` message in Code-OSS 1.150.0. The table shows how many of those strings each of the 13 language packs from Open VSX can translate through the port's localization calls.

| Language | Pack | Translated |
|---|---|---|
| Chinese, Traditional (zh-tw) | 1.148.0 | `█████████░░░░░░░░░░░` 47% |
| Chinese, Simplified (zh-cn) | 1.148.0 | `█████████░░░░░░░░░░░` 47% |
| Japanese (ja) | 1.148.0 | `█████████░░░░░░░░░░░` 47% |
| Korean (ko) | 1.148.0 | `█████████░░░░░░░░░░░` 47% |
| German (de) | 1.148.0 | `█████████░░░░░░░░░░░` 47% |
| French (fr) | 1.148.0 | `█████████░░░░░░░░░░░` 47% |
| Spanish (es) | 1.148.0 | `█████████░░░░░░░░░░░` 47% |
| Russian (ru) | 1.148.0 | `█████████░░░░░░░░░░░` 47% |
| Italian (it) | 1.148.0 | `█████████░░░░░░░░░░░` 47% |
| Brazilian Portuguese (pt-br) | 1.148.0 | `█████████░░░░░░░░░░░` 47% |
| Turkish (tr) | 1.148.0 | `█████████░░░░░░░░░░░` 47% |
| Czech (cs) | 1.148.0 | `█████████░░░░░░░░░░░` 47% |
| Polish (pl) | 1.148.0 | `█████████░░░░░░░░░░░` 47% |
<!-- translation:end -->
