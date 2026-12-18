# JDE roadmap

**Just Development Environment** should be fast and useful out of the box. You can set it up for backend work with containers and databases, add an integrated browser for frontend development, or keep just the editor and its core tools.

[Next steps](#next-steps) · [How JDE works](#how-jde-works) · [Installing modules](#installing-modules) · [First launch](#first-launch) · [Ten modules](#ten-modules) · [Release checks](#release-checks)

## Where we are today

**[JDE 0.1.0-beta.3, build 4](CHANGELOG.md) is in public beta for Macs with Apple silicon.** The main build includes the workbench, built-in pages, an extension marketplace with 34 curated collections, five themes, configurable fonts, and an interface in English and Russian. The beta uses the main JDE profile. [Preview](port/preview/README.md) keeps its profile separate. The [architecture guide](ARCHITECTURE.md) describes the current implementation.

We’re testing [installation from a disk image, offline startup, manual updates, and rollback](docs/JDE-beta.md). The goal for the beta is to open a local project, edit code, run a test, review changes in Git, and pick up where you left off after restarting JDE. The [37 workflow checks](docs/JDE.md#37-workflow-checks) cover these scenarios and document their limitations. We’ve deferred the stable release, Developer ID signing, Apple notarization, testing on a second Mac, and the Windows build.

**Agreed goals** include a standalone core IDE, ten modules available as separate downloads, a choice of tools on first launch, and first-party extensions and modules written in Rust wherever practical. Our priority platforms are macOS and Windows.

**The proposed plan** sets out the order of work and the criteria for completing each phase. We may refine module names, the scope of each module’s first release, the package format, and protocol details as we test prototypes. Dates and version numbers for future releases are still open. All ten modules remain on the roadmap.

## Next steps

| Phase | Work | How we’ll verify it |
| --- | --- | --- |
| 1. Stabilization | Test how the editor, terminal, Git, debugger, and extensions work together in the beta. Measure editing latency in large files separately. | Reproduce a typical workday. Check typing, undo, session recovery, and saving when changes conflict. Compare behavior with and without the relevant SDKs installed. |
| 2. JDE identity | The main build uses the JDE application name, the `jde` command, the `~/.jde` profile, and its own product version. | Check names in Finder, the UI, the CLI, and error reports. Verify that upgrades and rollbacks preserve the profile, projects, and extensions. |
| 3. Standalone Vesper | Gradually move editor and project operations behind explicit interfaces so they can run independently of Halo rendering and the JDE window. | A small test application without the JDE UI uses Vesper to open a project, read and edit a file, handle an external change, and save the result safely. |
| 4. Modules and SDK | Build the module manager, catalog, JDE Module SDK, and protocol for communicating with the core. | Install, invoke, update, roll back, disable, and remove a test package. Force the module process to quit and verify that open documents and terminal sessions remain intact. |
| 5. First launch | Let users choose tools on first launch and revisit that choice in Settings. | Complete setup offline without an account. When choosing packages, review the contents and download size, interrupt installation, and resume later. |
| 6–11. Optional tools | Test the architecture with an API client first, followed by Git and the AI agent. Then add tools for data, infrastructure, and the remaining workflows. | Test each module’s end-to-end workflow on its own and alongside other modules. Repeat the relevant checks after removing it. |

### Current interface work

Welcome, guides and walkthroughs, Settings, Profiles, Keyboard Shortcuts, Workspace Trust, extension details, What’s New, and Process Explorer share the same [motion guidelines](port/preview/README.md#motion-on-built-in-pages). Transitions help users distinguish entering a section, opening a detail view, and going back. Redrawing a page, typing in a search field, or scrolling should never replay its entrance animation.

We test rapid back-and-forth navigation, switching tabs during a transition, closing a view with Escape, scroll position, focus retention, and keyboard access. With reduced motion enabled, each state should remain clear without animation. Decorative effects must never delay an action.

### Renaming and compatibility

Existing projects can still use settings in `.rscode`, `.vsrustium`, and `.vscode`. New configurations use `.jde`. The internal Cargo target retains the name `rscode` for compatibility with build scripts. Users can [migrate selected settings](docs/JDE.md#version-and-profiles). We preserve the original copyright notices, [license terms](LICENSE.txt), [upstream credits](NOTICE.txt), and links needed to maintain the port.

## How JDE works

| Component | Responsibilities |
| --- | --- |
| JDE core | Files and projects, editing, search, the terminal, basic Git operations, tasks and tests, debugging, settings, and extension management. The module manager is planned for phase 4. |
| Vesper | The Rust engine behind the editor and workspace. We plan to make it usable independently of the JDE application. |
| Halo | The GPUI-based graphics engine handles rendering, UI components, themes, typography, and motion. |
| Extensions | We maintain compatibility with the VS Code API and run extensions in a separate process. We plan to develop first-party Rust extensions for popular languages and tools over time. |
| Modules | Standalone tools with their own features, UI, settings, and release cycles. The base distribution excludes their packages. |

Vesper is also the name of the astronaut who will represent JDE’s AI agent. The mascot comes with the core UI and works without an AI model or an account.

**Core workflows remain available without optional modules.** You can review changes and commit without JDE Git, run builds and tests without JDE Tasks, and use embedded extension views without JDE Browser. You can work on any project without enabling Vesper AI.

We’re considering Python, JavaScript, TypeScript, Rust, Go, Kotlin, Swift, and Dart for our first language extensions. Usage and gaps in existing support will determine priority. Before replacing an extension, we’ll open a project and check syntax highlighting, diagnostics, code navigation, formatting, and the run and debug workflows available for that language. We’ll also check that the same language server never starts twice.

## Installing modules

The planned catalog will show each module’s purpose, version, supported platform, download size, dependencies, and requested permissions. Installation will apply to the selected profile. Opening a project with someone else’s configuration must never trigger downloads or grant permissions on its own.

1. **Choosing a package.** The manager will check compatibility with the JDE version, operating system, CPU architecture, and SDK protocol. A separate list will identify the external programs and services that specific features require.
2. **Verification and installation.** The manager will verify the signature and checksum before running the package and stage the new version separately. If the package is corrupt, the user cancels, or the connection drops, the installed version must keep working.
3. **Activation.** A module will start the first time someone uses one of its features or when a rule the user explicitly selected applies. An installed module should not keep its own process running while idle.
4. **Operation and recovery.** Long-running operations will show progress and support cancellation. If a tool crashes, JDE will offer to restart just that tool. Before retrying an operation with external side effects, JDE must determine whether it already took effect.
5. **Updates.** Modules will update independently of JDE. Any additional permissions will require fresh consent. We’ll test rolling back to a previous version with compatible data.
6. **Disabling and removing modules.** Disabling a module will remove its commands and panels and stop its background processes. On removal, users will decide separately whether to keep local data. Project files and external resources must remain intact.

### JDE Module SDK contract

- **Communication.** We propose a versioned protocol between JDE and individual module processes. It will define compatible formats for commands, events, results, and errors, along with cancellation rules and capability negotiation at startup.
- **Shared UI.** Modules will register commands, panels, tabs, keyboard shortcuts, and settings. Halo will provide consistent styling, keyboard navigation, and reduced motion. Each module will supply English and Russian strings.
- **Project access.** We’ll define separate permissions for reading, writing, network access, running commands, and using selected connections. Access will respect folder trust. On each operating system, we’ll test process isolation and enforcement of access restrictions separately.
- **Credentials.** The operating system’s secure store will hold credentials. Settings and project files will contain references to those entries. Logs, exports, and diagnostic reports must exclude keys, passwords, and tokens.
- **Integration between modules.** One tool can offer an action from another through a registered command. If the other tool is unavailable, the original operation must still work. JDE must never install the other module automatically.
- **First-party Rust packages.** We’ll write the logic, integrations, and components in Rust wherever practical. We’ll document any required engines, drivers, system services, and their licenses separately and check that the base build excludes these dependencies.

## First launch

After the “Liftoff” animation, users will be able to set up their environment or go straight to the “Station” project picker. Choosing a specialty will populate a list of recommendations. Users can deselect any item or skip the step entirely. Resuming a project won’t repeat onboarding.

| Setup | Suggested modules |
| --- | --- |
| Minimal | JDE core only |
| Frontend | Git, Browser, API |
| Backend | Git, Containers, API, SQL, Remote |
| Full stack | Git, Containers, API, SQL, Browser |
| DevOps | Git, Containers, Remote |
| Data analysis | SQL, NoSQL, API |
| Mobile development | Git, API, Documents |
| Custom | Choose modules and extensions individually |

Users will choose languages and extensions separately. Enabling AI, signing in to a provider, and sharing project context will each require an explicit choice. The catalog will show only versions available to install. Until the first module ships, we’ll use test packages to verify onboarding.

## Ten modules

### Phase 6. JDE API

**Inspired by Postman.** We’ll start with an HTTP client, collections, environments, authentication settings, and request history. Later additions include GraphQL, WebSocket, response checks, and collection runs. This will be the first practical test of how the SDK handles networking, secrets, tabs, data storage, and cancellation.

**Acceptance test.** Create a request to a local service, use an environment variable, check the response, and save the collection. Run it again in another profile with that profile’s keys. Verify that exporting the collection leaves secrets in the original profile.

### Phase 7. JDE Git

**Inspired by GitHub Desktop and GitKraken.** We’ll add a commit graph and tools to manage branches, stage individual hunks, resolve conflicts, and review pull requests. The built-in Git tools and the module must show the same index and repository state.

**Acceptance test.** Create a branch from a task or by hand, split changes into two commits, resolve a conflict, push the branch, and open a pull request. Disable the module with work still in progress and continue using the built-in tools.

### Phase 8. Vesper AI

**Inspired by Codex and Claude Code.** Vesper will support project chat, context retrieval, proposed edits, diff review, and running commands and tests with permission. For Codex, we plan to integrate with Codex App Server and use the standard ChatGPT OAuth flow to sign in to an OpenAI account. Adapters for other providers will let you bring your own key (BYOK). Available features will vary by provider.

**Acceptance test.** Choose a provider, inspect the context that will be sent, get a proposed fix, accept some of the changes, and authorize one test run. Cancel the next command, verify that your own edits are intact, and sign out.

### Phase 9. Data tools

The SQL and NoSQL modules will share components for choosing connections, storing credentials, displaying results, and canceling queries. Users will be able to install them independently. We’ll add support for specific engines and drivers as needed.

#### JDE SQL

**Inspired by pgAdmin 4 and DataGrip.** We propose starting with PostgreSQL. The module should support browsing schemas, tables, and relationships, editing SQL, viewing query history and execution plans, managing transactions, editing data, and performing administrative tasks within the user’s permissions.

**Acceptance test.** Open a read-only connection, inspect the schema, and retrieve the first page of a large result set. On a test database with write access, edit a row, review the expected changes, and roll back the transaction. Verify that you can cancel a long-running query.

#### JDE NoSQL

**Inspired by NoSQLBooster.** We propose starting with MongoDB and adding Redis later. Document workflows will cover collections, filters, indexes, and aggregations. Key management will cover data types, values, and time to live (TTL).

**Acceptance test.** Filter a large collection without loading it in full, run an aggregation, and compare a document before and after editing. For Redis, browse keys in batches and verify that changing a value preserves the specified TTL.

### Phase 10. Remote development and containers

#### JDE Remote

**Inspired by Termius and Royal TSX.** We plan to start with SSH, SFTP, port forwarding, and editing remote projects. Next come remote desktops over RDP and VNC with optional SSH tunneling. The UI must always show where a command runs and which machine hosts an open file.

**Acceptance test.** Connect to a test server, open a remote project, run a build, and reconnect after a network interruption. Test a conflict when saving a remote file. Run a separate remote desktop session.

#### JDE Containers

**Inspired by Docker Desktop.** We’ll start with a UI that connects to an existing Docker Engine and lets users manage containers, images, volumes, networks, logs, and Compose projects. To fully replace Docker Desktop, we also plan to manage the runtime for Linux containers on macOS and Windows. Virtualization and its installation packages will stay in this module.

**Acceptance test.** Use Compose to start a service and a database, open the logs and terminal, restart the service, and verify that the volume data persists. Once the module can manage the runtime independently, repeat the scenario on each target OS without Docker Desktop installed.

### Phase 11. Tasks, browsing, and documents

#### JDE Tasks

**Inspired by Linear.** A personal task tracker will support descriptions, priorities, statuses, boards, sprints, and links to files, branches, and commits. A solo developer should be able to use the tracker without an external service.

**Acceptance test.** Create a task offline, add it to a sprint, open a linked file, and complete the task. Restart JDE and check the board state. If JDE Git is installed, also create a branch from the task.

#### JDE Browser

**Inspired by the built-in browser in Codex.** Tabs will provide navigation, local previews, developer tools, and separate sessions for each project. We’ll write the UI and integration in Rust and use an existing browser engine to render websites. By default, web pages will have no access to the project or the agent session.

**Acceptance test.** Open a local site alongside the code, inspect a request and a console error, navigate to the project file, and verify the fix. Confirm that the sign-in session stays in the first profile.

#### JDE Documents

**Inspired by native document viewers.** Users will be able to read PDF, DOC, DOCX, and ODT files in the workspace, search and copy text, navigate pages, and zoom. The viewer must never run macros and should warn users when support for a format is incomplete.

**Acceptance test.** Open a document in each format containing Cyrillic text, tables, and images. Find a passage and return to it after restarting JDE. Verify that the original files remain unchanged and test how the viewer handles a damaged document.

## Release checks

For the first beta, we’re testing JDE core on Mac. Module scenarios start in phase 4 with the first test package. We’ll record Windows results separately once work on that platform begins.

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
