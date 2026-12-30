# JDE roadmap

**Just Development Environment** should be fast and useful out of the box. You can set it up for backend work with containers and databases, add an integrated browser for frontend development, or keep just the editor and its core tools.

[Next steps](#next-steps) · [How JDE works](#how-jde-works) · [Installing modules](#installing-modules) · [First launch](#first-launch) · [Ten modules](#ten-modules) · [Release checks](#release-checks)

## Where we are today

**[JDE 0.1.10, build 16](CHANGELOG.md) is the current stable release for Macs with Apple silicon.** The main build includes the workbench, built-in pages, an extension marketplace with 34 curated collections, five themes, configurable fonts, and an interface in English and Russian. JDE uses the main JDE profile. [Preview](port/preview/README.md) keeps its profile separate. The [architecture guide](ARCHITECTURE.md) describes the current implementation.

We’re testing [installation from a disk image, offline startup, manual updates, and rollback](docs/JDE-beta.md). The goal is to open a local project, edit code, run a test, review changes in Git, and pick up where you left off after restarting JDE. The [37 workflow checks](docs/JDE.md#37-workflow-checks) cover these scenarios and document their limitations. We’ve deferred Developer ID signing, Apple notarization, testing on a second Mac, and the Windows build.

**Agreed goals** include a standalone core IDE, ten modules available as separate downloads, a choice of tools on first launch, and first-party extensions and modules written in Rust wherever practical. Our priority platforms are macOS and Windows.

**The proposed plan** sets out the order of work and the criteria for completing each phase. We may refine module names, the scope of each module’s first release, the package format, and protocol details as we test prototypes. Dates and version numbers for future releases are still open. Voyager, Apollo, Kepler, Hubble, Pioneer, Buran and Mission are available as separate downloads.

Since 0.1.5, JDE has used [new module names](docs/modules.md#updating-existing-modules) while keeping the same profile data and publisher identities.

## Next steps

| Phase | Work | How we’ll verify it |
| --- | --- | --- |
| 1. Stabilization | Test how the editor, terminal, Git, debugger, and extensions work together in JDE. Measure editing latency in large files separately. | Reproduce a typical workday. Check typing, undo, session recovery, and saving when changes conflict. Compare behavior with and without the relevant SDKs installed. |
| 2. JDE identity | The main build uses the JDE application name, the `jde` command, the `~/.jde` profile, and its own product version. | Check names in Finder, the UI, the CLI, and error reports. Verify that upgrades and rollbacks preserve the profile, projects, and extensions. |
| 4. Modules and SDK | JDE includes a per-profile module manager, signed catalogs, [Rust SDK and protocol v1](docs/modules.md). | The test packages exercise installation, invocation, upgrades, rollback and removal. The signed workbench probe checks that a crash preserves a draft and terminal history. |
| 6–11. Optional tools | Voyager, Apollo, Kepler, Hubble, Pioneer, Buran, [Mission](#mission), [Horizon](#horizon--browser) and [Cassini](#cassini--document-viewer) are available. | Test each module alone, together and after uninstalling it. Keep core workflows available offline. |
| 8. Vesper AI, deferred | Keep the agent planned for later, without a new target date. | Resume with provider integration, context review, proposed edits, permission controls and cancellation checks. |
| 5. First launch, macOS Preview | Studio lets users set up JDE before choosing a project. | Complete setup offline without an account. Test Skip, review edits, permission denials, both languages, reduced motion and the next launch. |
| Cross-module workflows, macOS Preview | [Link resources to Mission tasks](docs/modules.md#work-across-modules-in-macos-preview), create branches in Apollo, move from Buran to the data tools or Horizon, prepare requests in Voyager and inspect remote containers through Pioneer. | Check first and repeated opens, changed projects, disabled tools, stale links, canceled actions and SSH disconnection. |
| 3. Standalone Vesper, deferred | Move editor and project operations behind explicit interfaces independently of UI work. | Open, edit and safely save a file after an external change from a small program without the JDE window. |

Phase numbers are stable references. The table follows the current order of work. JDE ships the module manager. Voyager is the first of ten planned optional tools.

### Current interface work

Welcome, guides and walkthroughs, Settings, Profiles, Keyboard Shortcuts, Workspace Trust, extension details, What’s New, and Process Explorer share the same [motion guidelines](port/preview/README.md#motion-on-built-in-pages). Transitions help users distinguish entering a section, opening a detail view, and going back. Redrawing a page, typing in a search field, or scrolling should never replay its entrance animation.

We test rapid back-and-forth navigation, switching tabs during a transition, closing a view with Escape, scroll position, focus retention, and keyboard access. With reduced motion enabled, each state should remain clear without animation. Decorative effects must never delay an action.

### Renaming and compatibility

Existing projects can still use settings in `.rscode`, `.vsrustium`, and `.vscode`. New configurations use `.jde`. The internal Cargo target retains the name `rscode` for compatibility with build scripts. Users can [migrate selected settings](docs/JDE.md#version-and-profiles). We preserve the original copyright notices, [license terms](LICENSE.txt), [upstream credits](NOTICE.txt), and links needed to maintain the port.

## How JDE works

| Component | Responsibilities |
| --- | --- |
| JDE core | Files and projects, editing, search, the terminal, basic Git operations, tasks and tests, debugging, settings, and extension management. Development builds for macOS include the module manager. |
| Vesper | The Rust engine behind the editor and workspace. We plan to make it usable independently of the JDE application. |
| Halo | The GPUI-based graphics engine handles rendering, UI components, themes, typography, and motion. |
| Extensions | We maintain compatibility with the VS Code API and run extensions in a separate process. We plan to develop first-party Rust extensions for popular languages and tools over time. |
| Modules | Standalone tools with their own features, UI, settings, and release cycles. The base distribution excludes their packages. |

Vesper is also the name of the astronaut who will represent JDE’s AI agent. The mascot comes with the core UI and works without an AI model or an account.

**Core workflows remain available without optional modules.** You can review changes and commit without Apollo, run builds and tests without Mission, and use embedded extension views without Horizon. You can work on any project without enabling Vesper AI.

We’re considering Python, JavaScript, TypeScript, Rust, Go, Kotlin, Swift, and Dart for our first language extensions. Usage and gaps in existing support will determine priority. Before replacing an extension, we’ll open a project and check syntax highlighting, diagnostics, code navigation, formatting, and the run and debug workflows available for that language. We’ll also check that the same language server never starts twice.

## Installing modules

The [module guide](docs/modules.md) covers the macOS manager introduced in Beta 4. A clean profile starts without catalog sources, downloaded packages or module processes.

1. **Discovery.** Select **Install Voyager** in a build with the publisher key to use the signed catalog attached to that JDE release. For other publishers, add a local or HTTPS catalog and its independently verified Ed25519 public key. JDE shows the publisher key, version, package size, dependencies and permissions before installation.
2. **Installation.** The manager checks the signed manifest, digest, platform, CPU, protocol and JDE version. It stages the new generation before committing a profile change.
3. **Activation.** An explicit command launches a sandboxed process for one invocation. The host relays progress, prompts, cancellation and the final result.
4. **Recovery.** A crash ends the invocation. The next command starts a fresh process. Tools must reconcile any uncertain side effects before offering to retry.
5. **Maintenance.** Users review new permissions, update independently of the editor and can switch back to the previous version. On removal they choose whether to retain profile data.

### JDE Module SDK contract

- **Communication.** Protocol v1 uses bounded JSON messages over anonymous pipes. Handshake, cancellation, progress, typed requests and replies are independent of the Rust compiler ABI.
- **Shared UI.** The workbench owns commands, shortcuts, settings, input dialogs, lists and message, panel or read-only tab results. Interactive modules can open an isolated offline WebView and exchange JSON messages. Modules supply English and Russian strings.
- **Project access.** The broker checks trust and separate permissions for reading, writing, HTTPS, approved tools and named connections. Test isolation independently on each operating system.
- **Credentials.** On macOS, the broker retrieves an origin-bound token from Keychain. Keep secrets out of module arguments, settings, messages and output.
- **Integration.** Check command availability and handle missing peers. Delegation cannot expand permissions or borrow another module's credentials or tools. JDE never downloads a missing peer automatically.
- **First-party Rust packages.** The sample and test probe are separate Rust executables. Document every production tool's engines, drivers, services and licenses when building that tool.

## First launch

The macOS Preview shows **Studio** on the first empty launch after Liftoff. It fills the existing window and keeps the macOS window controls available. Opening a specific project, restoring a session or using `--skip-welcome` bypasses setup. Existing profiles keep their settings.

| Step | Choices |
| --- | --- |
| Welcome | Choose English or Russian. Start setup or skip directly to Station. |
| Editor | Preview the five JDE themes, change the code font size and toggle the minimap. |
| Extensions | Search the twelve suggestions, select a Web, Backend or Mobile bundle, or choose individual extensions. |
| Modules | Preview and independently select any of the nine tools in Panorama. |
| Review | Edit any choice, then apply the settings and request installation of the selected tools. |

The visual previews run locally. Every optional package starts unselected. Hovering changes only the preview. Skip discards the pending choices. Users can finish without downloading anything or signing in.

After confirmation, Station opens and the standard installers handle selected packages. Extension publisher checks and individual module permission reviews still apply. Installing a module here does not run it or grant trust to a project. Users can revisit their preferences in Settings and manage packages through Extensions and Panorama.

## Ten modules

### Phase 6. JDE API · Voyager

[Voyager](modules/orbit/README.md) 0.4.1 builds separately from the editor and has its own Rust workspace in this repository. It includes HTTP, GraphQL, socket and streaming transports, gRPC, message brokers, MCP, data requests, collections, environments and response checks. This version includes nested collections, a sandbox for approved scripts, response visualizations, local mock servers, bounded loopback load tests and a [terminal runner](modules/orbit/CLI.md). The module guide lists protocol limits, remaining compatibility gaps and release prerequisites. The editor provides the shared Modules menu and a per-profile optional pin. A first-launch picker remains deferred until more tools are ready.

**Acceptance test.** Create a request to a local service, use an environment variable, check the response, and save the collection. Run it again in another profile with that profile’s keys. Verify that exporting the collection leaves secrets in the original profile.

### Phase 7. JDE Git · Apollo

**[Apollo 0.1.1](modules/relay/README.md) is an optional module for JDE 0.1.10.** The compact interface keeps the project tree in JDE, details on the left and changes with the commit draft on the right, with one-pane navigation in narrow windows. It covers repository setup, branches, partial commits, history editing, conflicts, stashes, tags and pull requests. The built-in Git tools and the module use the same index and working tree. Disposable-repository, signed executable, localization and browser interaction checks cover the implemented paths; [operating limits](modules/relay/README.md#operating-limits) and live hosting/account validation remain explicit. Full GitHub Desktop parity is a continuing goal.

**Acceptance test.** Create a branch from a task or by hand, split changes into two commits, resolve a conflict, push the branch, and open a pull request. Disable the module with work still in progress and continue using the built-in tools.

### Phase 8. Vesper AI

**Deferred.** The AI agent remains planned for a later stage, without a new target date.

**Inspired by Codex and Claude Code.** Vesper will support project chat, context retrieval, proposed edits, diff review, and running commands and tests with permission. For Codex, we plan to integrate with Codex App Server and use the standard ChatGPT OAuth flow to sign in to an OpenAI account. Adapters for other providers will let you bring your own key (BYOK). Available features will vary by provider.

**Acceptance test.** Choose a provider, inspect the context that will be sent, get a proposed fix, accept some of the changes, and authorize one test run. Cancel the next command, verify that your own edits are intact, and sign out.

### Phase 9. Data tools

The SQL and NoSQL modules will share components for choosing connections, storing credentials, displaying results, and canceling queries. Users will be able to install them independently. We’ll add support for specific engines and drivers as needed.

#### Kepler SQL workspace

**[Kepler 0.1.1](modules/strata/README.md) is an optional module for JDE 0.1.10.** The approved interface is **Navigator**, concept 1, in its entirety: the shared database explorer on the left, SQL above and results below, integrated into the JDE workbench.

**Approved connection design.** One modal over the Navigator workbench covers database engine selection, connection parameters, SSH/TLS, and connection testing. The approved set includes successful testing and recovery from a TLS certificate hostname mismatch, with separate save-only and save-and-connect actions.

**Approved table and transaction design.** Table structure shows fields, types, defaults, keys, and foreign-key details in the shared workbench. Data editing distinguishes local drafts from executed, uncommitted changes. The approved flow includes SQL review, an open transaction with explicit commit and rollback actions, a committed state, and rollback confirmation with session context.

**Approved relations and plans.** The shared workbench includes field-level ER links with a selected-constraint inspector, and estimated/actual execution plans with map, tree and JSON views. EXPLAIN ANALYZE requires explicit confirmation because it executes the SQL. Estimated cost is never presented as elapsed time.

**Scope.** The goal is a full pgAdmin replacement for PostgreSQL inside JDE, with support for other SQL database engines as well. The independent Rust implementation covers the approved workbench and includes adapters for PostgreSQL, MySQL, MariaDB, SQLite, SQL Server and Oracle. The [Kepler guide](modules/strata/README.md) records limits, access and engine-specific requirements. The [verification report](modules/strata/VERIFICATION.md) lists the engines tested against live servers and the remaining coverage gaps.

**Inspired by pgAdmin 4 and DataGrip.** The module supports browsing schemas, tables, and relationships, editing SQL, viewing query history and execution plans, managing transactions, editing data, and performing administrative tasks within the user’s permissions.

**Acceptance test.** Open a read-only connection, inspect the schema, and retrieve the first page of a large result set. On a test database with write access, edit a row, review the expected changes, and roll back the transaction. Verify that you can cancel a long-running query.

#### Hubble NoSQL workspace

**[Hubble 0.1.2](modules/nexus/README.md) is an optional module for JDE 0.1.10.** Its MongoDB and Redis navigator shares the primary sidebar with the file explorer. The [verification guide](modules/nexus/VERIFICATION.md) covers the standalone module and its JDE integration. The signed release package is a separate download.

The [Hubble mark](port/preview/icons/pebble/nexus.svg) uses the same theme tint as the other modules in the sidebar and editor tabs.

**Approved interface.** One shared navigator follows the active database and collection. Documents opens by default with a table and a nested field inspector. Console pairs a query editor with tabular results and a chart. Aggregations offers a step-by-step pipeline builder, code view and result preview. Redis has a separate key browser with type-specific values and time to live (TTL).

**Acceptance test.** Filter a large collection without loading it in full, run an aggregation, and compare a document before and after editing. For Redis, browse keys in batches and verify that changing a value preserves the specified TTL.

### Phase 10. Remote development and containers

#### Pioneer · Remote development

**Approved identity.** Pioneer uses the [Beacon mark](port/preview/icons/pebble/pioneer.svg) (Маяк, concept 02). The rounded P surrounds a single signal point. The mark inherits the same theme colors as Voyager, Apollo, Kepler and Hubble in the module menu, sidebar and tabs.

**Approved workspace.** Concept 02 (Station) provides the shared server navigator, overview, live metrics and remote projects. Concept 01 provides the terminal tabs, favorite commands and port dock. Concept 03 (Bridge) places the local project beside the remote SFTP browser and keeps transfers in a single queue. All three views use the same SSH session and identify its host.

**Current scope.** [Pioneer 0.1.0](modules/pioneer/README.md) is available for JDE 0.1.6 and later in the 0.1 series. It covers SSH, SFTP, local port forwarding and editing remote projects. A later phase covers RDP and VNC with optional SSH tunneling.

**Acceptance test.** Connect to a test server, open a remote project, run a build, and reconnect after a network interruption. Test a conflict when saving a remote file. Run a separate remote desktop session.

#### Buran · Containers

**Approved identity.** Buran uses the [Shuttle mark](port/preview/icons/pebble/buran.svg) (concept 01). The orbiter silhouette inherits the theme color in the shared JDE sidebar, module menu and editor tabs.

**Approved workspace.** Concept 02 (Spaceport) opens with a project overview and live metrics. Concept 01 (Dispatcher) groups containers by Compose project and keeps logs, a terminal, inspection and statistics next to the selection. Concept 03 (Connections) shows how the selected services use networks, dependencies, published ports and persistent volumes. All three share the native JDE navigator and one engine selection.

**Runtime.** [Buran 0.1.0](modules/buran/README.md) is available for JDE 0.1.7 and later in the 0.1 series on Apple silicon. It manages a dedicated Colima profile or connects to an existing local Docker Engine. Containers, images, volumes, networks, builds and Compose stay under the user's control. The Windows runtime is a separate milestone.

**Acceptance test.** Use Compose to start a service and a database, open the logs and terminal, restart the service, and verify that the volume data persists. The local verification used a dedicated Colima VM with Docker Desktop closed. Repeat on a Mac without Docker Desktop installed and on other target systems as they become available.

### Phase 11. Tasks, browsing, and documents

#### Mission

**Current scope.** [Mission 0.1.0](modules/mission/README.md) is a personal issue tracker for a trusted local project in JDE 0.1.10. Work offline, bring in a Linear export, and link tasks to files, branches and commits. Team collaboration and a hosted service are outside this milestone.

**Approved layout.** The workbench owns a single navigator. Overview opens Mission Control with a sprint goal, progress, daily agenda and remaining work. Board and List share filters and selection context. Focus opens the task with a checklist, dependencies, comments and code alongside it when the editor has room.

**Approved identity.** Mission uses the [Orbit mark](port/preview/icons/pebble/mission.svg) (concept 02 from the combined Launch and Target designs). A rocket traces an open circle around a check mark. The icon inherits the theme color in the module menu, sidebar and editor tabs.

**Acceptance test.** Create a task offline, add it to a sprint, open a linked file and create a local branch without switching away from the current one. Complete the task, restart JDE and check the board state. Verify that an unrelated project with the same folder name has an empty board.

#### Horizon · Browser

**Approved identity.** Horizon uses the [Transit mark](port/preview/icons/pebble/horizon.svg) (concept 02). A curved path crosses a planet toward a four-pointed star. The mark inherits the theme color in the shared JDE sidebar, module menu and editor tabs.

**Approved layout.** Panorama keeps browser tabs, servers and the library in the shared sidebar. Side by Side puts the running page next to the project editor. Inspector pairs desktop and phone previews with the DOM tree, styles, console, storage and network timeline. All three modes use the same project session.

[Horizon 0.1.0](modules/horizon/README.md) is available as a separate download in JDE 0.1.10. It uses WebKit on macOS with separate browsing data for each project. A signed local interface controls guest views that have no workbench bridge. The [verification guide](modules/horizon/VERIFICATION.md) covers the package, native UI and local browser tests. The inspector shows page-level timings and storage keys. Full Web Inspector protocol support remains outside this milestone.

**Acceptance test.** Open a local site alongside the code, inspect a request and a console error, navigate to the project file, and verify the fix. Confirm that the sign-in session stays in the first profile.

#### Cassini · Document viewer

**Approved identity.** Cassini uses the [Folio mark](port/preview/icons/pebble/cassini.svg) (concept 01). Two open pages frame a four-pointed star. The mark inherits the theme color in the shared sidebar, module menu and editor tabs.

**Approved layout.** Use Atlas as the default, with page thumbnails, outline, bookmarks and search in the shared JDE sidebar. Spread puts the controls below the book and shows a single cover followed by facing pages. Side by Side keeps source code in the left editor group and the document in the right one.

[Cassini 0.1.0](modules/cassini/README.md) is available separately in JDE 0.1.10. It opens PDF, DOC, DOCX and ODT files through a document-only permission. Search, selection, zoom and reading position work locally. Office documents use a paginated preview with a fidelity notice. The module ignores macros, embedded programs and remote resources. See the [verification guide](modules/cassini/VERIFICATION.md).

**Acceptance test.** Open a document in each format containing Cyrillic text, tables, and images. Find a passage and return to it after restarting JDE. Verify that the original files remain unchanged and test how the viewer handles a damaged document.

## Release checks

Release checks for JDE core and the first test packages currently target macOS. We’ll record Windows results separately once work on that platform begins.

| Check | Acceptance criteria |
| --- | --- |
| Clean installation | The base package contains no optional modules and no module processes are running. Users can start work offline without creating an account or downloading any suggested tools. |
| Responsiveness | Compare distribution size, startup, memory usage including child processes, typing, scrolling, and dropped frames on the same projects. Measure JDE core alone, with an installed but inactive module, and with an active module. |
| Data integrity | Crashes, canceled operations, network outages, and updates preserve unsaved documents. Both versions are visible when changes conflict. Reconnecting never duplicates a write. |
| Compatibility | Test upgrading JDE with an older module version installed, installing an incompatible package, rolling back, and uninstalling. Existing extensions and built-in features must continue to work. |
| Accessibility | Test both languages, all five themes, large fonts, keyboard navigation, visible focus, and reduced motion. Follow the [JDE accessibility guidelines](docs/accessibility.md). |
| Platforms | Record builds and completed scenarios separately for macOS and Windows. Each platform must pass its own checks. |

**End-to-end scenario.** A developer creates a branch from a task, starts the services, checks the API and the data in PostgreSQL, asks Vesper to investigate an error, reviews the changes, and commits. Repeat the workflow in a minimal profile and verify that opening the same project does not install tools from the first profile.

After each phase, record the scenarios that passed, the platforms tested, known limitations, and a link to the build or commit under test. For changes to JDE core, follow the [local verification procedure](docs/JDE.md). Use the results to decide how to proceed with the next phase.
