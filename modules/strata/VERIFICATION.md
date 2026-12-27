# Kepler Preview Verification

This report records checks run under the previous module name. See the [module guide](README.md) for current installation instructions.

This report covers the development Strata 0.1.0 package and JDE 0.1.2, build 8, on macOS with Apple Silicon. It describes local evidence, rather than a published release or universal compatibility certification. The installed JDE release and its profile were not replaced.

## Automated Checks

| Check | Result | Boundary |
| --- | --- | --- |
| Strata Rust tests | 71 passed, 14 live tests excluded from the ordinary run | Real SQLite, protocol, storage, statement gates, SSH fixture, SQL Server wire fixture and temporal conversions |
| PostgreSQL 16.14 live tests | 5 passed | Disposable local database covering transaction failures, time zones, fractional seconds, nulls, cancellation and plans |
| MariaDB 11.8 live tests | 7 passed | Disposable local database; transactional-engine enforcement, implicit transaction loss, plans and cancellation |
| Verified database TLS | PostgreSQL and MariaDB fixtures passed | Local certificates and explicit trust, not an external production endpoint |
| Signed module host integration | 2 passed against the final optimized module executable | Actual macOS sandbox, capability refusal, exact SQLite file access and sidecars, transactions and cancellation |
| Module SDK tests | 22 passed | New capability declarations and backward-compatible protocol handling |
| Module host tests | 136 passed | Catalog compatibility, file grants, persistence and existing module behavior |
| macOS credential storage | Passed | Temporary scoped Keychain entry created, retrieved and removed |
| Native workbench tests | 8 passed | Six GPUI scenarios, including reviewed restart, and two file-picker/revocation input tests |
| Frontend model tests | 10 passed | State, precision, bounds and review preparation |
| Frontend browser scenarios | 31 scenario groups passed | Offline interactive bridge fixture; both languages, five themes, navigation alignment at seven viewport and font combinations, dialogs, keyboard grid, review and restart messages |
| Static checks | Passed | Strata all-target Clippy with warnings denied, Rust formatting, notices consistency, documentation and ledger checks, workflow syntax and change-routing tests |

The SQL Server fixture speaks TDS and covers mutation counts in the presence of trigger completion tokens. It is not a running Microsoft SQL Server. Oracle adapter and plan conversion tests do not establish live Oracle compatibility. A MySQL-compatible driver tested against MariaDB is not a separate MySQL 8 server test.

Formatting checks passed for the Strata workspace and 41 changed native/host Rust files. The existing native layout file retains its historical style; its unchanged `HEAD` version already fails a whole-file rustfmt check. A full native-workspace formatting check likewise reports unrelated historical differences, so no repository-wide formatting pass was applied.

## Native Workbench Acceptance

The separate Preview uses a temporary profile, a signed local module catalog and a synthetic project with a disposable SQLite database. Native acceptance includes the shared Modules menu, the single database navigator, the native file chooser and saving a connection before a sandbox restart.

In the running Preview, selecting the saved SQLite connection loaded both test tables. A join query returned the expected three projects and task counts. Editing a cell produced a local draft; review displayed the exact parameterized UPDATE with original-value conflict predicates. Applying changed only the active transaction. Explicit rollback restored the original value in the grid and in a separate SQLite connection. Table structure, the actual foreign-key diagram and the SQLite execution-plan nodes were also checked through the native interface.

Initial native testing found that a reviewed restart incorrectly re-entered the generic module command path, which correctly refuses launches without a native gesture. The continuation now waits for the previous invocation to stop and calls the reviewed native launch path. A passing GPUI regression checks both the waiting state and the creation of a fresh invocation. The rebuilt Preview also passed the actual revoke-and-regrant workflow: revoking the exact SQLite grant automatically reopened Strata, the saved connection could no longer open the file, and selecting the same database through the native chooser restored access after another automatic restart. The connection and its SQL draft survived, and the original join query ran successfully again.

A native PostgreSQL connection was created and tested through the wizard against the disposable PostgreSQL 16.14 fixture. A read-only query returned the expected database name, server version and scalar value. After disconnecting, the temporary connection entry was removed through the interface. Switching to Files exposed the native explorer and editor; reopening Strata from Modules returned to the same module panel without a second navigator or process restart.

The optimized native Preview was rebuilt and packaged successfully with the pinned Rust toolchain, runtime shaders, ThinLTO and one Cargo job. The resulting app passed deep, strict ad-hoc code-signature verification. The native English interface was also opened against the same isolated profile; the saved SQLite connection opened successfully and restored its SQL draft. This local signature is not Developer ID signing or Apple notarization.

## Data-Safety Regressions

- PostgreSQL backend errors poison a failed transaction; a commit probe prevents an aborted transaction from being reported as successfully committed.
- SQLite automatic rollback invalidates the connection so later writes cannot silently fall back to autocommit.
- MySQL and MariaDB writes require a verified transactional target. MyISAM, MEMORY, views, trigger-bearing targets, ambiguous multi-target writes and unclassifiable effects are rejected by the ordinary write path.
- MySQL transaction sentinels detect implicit loss of a transaction. Administrative DDL has a separate review and requires no pending transaction; it is not presented as reversible grid editing.
- SQL Server mutation counts use the immediate `ROWCOUNT_BIG()` result rather than the sum of trigger completion tokens.
- A stale mutation review, conflicting original row, uncertain commit or canceled connection cannot be automatically replayed.
- Local file permissions belong to the exact profile, publisher and module. Writable SQLite access includes only the selected database and fixed journal/WAL/SHM sidecars. Credentials do not enter ordinary JSON workspace storage.

## Performance and Presentation

Database operations run on a dedicated Rust worker and use deadlines. Results are limited to 1,000 rows, 256 columns and a 384 KiB serialized budget. The browser grid renders visible rows, rather than creating all cells at once. SQL text is limited to 128 KiB and 512 bound values.

The offline Chromium scroll fixture completed a two-frame observation in 33.4 ms at the median and 34.3 ms at p95 across 30 samples. These are browser-fixture observations, not native display FPS, end-to-end query latency or a comparison with another database client. SQLx can allocate an entire individual server value before the preview truncates it; the serialized budget is not a hard bound on peak driver memory.

Visual review covered the actual five repository themes, Russian and English, a compact 480-pixel viewport, long controls, file-access states, table relationships and transaction review. Browser and native checks are distinct evidence sources.

## Unverified or Deliberately Restricted Areas

- No live SQL Server or Oracle server was available. No separate MySQL 8 server was used. These require compatibility runs before making corresponding release claims.
- Oracle needs an independently installed compatible Instant Client. Oracle wallet requirements, cursor-view privileges, unsupported object types and bounded LOB previews remain explicit in the module guide.
- Unsupported client-certificate and verified TLS-over-SSH combinations fail explicitly. They do not silently disable verification.
- A client cannot undo external side effects inside arbitrary server routines. Restricted server accounts remain necessary, including for SQL Server read-only use.
- This implementation does not claim every pgAdmin administration tool, backup format, database extension or server-version feature.
- These local checks ran in a separate Preview profile. See [GitHub Actions](https://github.com/SomeMedic/JDE/actions) for the release build and packaging checks.

## Reproduction

Run the commands in [the module guide](README.md#build-and-verify) with JDE's pinned toolchain. On the owner's Mac, compilation and packaging run sequentially, with one Cargo job. Live tests require disposable databases and opt-in fixture configuration. The signed integration suite requires `JDE_STRATA_BIN` to identify the exact freshly built executable.
