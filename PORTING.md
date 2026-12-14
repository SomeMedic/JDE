# Техническая сверка переноса VS Code

Эти таблицы унаследованы вместе с журналом переноса. Проценты отражают классификацию в журнале и подсчёт переводимых строк. Для оценки готовности JDE используйте [проверки рабочих сценариев](docs/JDE.md).

## Состояние переноса

После изменений в журнале обновите таблицу командой `bun port/tools/readme-coverage.ts`.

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

## Локализация

Подсчёт строк зависит от версии Code-OSS и языковых пакетов. Команда `bun port/tools/readme-translation.ts` обновляет этот раздел с данными Open VSX.

<!-- translation:start -->
**1534 of 3162 UI strings of the port go through the display language (48%).** The port takes its translations from the language packs of the 13 languages VS Code 1.150.0 ships, the latest on Open VSX. The rest of the UI shows English in every language. A UI string is a string the port shows that equals one of upstream's `localize` messages.

| Language | Pack | Translated |
|---|---|---|
| 中文(繁體) (zh-tw) | 1.148.0 | `█████████░░░░░░░░░░░` 47% |
| 中文(简体) (zh-cn) | 1.148.0 | `█████████░░░░░░░░░░░` 47% |
| 日本語 (ja) | 1.148.0 | `█████████░░░░░░░░░░░` 47% |
| 한국어 (ko) | 1.148.0 | `█████████░░░░░░░░░░░` 47% |
| Deutsch (de) | 1.148.0 | `█████████░░░░░░░░░░░` 47% |
| français (fr) | 1.148.0 | `█████████░░░░░░░░░░░` 47% |
| español (es) | 1.148.0 | `█████████░░░░░░░░░░░` 47% |
| русский (ru) | 1.148.0 | `█████████░░░░░░░░░░░` 47% |
| italiano (it) | 1.148.0 | `█████████░░░░░░░░░░░` 47% |
| português (Brasil) (pt-br) | 1.148.0 | `█████████░░░░░░░░░░░` 47% |
| Türkçe (tr) | 1.148.0 | `█████████░░░░░░░░░░░` 47% |
| čeština (cs) | 1.148.0 | `█████████░░░░░░░░░░░` 47% |
| polski (pl) | 1.148.0 | `█████████░░░░░░░░░░░` 47% |
<!-- translation:end -->
