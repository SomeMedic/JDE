# Kepler

JDE renamed **Strata** to **Kepler** in 0.1.5. The module ID `jde.strata` stays the same. See the [upgrade guide](../../docs/modules.md#updating-existing-modules).

Kepler is JDE's optional SQL workspace. It uses the approved Navigator layout and Kepler mark, with English and Russian interfaces. Its Rust executable, database drivers and connection state are separate from the editor process. Installing JDE does not install or start Kepler.

## Workspace

In JDE 0.2.0, choose **Modules → Kepler → Install**. Review the publisher and permissions, then open Kepler from Panorama. The database navigator shares the primary sidebar. Select **Files** to return to the project explorer. Connections, tables and actions stay in the module's editor tab. The interface inherits JDE's theme, interface font and editor font.

- Create, test, save and open connections to PostgreSQL, MySQL, MariaDB, SQLite, SQL Server and Oracle. Connections start read-only; enable writing explicitly.
- Inspect schemas, columns, primary keys, indexes, foreign keys and triggers. Fetch bounded pages of data and filter through bound values.
- Run SQL with typed parameters, cancel work, inspect execution history and export results. Query work runs on a dedicated worker, so cancellation and the view remain responsive.
- Prepare inserts, updates and deletes in the grid, review the generated SQL and parameters, apply the batch to an open transaction, then explicitly commit or roll back. Updates and deletes require a primary key and compare original scalar values to detect conflicts.
- Explore table relationships and inspect foreign-key endpoints. Compare estimated and actual plans; actual execution requires separate confirmation. Monitoring and reviewed administrative SQL use the current connection and its permissions.

Local drafts, an open transaction and a committed database change are different states. Applying grid edits never commits them. A failed or interrupted commit is reported as an unknown outcome and is never replayed automatically. Reconnecting or closing an active transaction requires review. Closing the module drops its database connection; a server-side transaction is not reported as successfully rolled back without a confirmed response.

## Work across modules

In JDE 0.2.0, select a published PostgreSQL, MySQL, MariaDB, SQL Server or Oracle port in [Buran](../../docs/modules.md#work-across-modules) to open a connection draft in Kepler. Review the target and enter credentials here before connecting. Link a saved connection to a Mission task to return to it later.

## Connections and access

Network drivers use one physical connection per open session. PostgreSQL, MySQL and MariaDB use SQLx; SQL Server uses Tiberius; Oracle uses rust-oracle; SQLite uses rusqlite. Each engine has its own metadata adapter and SQL dialect. They do not emulate another database.

TLS defaults to certificate and hostname verification. Disabling TLS is an explicit connection setting. SSH forwarding requires the server's exact SHA256 host-key fingerprint and never silently accepts a new key. The database TLS hostname remains the original database host when forwarding through loopback. Engines can reject unsupported certificate options instead of weakening verification.

SQLite opens an existing file selected through JDE's native file picker, or a private `:memory:` database. A file grant belongs to the active profile and exact installed publisher/module. A writable SQLite grant also permits that file's journal, WAL and SHM sidecars. It does not expose the containing directory or another database. Changes to file access take effect after a controlled module restart; JDE preserves the connection description and SQL draft before restarting.

Use Local File Access to inspect and revoke individual approvals, including approvals whose files have moved or disappeared. Removing a connection does not infer that a shared file approval is unused. Revocation disconnects through the transaction-confirmation flow, stops the old process, removes only the reviewed keys and reopens Kepler with the reduced sandbox. Saving a SQL draft does not restart or disconnect the session.

Passwords and private keys are never serialized into connection settings. Saving credentials is optional and uses host-brokered macOS Keychain entries scoped to the profile, publisher and module. The browser only receives whether a saved credential exists. An unavailable saved-credential store produces a warning; SQLite and connections with complete manually supplied credentials remain usable. PEM files must be explicitly selected; the host reads only the approved bounded file. Certificate bodies, hostnames and SQL drafts are local application data and may themselves be sensitive.

Oracle needs a separately installed compatible Oracle Instant Client. Select its directory through JDE; Kepler does not bundle or download Oracle's proprietary runtime. Custom Oracle trust configuration uses an Instant Client wallet. Unsupported PEM or verified TLS-over-SSH combinations fail explicitly. Actual Oracle plans require the server's statistics and cursor-view privileges.

Read-only is enforced through SQLite authorization or a database read-only transaction where the engine supports it, together with a parsed statement gate. SQL Server connections also need an appropriately restricted server account: SQL text classification cannot prevent side effects inside user-defined server functions. Use least-privilege accounts for every engine. Administrative SQL requires a separate review, and operations with implicit commits cannot run inside a pending write transaction.

## Bounds and engine differences

A result is limited to 1,000 rows, 256 columns and a 384 KiB serialized budget. SQL is limited to 128 KiB and 512 bound values. The view paginates data and renders only visible grid rows. Truncation is visible; exporting a page does not claim to export an entire table.

The serialized budget bounds the preview returned to the interface. SQLx can temporarily allocate a complete individual server value before it can be truncated; this budget is not a hard cap on driver memory for an unusually large cell. Query deadlines still apply while the driver drains a result to preserve completion and transaction state.

Large integers and decimal values retain their text representation when JavaScript numbers would lose precision. Binary and structured values are displayed as bounded previews; unsafe grid edits are rejected. Oracle LOB previews are limited to 32 KiB. Unsupported object types require an explicit projection in SQL.

PostgreSQL and SQLite support transactional schema changes. MySQL, MariaDB and Oracle can implicitly commit DDL, so Kepler requires a separate administrative review with no open transaction. Execution-plan formats and privileges differ across engines. Estimated costs are not milliseconds; parent and child timings must not be added as independent costs. ANALYZE executes the query, so the interface requires confirmation even when a plan is the intended output.

MySQL and MariaDB writes require a verifiably transactional storage engine. MyISAM and MEMORY tables are read-only in Kepler. The SQL write gate accepts one resolved target; joins with multiple write targets, views, trigger-bearing targets and statements whose effects cannot be classified are rejected rather than promised an atomic rollback. Temporary-table shadowing is checked against the actual table. Ordinary read queries remain available. DDL uses the separate reviewed administration path; procedural grammar unsupported by the parser is rejected explicitly. Server routines and external effects still require least-privilege accounts.

This implementation covers the approved Kepler workspace. It does not claim complete feature parity with every pgAdmin administration tool, backup format, database extension or server version. Live verification results and any unavailable engines must accompany a release.

## Build and verify

Use the Rust toolchain pinned by JDE. The independent workspace keeps SQL dependencies out of the editor workspace.

```sh
cargo build --manifest-path modules/strata/Cargo.toml --release --locked -j 1
cargo test --manifest-path modules/strata/Cargo.toml --locked -j 1
cargo clippy --manifest-path modules/strata/Cargo.toml --all-targets --locked -j 1 -- -D warnings
cargo fmt --manifest-path modules/strata/Cargo.toml -- --check
node --test modules/strata/ui/model.test.cjs
bun port/tools/module-notices.ts modules/strata jde-strata --check
```

The distributed executable embeds its locked third-party notices; `jde-strata --licenses` prints them without opening the module or accessing a database. Regenerate the notices with the same command without `--check` after changing dependencies. Oracle Instant Client remains a separate installation under Oracle's terms.

The library tests exercise real SQLite transactions, rollback, conflict detection, cancellation and result limits. The executable protocol tests exercise both languages, capability refusal and the JSON channel. Live network tests are opt-in and use disposable databases; ordinary test runs do not contact configured databases.

The host integration tests in `native/crates/jde-modules/tests/strata.rs` install a signed test package, exercise the actual macOS sandbox and verify consent, transactions, cancellation and exact file grants. Set `JDE_STRATA_BIN` to the freshly built executable and run the ignored `strata` integration tests in the native workspace. A successful browser fixture does not establish native UI performance or live engine compatibility.

See the [Preview verification report](VERIFICATION.md) for completed checks, native acceptance and unavailable live engines.

The CI pipeline builds Kepler independently, verifies the exact executable through the signed host integration and retains its checksum. The manual release pipeline signs that tested executable with JDE's publisher key and attaches `JDE-Kepler.jdemod` and its catalog to the matching JDE release. No module is downloaded before the user reviews installation and access. See the [module and SDK guide](../../docs/modules.md) for the trust and distribution contract.

## Implementation map

| Area | Source |
| --- | --- |
| Worker, protocol and persistence | `src/main.rs::main`, `src/storage.rs::workspace` |
| Connection and transaction lifecycle | `src/session.rs::Session` |
| SQLite | `src/sqlite.rs::open` |
| PostgreSQL, MySQL and MariaDB | `src/network.rs::open` |
| SQL Server and Oracle | `src/enterprise.rs::open` |
| Pinned SSH forwarding | `src/ssh.rs::Tunnel` |
| Engine metadata, mutations and plans | `src/catalog.rs`, `src/mutation.rs`, `src/plan.rs` |
| Bilingual interface | `ui/app.js`, `ui/model.js`, `ui/style.css` |

The design follows [pgAdmin's query-tool controls](https://www.pgadmin.org/docs/pgadmin4/latest/query_tool_toolbar.html), [DBeaver's execution-session boundaries](https://github.com/dbeaver/dbeaver/tree/devel/plugins/org.jkiss.dbeaver.model/src/org/jkiss/dbeaver/model/exec) and [DB Browser for SQLite's database lifecycle](https://github.com/sqlitebrowser/sqlitebrowser/blob/master/src/sqlitedb.cpp). JDE's own module bridge remains responsible for trust, permissions, native dialogs, clipboard and profile isolation.
