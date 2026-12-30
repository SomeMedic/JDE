# Apollo

JDE renamed **Relay** to **Apollo** in 0.1.5. The module ID `jde.relay` stays the same. See the [upgrade guide](../../docs/modules.md#updating-existing-modules).

Apollo is JDE's optional Git module. It runs in its own Rust process and uses JDE's Git broker and origin-bound GitHub connections. It is not linked into the editor and does not replace the existing VS Code Git extension. The interface follows the approved compact Alongside layout: the native project tree remains outside Apollo, a contextual toolbar selects the workflow, and the change list and commit draft share one review pane.

## Start with a repository

In JDE 0.2.0, open a local project, choose **Modules → Apollo → Install** and review the publisher and permissions. Open Apollo to inspect the working tree. You can review local changes without connecting a GitHub account.

With [Mission enabled](../../docs/modules.md#work-across-modules), open a task and choose **Links → Create in Apollo**. Review the repository and branch name before confirming. Creating the branch leaves your current branch checked out. You can also link a branch or commit to a task.

## Runtime Boundaries

The signed module requests `interactive`, `git`, `network` and `connections`. The host independently checks the captured project, current trust and each permission. A module or view cannot grant itself access to another directory. Repository registration accepts workspace-relative paths; use JDE's project picker to work outside the captured workspace. Removing a registered repository removes its entry and keeps its files.

Git execution belongs to the host broker. The module sends an operation name and validated data, never a shell command or unrestricted argument vector. Git operations and GitHub requests use one asynchronous broker job at a time. While it runs, the view can retain drafts and request cancellation. Another operation receives `operation_busy` instead of racing the Git index. Cancellation requests stop the running child where possible; they cannot undo a completed commit, push or hosting API mutation. A cancelled or failed mutation requires a fresh status read before the user decides whether to retry.

The module sleeps on the event channel while idle. During a job it polls the host at most once per 80 ms. Closing the tab ends the invocation and cancels outstanding work. Changing projects or revoking trust is a host decision, not an instruction from the webview.

## Operating Limits

Status pages contain at most 500 paths. The view keeps independent global staging and conflict counts, so a conflict outside the loaded page still disables committing. History uses a bounded sliding window with a separate server cursor; older commits remain reachable. A Git inventory above the host's 2 MiB output ceiling fails explicitly instead of presenting a silently incomplete repository.

Selected lines and hunks apply to complete text patches. Raster comparison supports PNG, JPEG, GIF and WebP up to 8 MiB. Other binary files and larger images keep whole-file Git actions and an explicit preview fallback. Paths must be valid UTF-8. Hard reset and interactive pull rebase are not offered as substitutes for supported recoverable history operations. Local Git LFS integration requires the `git-lfs` executable; setup changes the selected repository rather than global Git configuration.

Named GitHub authentication uses a private bare transport repository before a token-free integration phase. Preparing that snapshot costs time and storage according to the repository; local hard links can share existing objects, while dissociation can copy borrowed objects. This boundary deliberately keeps repository-controlled configuration and hooks away from the credential-bearing process.

## Review State

Profile storage contains bounded per-repository commit drafts, selected repository, registration list, presentation preferences and nonsecret GitHub configuration. GitHub repository identity is scoped to the selected repository and inferred from recognized public or configured Enterprise remotes; switching projects never inherits the previous project's pull-request target. Tokens, raw network payloads and diffs are not part of this schema. Unsupported state versions and malformed or oversized drafts are reported without silently resetting saved input. The workbench also retains the isolated view's own state. A storage error after an operation succeeds is reported separately so a completed commit or push is not presented as a failed operation to retry.

## GitHub Connections

**Connect** opens JDE's host-controlled credential dialog. The credential is stored in the macOS Keychain and pinned to one HTTPS origin; it never enters the Apollo process or view. GitHub.com uses `https://api.github.com`. A GitHub Enterprise Server origin uses the `/api/v3` API prefix and the same HTTPS web origin for repository links.

Each repository explicitly chooses `gitAuthentication: connection` or `system`. Connecting selects that named account for the current repository. Matching HTTPS clone, fetch, pull, push, tag push, pull-request checkout and initial publication use the typed `ConnectedGit` broker request with the connection name and approved API origin. The host checks Git, Network and Connections grants, maps `api.github.com` only to `github.com`, validates the actual remote and supplies authentication directly to Git. Existing remotes are inspected before a transfer and pinned through `expectedUrl`; push uses the unique actual push URL, while reads use the fetch URL. Enterprise origins must match exactly. A missing, removed, denied or mismatched connection fails without retrying another account or the system credential helper. SSH and local remotes use ordinary Git. System mode explicitly uses Git's configured helper or SSH agent. Selecting a different repository does not silently inherit the previous repository's selected Git account. Stale queued account or repository identity arguments are rejected until the user refreshes or explicitly rebinds the configuration.

The module plans fixed API endpoints for the authenticated account, pull-request pages and details, draft or ready pull-request creation, commit checks and statuses, notifications, repository creation, forking and explicit workflow reruns. Repository names, account names, request numbers, paging and reference encoding are validated before the host receives a request. Failures have stable error codes; untrusted API response bodies are not echoed as error text. API results contain only fields needed by the interface.

Publishing requires explicit confirmation, checks that the current branch has commits and that `origin` is absent, creates the hosted repository, adds `origin` only if still absent, and pushes the selected branch with upstream tracking. These are separate asynchronous steps, not an atomic transaction. An existing `origin` is never overwritten. If remote creation or push fails, the response retains the completed steps, repository information and available recovery action. A lost API reply marks remote creation uncertain; the user must check GitHub before repeating creation. A push can be retried explicitly without creating another hosted repository. Forking also requires confirmation. Requested scopes depend on the target repository and action; Apollo never increases a token's scope.

## Build And Check

Apollo has an independent Cargo workspace so optional-module dependencies do not enter JDE's core workspace. Its manifest requires host `>=0.1.10, <0.3.0`. Earlier versions of JDE reject this package before execution. The Rust crate uses only `jde-module-sdk` and the already established `serde_json` dependency. The UI is embedded from `ui/index.html`, `ui/style.css`, `ui/model.js` and `ui/app.js`. JDE supplies the Content Security Policy and nonce; no remote script, font or stylesheet is required.

Use the repository's build and test policy. The direct Cargo commands for a configured build machine are:

```sh
cargo gc test --manifest-path modules/relay/Cargo.toml --offline
cargo gc build --manifest-path modules/relay/Cargo.toml --release --offline
node --test modules/relay/ui/model.test.cjs
```

The source tests cover executable message lifecycle, responsive draft persistence and cancellation, idle polling, transient throttling, scoped repository registration, non-destructive removal, native editor handoff, bounded state, credential-free state restoration, public and Enterprise API paths, endpoint injection, confirmation, response projection, explicit API failures, typed Git account selection, SSH/system behavior, per-repository account isolation and partial publication recovery. Cross-layer source tests check every allowed Git operation against the actual broker dispatch and selected-account operations against the connected boundary. The host's Git broker tests separately exercise real disposable repositories. UI helpers and scenarios have their own tests. Live GitHub authorization, private repositories, Enterprise installations, configured signing tools, hooks and LFS require their respective end-to-end fixtures; source tests alone do not establish full GitHub Desktop parity.

## Design References

The implementation reuses JDE Voyager's isolated editor and credential bridge. GitHub request planning was compared with [GitHub Desktop's API layer](https://github.com/desktop/desktop/blob/development/app/src/lib/api.ts), [GitButler's GitHub integration](https://github.com/gitbutlerapp/gitbutler-docs/blob/main/content/docs/features/forge-integration/github-integration.mdx), and the [GitHub REST pull-request API](https://docs.github.com/en/rest/pulls/pulls). Apollo keeps credential access in the existing JDE broker and uses fixed request plans instead of importing either application's credential implementation.
