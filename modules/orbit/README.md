# Voyager for JDE

JDE 0.1.5 calls this module **Voyager**. Earlier releases call it **Orbit**. The module ID `jde.orbit` stays the same. See the [upgrade guide](../../docs/modules.md#updating-existing-modules).

Voyager is the optional API client for JDE on Apple silicon. The editor owns the Modules menu, permissions, tab and profile. A separate Rust process runs the protocols. The tab uses an offline HTML, CSS and JavaScript interface bundled in that executable. Both the editor and Voyager live in this repository. JDE 0.1.5 uses the name Voyager for version 0.4.1 of the API client.

## Install and open

1. Install JDE by dragging it into Applications. Open a local project.
2. In a release built with the publisher key, select **Modules → Install Voyager** on the activity bar. JDE retrieves the small signed catalog for this version. Review the publisher, size and permissions before accepting the download.
3. If the approval button says **Install and Open Voyager**, JDE opens the tab automatically after installation. For a restricted project, review the path and choose **Trust and Open Voyager** only if you trust its authors. Cancelling leaves the project restricted. To open Voyager later, or in Beta 4, choose **Modules → Voyager · API**. You can pin it to the activity bar for direct access. Closing the tab ends the process. Switching to a source file keeps the session alive.
4. To update Voyager after upgrading JDE, choose **Manage JDE Modules → Browse Catalog and Updates**. The manager also lets you disable, roll back or remove Voyager for this profile. Remove the catalog source too if you no longer want it included in manual update checks.

The Russian equivalents are **Модули**, **Установить Voyager** and **Управление модулями JDE**. A local build without a publisher key uses **Add a Module Source** instead. The editor runs without Voyager and startup does not fetch the module. First-launch module selection is scheduled after several modules are available.

## Navigate the Voyager tab

Open **Collections** to search requests and folders without resizing the editor. Press Enter to open the first match or Escape to dismiss the list. Use the same toolbar for history, the mock server, imports, new requests, environments and settings. The project file tree stays available alongside the tab. When several requests are open, switch between them in the row below the toolbar.

## Module links in Preview

To link a saved request, open **Actions** and choose **Link to Mission task**. Mission stores a reference to the saved request and a display label. Following the link opens the request without sending it.

Requests from Horizon open in a separate HTTP draft with only the method, origin and path. Query parameters, fragments, headers, cookies, credentials and bodies stay out of the draft. The draft shows which method was selected in Horizon and what was omitted. Check the method and supply any missing details before sending.

## Try a request

Start a disposable service with no credentials. For example, run the following command in an empty directory.

```sh
python3 -m http.server 8080 --bind 127.0.0.1
```

Open an HTTP request, enter `http://127.0.0.1:8080/` and send a GET. Inspect the response and timing, add a status check for 200, then save the request to a collection. Define `base_url` in an environment and change the address to `{{base_url}}/`. Run the collection with the environment selected. Stop the service and send again to check the error state.

Choose **Explore the Aurora API sample** for a demo collection. The example uses a reserved test domain when the current environment has no `base_url`. Check the active environment and choose a service you control before sending. Previously saved collections keep their names and values.

## Protocols and boundaries

| Request | What to use |
| --- | --- |
| HTTP and REST | Edit query parameters, headers and bodies. Inspect timings and run response checks. Choose an HTTP version, proxy and client certificate when needed. Server certificate verification stays on. The optional cookie jar lives in the current Voyager process. |
| SOAP and SSE | Send XML to an HTTP endpoint or receive server-sent events. |
| GraphQL | Inspect a schema, complete field names and send queries, mutations and variables over HTTP. Choose GraphQL WS for subscriptions. |
| WebSocket and Socket.IO | Exchange messages over WS or WSS. Socket.IO supports Engine.IO 4, polling fallback, named events, acknowledgements and binary data. |
| gRPC | Browse methods and generate example messages from a protobuf schema or server reflection. Unary, client streaming, server streaming and bidirectional calls support TLS and client certificates. |
| MQTT | Use MQTT 3.1.1 or 5.0 with QoS 0–2, Last Will, subscriptions and publishing. Send text, JSON, hex or Base64. Filter messages and plot up to four series over the latest 200 events. Optional reconnection tries up to five times within the deadline, restores up to 64 subscriptions and never repeats a publish. |
| Kafka | Produce or consume on an explicit partition. Compression options include gzip and Snappy. Use `kafkas://` for SASL authentication. Attach an AsyncAPI 2 or 3 document in JSON or YAML (up to 96 KiB) and inspect JSON payloads against a Draft 7 schema. Validation is advisory. Only local references resolve. The consumer does not commit offsets. |
| Webhook | Listen on `http://127.0.0.1:0/hook` for a local sender. Copy the assigned URL after connecting. The receiver accepts up to 256 KiB and can verify HMAC-SHA256. It has no public tunnel. |
| MCP | Browse tools, prompts and resources, page through results and fill in typed arguments before calling a tool. Automatic transport selection can fall back to same-origin legacy SSE during initialization. Streamable HTTP supports opt-in form elicitation. URL elicitation, roots and sampling remain disabled. An approved stdio server runs a fresh process for one operation with a 30-second limit. |
| AI | Use a provider endpoint and your own credentials to test JSON and streaming requests. Voyager includes no account or model subscription. |
| Data and SQL | Query imported CSV or JSON, PostgreSQL or MySQL. Keep read-only mode on for exploration. Use a disposable database for writes. |

The [Postman protocol overview](https://learning.postman.com/docs/use/send-requests/protocols/protocols/) describes the reference clients. Voyager runs locally. It does not provide hosted workspaces, public mock URLs, cloud monitors, team synchronization or the full Postman scripting runtime. Windows named pipes are outside this macOS build.

### Inspect and reproduce an HTTP response

Choose **JSONPath** in a JSON response to find fields, follow nested paths, index arrays or filter values. For example, try `$.items[*].name`. Copy one value or the matching array. Expressions use a limited grammar and cannot execute JavaScript. Large result sets may require a narrower query.

Open the code menu to generate cURL, Python, JavaScript, Java, Go or Rust examples. Supply the value of `ORBIT_TOKEN` locally when prompted by a snippet. Scripts, session cookies and redirects are outside the generated examples. Inspect URLs, custom headers and bodies before sharing code.

### Authentication

HTTP, GraphQL, SOAP and SSE support Digest, JWT, Hawk, OAuth 1.0 and Akamai EdgeGrid. Choose a header or query parameter for an API key. Query strings may appear in server logs. Signed requests require HTTPS outside loopback and disable redirects and implicit cookies. Authentication can be inherited from the closest folder or the collection.

For OAuth 2.0, use an existing token, client credentials, a refresh token or an authorization code with PKCE. For the last option, open the generated link in your browser, sign in with the provider and paste the complete redirect URL back into Voyager. Treat this URL as a credential. For AWS Signature Version 4, choose the service and region and supply temporary credentials where possible. Review the resolved destination before sending a signed request.

### Collections and scripts

Import common cURL commands, Postman v2.1 collections or OpenAPI descriptions in JSON or YAML. The collection importer keeps nested folders, order, scoped scripts, path variables, disabled rows, examples and supported authentication settings. Review requests and scripts before sending. Exporting scripts requires an explicit choice. Export environments and globals separately. A JWT configuration uses a compatible bearer or API key entry with Voyager-specific metadata on export.

HAR import accepts up to 512 KiB and 500 requests. It discards URL credentials and cookies. Only Accept, Accept-Language and Content-Type headers are eligible for import. Request bodies and query values require a separate opt-in. Check paths for sensitive data before saving.

Use the collection runner to select requests, provide rows from CSV or JSON, add a delay and inspect passed, failed and skipped requests separately. A local monitor repeats a run at the selected interval while Voyager stays open. Closing the panel ends the session. A stopped run cannot undo completed requests.

Voyager supports a subset of [Postman scripts](https://learning.postman.com/docs/tests-and-scripts/write-scripts/intro-to-scripts/). Review and approve the script source before execution. Changing the code requires fresh approval. Each execution uses an isolated QuickJS runtime with a 64 KiB source limit, 16 MiB heap and 300 ms interruption deadline. Scripts have no direct filesystem, process or network API. They can read supplied values and affect requests. Keep secrets out of source, logs and examples.

For example, add this post-response check to a GET request that returns JSON.

```js
pm.test("Returns an OK response", () => {
    pm.expect(pm.response.code).to.equal(200)
    pm.expect(pm.response.json().ok).to.equal(true)
})
```

In the runner, `pm.execution.setNextRequest` can jump to a selected request by name or imported ID. Passing `null` ends the current iteration. Each iteration allows up to 50 jumps. A pre-request script can call `pm.execution.skipRequest()` to skip sending. See [Postman workflows](https://learning.postman.com/docs/tests-and-scripts/running-collections/building-workflows) for the reference behavior.

The [script guide](crates/scripts/README.md) lists supported assertions, request mutations, legacy globals, scope precedence, cookies and dynamic variables. The [terminal runner](CLI.md) executes local collections outside the editor with an explicit destination origin and separate script consent.

### Visualize a response

Add a post-response script, review its contents, approve it and send the request. Select **Visualize** next to **Body**. This example expects a JSON object with an `items` array.

```js
pm.visualizer.set(
    "<table><tr><th>Name</th><th>Count</th></tr>{{#each items}}<tr><td>{{name}}</td><td>{{count}}</td></tr>{{/each}}</table>",
    pm.response.json()
)
```

Voyager supports a [Visualizer](https://learning.postman.com/docs/use/send-requests/response-data/visualizer/) subset with text, lists, tables, headings, common inline formatting, property paths, `each`, `if`, `unless` and `else`. Values render as text. Attributes are discarded. Scripts, images, remote content, raw HTML substitutions and custom helpers are unavailable. Use `pm.visualizer.clear()` to clear the view.

### Local performance tests

In the collection runner, select GET or HEAD requests for a disposable HTTP service on `127.0.0.1` or `[::1]`. Choose Fixed, Ramp up, Spike or Peak and set limits for p95 latency and the percentage of errors. Inspect the live chart, throughput and p50, p90, p95 and p99 latencies. Export the JSON report without target URLs. Stopped runs and runs that hit the request cap cannot pass.

This bounded [performance test](https://learning.postman.com/docs/tests-and-scripts/performance-testing/performance-test-configuration/) uses only the method and resolved URL, including its query. It omits scripts, custom headers, cookies, proxies, authentication helpers and redirects. A run uses 1–4 virtual users, lasts 5–120 seconds and allows up to 50 targets and 1,000 requests. Each user waits 250 ms between requests. A response has a three-second timeout and a 512 KiB limit.

### Local mock server

Create and save an example with a method, path, status, response body and optional delay. Alternatively, save an existing response as an example and review its contents. Start the server, copy its assigned IPv4 loopback address and send a request to the saved path. Use literal paths or parameters such as `/items/:id`. Literal paths take precedence. Configure query, header or body checks as needed. JSON object key order does not affect a body match. Use `x-mock-response-id`, `x-mock-response-code` or `x-mock-response-name` to [choose an example](https://learning.postman.com/docs/design-apis/mock-apis/mock-servers/matching-algorithm/) among eligible matches. Inspect the request log and stop the server when done. The listener runs for at most five minutes. Other local processes can reach it.

### Known compatibility limits

- Unsupported [Postman scripting](https://learning.postman.com/docs/tests-and-scripts/write-scripts/intro-to-scripts/) features include nested `pm.sendRequest` and `pm.execution.runRequest` calls, external packages and arbitrary template scripts. JSON Schema, Chai, JSONPath and dynamic variables cover subsets of their respective APIs.
- The collection runner and CLI have different input limits. Imports cannot guarantee a lossless round trip for every collection. Voyager does not implement a visual Flows editor, a live traffic capture proxy or a full Newman-compatible command line.
- Authentication gaps include NTLM, ES512 JWT, OAuth 1.0 RSA-SHA1 and Digest multipart replay. Kafka schema registry integration and automatic partition management are unavailable. Monitors run only while the session is open.

## Data and access

- Voyager requests `interactive`, `outbound`, `network`, `connections`, `loopback_listener` and `run_process`. Opening it requires a trusted local workspace. Outbound access allows the native process to reach network endpoints, including local services. Its WebView cannot fetch remote resources.
- Keychain connections use named bearer credentials for an exact HTTPS origin. JDE confirms changes and injects the token through its broker for HTTP requests with text or JSON bodies and redirects disabled. Treat the response as sensitive because a server can echo credentials.
- Profile data includes collections, environments, preferences and bounded history. The saved workspace is limited to 480 KiB. Keep credentials in protected fields or Keychain. Free-form URLs, request bodies and custom values can contain secrets that automatic filtering cannot recognize. Review generated code and exports before sharing.
- At most six jobs run concurrently. A tab holds the window's module invocation. Canceling work cannot reverse an action already accepted by a remote service. Brokered calls to Keychain or stdio can delay handling other inputs. Close the tab to cancel the whole invocation.

### Explicit local grants

Use the [module CLI](../../docs/modules.md) with the active profile's modules directory. Close the tab before adding grants. Use an absolute canonical path for a running Unix socket. The broker rechecks socket identity at startup. Reapprove a restarted service. A replacement at the same path during a live session is only detected at the next launch.

```sh
"$cli" --root "$profile" allow-socket jde.orbit "$socket"
"$cli" --root "$profile" revoke-socket jde.orbit
"$cli" --root "$profile" allow-mcp jde.orbit example "$server" --stdio
"$cli" --root "$profile" revoke-mcp jde.orbit example
```

Enter the socket path in HTTP options or the approved server name in the MCP stdio address field. MCP approval is separate from ordinary tool approval. Only authorize executables and arguments you trust. They run under your OS account in the project directory.

## Build and verify

Use the Rust version in `native/rust-toolchain.toml`. From the repository root, with the default Cargo target directories, run the following on an Apple silicon Mac.

```sh
(cd modules/orbit && cargo test --workspace --locked && cargo build --release --locked -p jde-orbit)
export JDE_ORBIT_BIN="$PWD/modules/orbit/target/release/jde-orbit"
(cd native && cargo test --locked -p jde-modules --test orbit -- --ignored --exact orbit_signed_interactive_roundtrip)
(cd native && cargo build --locked -p jde-modules --bin jde-module)
cli="$PWD/native/target/debug/jde-module"
demo="$(mktemp -d)"
profile="$demo/User/modules"
key="$("$cli" keygen "$demo/test.key")"
"$cli" pack modules/orbit/module.json "$JDE_ORBIT_BIN" "$demo/test.key" "$demo/JDE-Voyager.jdemod"
"$cli" --root "$profile" source add "$demo/JDE-Voyager.jdemod.json" "$key"
"$cli" --root "$profile" catalog
```

Launch a development build with `--user-data-dir "$demo"` and use **Browse Catalog and Updates** to review and install. Keep test keys disposable. The signed integration test exercises trust denial, a real HTTP server, profile storage across separate invocations, a local webhook, an approved Unix socket and revocation.

Run `node ui/check.cjs` from this directory with Playwright Core on the Node search path and `CHROMIUM` pointing to Chromium for offline interface tests in English and Russian. Set `JDE_ORBIT_BIN` to include local requests through the embedded interface, a test relay and the executable. These exercise script approval, collection routing, cookies, a response table, a mock server and a cancellable performance test. Other screens use fixture replies. Set `ORBIT_SCREENSHOTS` to capture both locales. Run the other `ui/*-check.cjs` files for focused checks of imports, authentication, variables, schemas, protocols, response inspection, snippets and icons. After editing the Voyager assets in `port/preview/icons/pebble`, use `node ui/icon-check.cjs --sync` to refresh the offline drawings and rerun the icon check.

To include the three opt-in transport checks, put OpenSSL 3, PostgreSQL 16 binaries and the repository's `cargo gc` wrapper on PATH and run `python3 -B modules/orbit/check_transports.py` from the repository root. The script creates disposable certificates, runs a private database on a random loopback port and stops it before deleting the test directory.

## Publish from this repository

A release maintainer generates one production Ed25519 key pair with `jde-module keygen` in a secure directory. Store the printed public key in the Actions repository variable `JDE_MODULE_PUBLIC_KEY` and the private file contents in the Actions secret `JDE_MODULE_SIGNING_KEY`. Never commit the private file, expose it in CI logs or use the disposable development key. This signature authenticates the module to JDE. Apple application signing is a separate operation.

The [CI workflow](../../.github/workflows/ci.yml) builds the editor with the public key and tests the exact Voyager binary independently. The [manual release workflow](../../.github/workflows/release.yml) checks the successful master run, signs the tested executable and verifies the key and uploaded digests. The same GitHub release holds the DMG, the terminal runner, both checksums, `JDE-Voyager.jdemod.json` and `JDE-Voyager.jdemod`. The catalog URL is `https://github.com/SomeMedic/JDE/releases/download/v<JDE-version>/JDE-Voyager.jdemod.json`. The downloader verifies the signed entry and package against the embedded publisher key. A subscribed profile follows its editor version when browsing updates.

Before release, bump the JDE version and build, align the app and manager package versions with the product and changelog, and check the Voyager compatibility range. Bump Voyager's own version for changed module contents. Keep the same publisher key for upgrades. A changed key requires an explicit trust decision.
