# JDE Preview

The standard JDE build includes the approved interface by default. The `jde-preview` flag isolates the experimental build with its own bundle identifier (`dev.somemedic.jde.preview`), profile (`~/.jde-preview`), and extensions. Numbered profiles from earlier builds stay in place.

[Studio](../../docs/JDE-beta.md#first-run-setup), [Panorama](../../docs/modules.md#browse-modules-in-panorama) and [module links](../../docs/modules.md#work-across-modules) ship in JDE 0.2.0. Use a fresh Preview profile to repeat first-run checks without changing the main profile. Install both endpoints in that profile before testing a link.

## Motion on built-in pages

When you open a page, the heading appears just before the content. The transition takes up to 196 ms. In Guides and the essential settings, the content slides up to 9 pixels over 156 ms to indicate which way you moved between sections. Scrollable areas, tables, and embedded webviews use a fade. When you close a modal, the editor takes focus immediately as the backdrop fades out over 108 ms.

To check the transitions, open Welcome, go to Guides, select a lesson, move to another step, and return to the list. In Settings, switch sections, open Advanced Settings, and close the dialog mid-transition. Repeat with `workbench.reduceMotion` set to `on`. Both reduced motion and high contrast disable these transitions.

## Panorama

The approved catalog uses a wide animated banner and one card for each of the nine built-in modules. The default scene is Cassini. The banner and cards share a clock for the entrance, orbital motion and pointer response. Selecting a card opens a replayable demo. The grid adapts to the editor width and leaves room for three complete rows in a 1,440 × 864 window with the default sidebar. Smaller panes can scroll.

To verify the [catalog](../../docs/modules.md#browse-modules-in-panorama), open **Modules** twice and check that one tab remains. Hover over a card, wait for its scene, open **Details**, replay and dismiss with Escape. Filter by installation status, try an unmatched query and reset. Repeat in Russian and English, with the sidebar expanded and collapsed. Set `workbench.reduceMotion` to `on` to check the still scenes. Switch tabs and return to verify that the filter and scroll position survive. Right-click **Modules** to check the compact menu.

## Build

Set up the [JDE build environment](../../docs/JDE.md) and point `VSCODE_SRC` at the Code-OSS 1.150.0 source tree. Run the commands from the repository root. Choose an unused output path each time you package the app.

```sh
bun port/tools/build-exthost
(cd native && cargo build --locked --release -p app --features gpui_platform/runtime_shaders,jde-preview)
OUT="$PWD/output/JDE Preview.app" bun port/tools/package-app --local --preview
codesign --verify --deep --strict "output/JDE Preview.app"
```

The build flag and the packaging option must match. The packager checks them before copying any files. The local signature lets you run the app on the build machine.

## Built-in pages

With a project open, Welcome lists files from the current workspace. From there you can browse Guides and open an individual lesson. Use the File menu to switch projects. Extension details and What’s New open in tabs. By default, Keyboard Shortcuts, Profiles, and Workspace Trust open over the project. Process Explorer opens in a separate window.

In Restricted Mode, click the shield on the left of the status bar to review folder trust. Hover over the shield for a brief explanation. If you hide the status bar, the warning stays at the top by default. Moving the warning does not grant the project permission to run code.

To check the built-in pages, set `JDE_TEST_SERVICES=1` when running `capture_workspace_acceptance`. Run it once with `JDE_TEST_LOCALE=ru` and once with `JDE_TEST_LOCALE=en`, using a separate screenshot directory for each run. Add `JDE_TEST_LARGE_UI=1` to test the system font at 18 pixels. These tests use a temporary Orbit project and isolated storage.

For a frame-by-frame check, set both `JDE_TEST_SERVICES=1` and `JDE_TEST_SERVICE_MOTION=on`. Repeat with `JDE_TEST_SERVICE_MOTION=reduced` and a new output directory. The test compares the first frame of each transition with the frame 260 ms later. The frames should differ with motion on and match with reduced motion. At a window width of 1,152 points, the test also captures intermediate frames at 1/60-second intervals on the internal animation clock. These screenshots verify rendering. They do not measure the display frame rate.

## Settings and sidebars in Preview 15

With a project open, press ⌘, to open the essential settings over the editor. On the left, you can change the theme, font, text size, word wrap, indentation, auto save, and formatting. If you choose to save after a delay, an interval selector appears next to the setting. Use the top row to set the scope. A code sample with five theme buttons appears on the right. In narrow windows, the sample moves below the form.

The Editor, Files, Terminal, and Window tabs give you access to common settings in the same dialog. To change the interface font, select For Me and open Window. Choose JDE Halo Sans, the system font, or an installed typeface. The size ranges from 12 to 18 pixels and defaults to 14. The code editor and terminal have separate font settings. JDE stores the interface settings in `jde.ui.fontFamily` and `jde.ui.fontSize`.

The color theme lists should contain only Moon Dust, Eclipse, Sea Foam, Frost, and Evergreen. Check the Command Palette and the settings for automatic light and dark theme selection as well. Evergreen includes a snow toggle. To close a dropdown, press Escape, click the field again, or click outside it. Use the arrow keys and Enter to make a selection with the keyboard.

Search covers the entire catalog. Advanced Settings opens the full catalog in the same dialog. Back to Essentials restores the original query and selected setting. Closing the dialog returns focus to the workspace.

Open the secondary sidebar and drag the magnifying glass from the left activity bar into it. Files and search results should now be visible side by side. Drag the Search tab back to restore its original position. In Testing, narrow the sidebar and check that the button label wraps and the button grows to fit it. Hover over the tabs on either side of the active tab, one at a time.

## Title bar in Preview 11

The title bar in the main macOS window is 48 points high. The File menu opens files, folders, workspaces, and recent projects. Save, Save As…, and Save All use the current editor and its usual pre-save checks. The macOS system menu remains available.

As the window narrows, the rightmost menu items move into the overflow menu (…). At the minimum width, File moves there too. Use the arrow keys to switch menus and Escape to close the menu and restore focus. In a short window, you can scroll through long menus.

## How to verify the interface

Open a Git repository and check the project name and branch at the top. The second button on the left opens a search across file contents. The field in the middle of the title bar opens a picker for files and search modes, including the Command Palette. In the default layout, Explorer extends down to the status bar and the terminal opens below the editor. To check the compact layout, narrow the window to 1,152 points. Repeat with two files of the same name in different folders, two editor groups, and the panel moved to a different position.

Open a folder containing a source file and show the integrated terminal. A new profile uses Moon Dust. In the Command Palette, select Color Theme and type JDE. The other options are Eclipse, Sea Foam, Frost, and Evergreen. Evergreen has interactive decorations and snow.

You can switch color themes, Aurora file icons, and Pebble interface icons independently. The built-in `jde.jde-design` extension sets defaults through `configurationDefaults`. Explicit user and project settings take precedence. To test Halo Mono ligatures, enable `editor.fontLigatures`. Ligatures are off by default.

## Startup and the empty window

Start Preview without arguments using a clean profile. Liftoff lasts 4.4 seconds. Press Space or Escape to skip it. Station lets you open a project, create a file, or clone a repository. Use Tab and the arrow keys to move focus between actions and Enter to run the selected action. If you have recent projects, Station shows up to three entries and a link to the full history. In an empty window, close the Settings tab or a new file to return to the project picker.

When you open a path or restore a session, you can use the editor immediately. The 400 ms Return animation marks session restoration. Close all tabs in an open project to see Horizon. The background pauses while you search or select a command. Enable `workbench.reduceMotion` to go straight to static frames.

## Evergreen

Select Evergreen manually. Move the pointer near the string lights, resize the terminal, and select text under the falling snow. Turn off Falling Snow (`jde.winter.snow`) in user settings. Accumulated snow should disappear while the decorations stay in place. Check that the setting survives a restart, then switch themes and test the reset action. Hiding the window stops the snow timer.

## Settings and About JDE

Press ⌘, to open Settings and look up `editor.fontSize` by ID, Russian description, or original English text. Select the row to see the effective value, its source, the default value, and the available editing options. Use `@lang:rust` to filter by language. Test resetting the value and editing it in JSON. If the JSONC is invalid, keep the original file so you can correct it. The workbench continues to use the last valid version if one is available.

The catalog contains 2,151 verified settings keys for macOS with the bundled extensions. The list also accounts for language-specific blocks and active extensions. Unknown keys use a fallback icon and the extension’s own translations. In About JDE, click the version to copy it to the clipboard.

In Window, change the interface font and try sizes from 12 to 18 pixels. Check that menus, the sidebar, tabs, and headings update without a restart, then reset the settings. The editor and terminal fonts are configured separately.

## Motion and search

Open the Command Palette with ⇧⌘P and close it with Escape. Check that you can reverse the transition halfway through, type from the first frame, and regain focus in the editor when the palette closes. Use ⌘P to pick a file, ⇧⌘F to search the project, and ⌘F to search the current document. If there are no results, Vesper starts looking around after 420 ms. For longer waits, an animation starts after 1.2 seconds. Search and indexing use Scanner. General operations use Constellation and occasionally Orbit. Repeat with `workbench.reduceMotion` set to `on`.

## Git and completion feedback

Use a test repository with commit history. Select a change, draft a commit message, expand the diff to full width, return to the changes, and open the history. Check the diff against the first parent and verify that the draft, staging area, and terminal panel remain intact.

“Signature × Companion” marks a confirmed save. “Docking” signals completion of a background task. “Catch!” plays after a regular build. “Flip” plays after a build lasting at least a minute or a successful run of the full test suite. Compare these with a canceled build and a failed build.

## Terminal and saving

On macOS, press Control and the physical backtick key to show or hide the terminal. Add Shift to create a new terminal. To split the current terminal, use the button with two panes. Tooltips reflect custom keybindings. Halo Mono uses a 13-pixel font with a 20-pixel line height in the terminal and a 14-pixel font with a 21-pixel line height in the editor. Enable terminal ligatures with `terminal.integrated.fontLigatures.enabled`. When `terminal.integrated.customGlyphs` is on and acceleration is available, the terminal draws box and block characters on the cell grid.

Start a process in each pane and a build task in the background. Move the panel to the right, then to the left, then back to the bottom. Terminal panes stack vertically in a side panel and sit side by side in the bottom panel. Switch tabs, themes, and interface languages, then resize the window. Check input and scrolling in both panes. Changing the language updates the built-in interface immediately. Extensions pick up the new locale on the next launch. Run the following command in zsh to check glyph rendering.

```sh
printf '╭─┬─╮ ╔═╗ ▀▁▂▃▄▅▆▇█ ❯ ∅ ❄ е́ 界 🚀 => != === Z\n│ │ │ ║█║\n╰─┴─╯ ╚═╝\n'
```

Use temporary files to test saving. Open and edit two files, then replace the contents of the first file on disk with a string of the same length. With the default conflict policy, a save should leave the external version on disk, keep both edits in memory, and display a message with actions you can take. Separately test canceling Save As, a formatter failure, reopening a file, and external conflicts for both a notebook and a saved search. Remote file providers confirm writes through their own APIs. The local content check does not apply to them.

## Workbench screenshots

On macOS, `native/crates/app/src/workbench/preview_frames.rs::capture_packaged_workbench` renders the workbench offscreen with GPUI and Metal. It uses resources from the packaged app and a temporary project with Git and terminal test data. Use a fresh frame directory for each run and a separate process for each language.

```sh
export JDE_TEST_APP_ROOT="$PWD/output/JDE Preview.app/Contents/Resources/app"
for locale in ru en; do
  export JDE_TEST_LOCALE="$locale" JDE_TEST_FRAMES="$PWD/output/preview-15/frames-$locale"
  (cd native && cargo test --locked -p app --features gpui_platform/runtime_shaders,screenshot,jde-preview -- --ignored --test-threads=1 capture_packaged_workbench) || break
done
```

The test saves 64 frames per language at 2× scale, including views of two terminals in all five themes. At both window sizes, it checks the default layout, a hidden panel, moving the terminal to the right and back, two editor groups, and search across file contents. The test freezes transitions at a specific point so you can compare intermediate frames. Screenshots of completion feedback show preset states. Separate tests cover actual saves and task completion. Check the system window controls and external processes separately in the app.

To test dropdown menus separately, set `JDE_TEST_MENUS=1` and point `JDE_TEST_FRAMES` at a fresh directory. In the command above, change the filter to `capture_workspace_acceptance`. The test captures the workbench, the File menu, and the overflow menus at widths of 1,440 and 1,152 points.

To test the buttons in the Files header, set `JDE_TEST_FILES_HOVER=1` for `capture_workspace_acceptance`. The test moves the pointer over each of the five buttons in turn, then out of the panel. It checks the background around all five icons in every frame.

To check Preview 15, use the `capture_workspace_acceptance` filter with `JDE_TEST_DETAILS=1` and a separate output directory for each language. The test saves eight frames per window size. It checks both settings views, the theme list, closing the list, selecting a theme with the mouse, and reading the saved value back.

## Assets

The package includes the Fusion A logo, JDE Halo 0.901, and Pebble and Aurora 1.1. The app loads fonts within the process. The archive retains the attribution notices and the MIT license for the GitHub Linguist data. The files in this directory and the JDE source tree are enough to build the package.

You can verify the themes and archive checksum immediately after cloning.

```sh
python3 -B port/preview/themes/generate.py --check
(cd port/preview && shasum -a 256 -c Halo-Aurora-Pebble.sha256)
```

To compare the settings translations and icons against the original mockups, you need the local `.omx/design/JDE-Gallery-02/kits/Settings-04/source` directory. Git ignores this directory. The repository already includes the generated `native/crates/app/src/settings_editor/ru.json` and `port/preview/settings/pebble.tsv` files.

```sh
python3 -B port/preview/settings/translations.py --bundle 'output/JDE Preview.app' --check --audit
node port/preview/settings/glyphs.cjs --check
```

To update the archive from the approved sources, you need the local `.omx/design/JDE-Gallery-02` and `.omx/design/JDE-Icons-1.1` directories. Run `python3 -B port/preview/assets.py --freeze` to rebuild the archive and its checksum. Review changes to both files together.

The `animation/*.frames` bundles contain offsets and independent transparent WebP frames. To export them again, `node port/preview/animation/export.cjs` uses the local scene sources, Chromium, and playwright-core. GPUI renders the frames at runtime.

Vesper’s 12-second loop on Station contains 1,440 poses. The exporter samples the original motion at 120 poses per second. The actual frame rate depends on the display and system load. JDE prepares up to four frames ahead in the background. If decoding falls behind, the last available pose stays on screen while the scene clock keeps running. With reduced motion enabled, the actions are available immediately.

## Preview 10 checks

For workbench actions and search, use the `preview_actions_tests`, `preview_search_`, and `preview_conflict_` filters. Enable `jde-preview`, `screenshot`, `gpui/inspector`, and debug assertions for the app and GPUI. In the project test, the macOS title bar receives two folder names and data from a test Git provider. The save conflict test changes the file on disk again before responding to the prompt. By default, pressing Enter in the confirmation dialog cancels the discard operation.

For screenshots, run `capture_workspace_acceptance` and `capture_panels_acceptance` separately with `--ignored --test-threads=1`. Each test uses a fresh `JDE_TEST_FRAMES` directory and bundled resources from `JDE_TEST_APP_ROOT`. Simulated terminal and Git provider messages let you check the panel without starting a shell or accessing personal repositories. The M, F, Escape, and R controls apply only to the gallery.

In a release build with the inspector off, run `station_scene_frame_time` to measure background frame preparation at 1/120-second intervals. Run `scroll_packaged_large_files` separately to check actual scroll offsets. The tests record scene preparation time and time spent waiting for background tasks separately. Measuring the displayed frame rate and dropped frames requires an active window.

## Stage 09 checks

The tests `traveller_misses_do_not_decode_in_paint_and_lookahead_is_bounded`, `scroll_highlights_index_disordered_providers_and_folded_rows`, and `minimap_scroll_does_not_force_tokenization_to_a_distant_line` cover decoding delays, highlight lookup in folded rows, and limits on minimap work. To check element bounds in an optimized build, enable the GPUI inspector with debug assertions. Keep the inspector off when measuring frame times.

To compare scrolling performance, run `workbench::scroll_frame_time::editor_scroll_frame_time` in the release profile. It sends 600 mouse wheel events and checks the document offset. The test uses NoopTextSystem. Measure the window refresh rate separately with the window active on the same display.

GPUI menus, quick picks, dialogs, and popovers share styles from `native/crates/app/src/workbench/floating.rs` (`surface` and `row`). System windows and third-party webview content keep their own styles.

The startup scene layers live in `port/preview/sky`. To export them again from the approved gallery, run `node port/preview/sky/export.cjs`. The app ships with the exported assets. To check only the scenes from stages 07–08, set `JDE_TEST_ENTRY_ONLY=1` when running `capture_packaged_workbench`.

The `scroll_packaged_large_files` test in `native/crates/app/src/workbench/preview_frames.rs` accepts the same `JDE_TEST_APP_ROOT` and `JDE_TEST_FRAMES` variables as `capture_packaged_workbench`. Run it separately with a fresh screenshot directory. It verifies scrolling and returning to the original position in 10, 50, and 100 MiB documents. It also checks scrolling in Evergreen with snow on and off. The `traveller_streams_a_full_loop_and_changes_refresh_cadence` test checks the order of the poses using a controlled GPUI clock.
