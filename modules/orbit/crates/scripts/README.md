# Voyager request scripts

Voyager runs each approved script in its own [QuickJS runtime](https://docs.rs/rquickjs/latest/rquickjs/struct.Runtime.html). A pre-request script can edit a request or skip it. A post-response script can check the result and save values for subsequent requests. Only run scripts you trust. They can read supplied headers, bodies and variables, place values in logs, and alter the destination or contents of a future request.

## Pre-request example

```js
const id = pm.iterationData.get("id")
if (id == null) {
    pm.execution.skipRequest()
} else {
    pm.variables.set("id", id)
    pm.request.url.update(pm.variables.replaceIn("{{base}}/items/{{id}}"))
    pm.request.url.query.upsert({ key: "details", value: "true" })
    pm.request.headers.upsert({ key: "Accept", value: "application/json" })
}
```

## Post-response example

```js
pm.test("Item loaded", () => {
    pm.response.to.have.status(200)
    pm.response.to.have.header("Content-Type")
    pm.response.to.have.jsonSchema({
        type: "object",
        required: ["id"],
        properties: { id: { type: "integer", minimum: 1 } }
    })
    pm.environment.set("lastId", pm.response.json().id)
})
pm.test("Latency under 500 ms", () => {
    pm.expect(pm.response.responseTime).to.be.below(500)
})
console.info(pm.info.requestName, pm.response.code)
```

## Variables and control flow

- `pm.variables` resolves keys in local, iteration, environment, collection and global order. Writes always affect the local scope. `pm.environment`, `pm.collectionVariables` and `pm.globals` operate on a single scope. They offer `get`, `has`, `set`, `unset`, `clear`, `replaceIn` and `toObject`. `pm.iterationData` is read-only.
- `replaceIn` substitutes a single pass of placeholders in a string. Unknown placeholders stay intact. Supported [dynamic variables](https://learning.postman.com/docs/tests-and-scripts/write-scripts/variables-list/) include timestamps, GUIDs and UUIDs, random numbers, booleans, colors, names, email addresses, dates, locations, network addresses and sample text. See `src/sandbox.js` → `dynamic` for the exact names. Random values are for test data only. Synthetic domains use reserved example addresses.
- `pm.info` exposes the event name, request ID and name, iteration and iteration count. When the host supplies names, `pm.execution.location` contains the collection, folders and request. Its `current` property identifies the script owner. Scope metadata lives on `pm.environment` and `pm.collectionVariables`, separate from the variable maps.
- `pm.execution.skipRequest()` applies only before dispatch. `pm.execution.setNextRequest(nameOrId)` selects a subsequent request during collection execution. Pass `null` to stop. The host resolves the target and enforces run limits.
- Older collections can use `postman` environment and global variable getters, setters and clear methods, `postman.getResponseHeader`, `postman.setNextRequest`, boolean assignments to `tests[name]` and the globals `environment`, `globals`, `data`, `iteration`, `responseBody`, `responseCode`, `responseTime` and `responseHeaders`.

## Requests and responses

- `pm.request` exposes `method`, `url`, `headers`, `body` and `toJSON()`. Use `body.raw` and `body.update(text)` for raw body text. The URL supports `update(text)`, `toString()`, `getHost()`, `getRemote()`, `getPath()`, `getQueryString()`, `getPathWithQuery()`, `addQueryParams()`, `removeQueryParams()` and a mutable `query` list. Untouched query pairs preserve their original encoding. New query values are escaped, with template placeholders left intact.
- Header and query lists provide `get`, `has`, `one`, `add`, `upsert`, `remove`, `clear`, `count`, `idx`, `all`, `each`, `map`, `filter`, `find`, `populate`, `toJSON` and `toObject`. Header keys are case insensitive. Adding a header with the same key replaces its value. Query names are case sensitive and can repeat.
- `pm.cookies.has`, `get` and `toObject` read a snapshot of the supplied Cookie header and a visible Set-Cookie value in the response. Scripts cannot access the host cookie jar. A supplied HTTP header remains readable through the headers API.
- `pm.response` exists during tests. It provides `code`, `status`, `reason()`, `headers`, `responseTime`, `responseSize`, `text()`, `json()` and `toJSON()`. For gRPC use `statusCode`, `metadata`, `trailers` and `messages.idx(i).data`.

## Assertions and limits

`pm.test(name, fn)` records independent results, including callback and Promise tests. `pm.test.skip` and `pm.test.index()` are available. The [Postman test API](https://learning.postman.com/docs/tests-and-scripts/write-scripts/postman-sandbox-reference/pm-test-expect/) and [Chai expect interface](https://www.chaijs.com/api/bdd/) informed this subset. Assertions cover equality, deep JSON comparisons, types, own and nested properties, ordered membership, length, regular expressions, ranges, truthiness, exceptions and negation. Check `pm.response.to.have.status`, `header`, `body`, `jsonBody`, `jsonSchema` and common HTTP status categories such as `to.be.success`. Unsupported matchers raise errors. Use `console.log`, `info`, `warn`, `error` or `debug` for captured diagnostics.

`pm.response.to.have.jsonSchema(schema)` and `pm.expect(value).to.have.jsonSchema(schema)` use a local subset of [JSON Schema draft-07](https://json-schema.org/draft-07). It covers types, enums, constants, object properties and dependencies, array items and uniqueness, numeric and string constraints, logical combinations, conditionals and local JSON Pointer references. Formats include date, date-time, email, hostname, UUID, IPv4, URI and URI reference with basic syntax checks. The validator reports the first mismatch. It does not embed Ajv, fetch references, resolve nested schema IDs, coerce values or apply defaults. Unsupported keywords, external references, invalid patterns, nesting over 48 levels and work exceeding 24,000 validation steps raise errors even for negated assertions.

There are no file, process, network, timer, package, vault or module-loading bindings. Features such as `pm.sendRequest`, `pm.execution.runRequest`, `pm.cookies.jar` and `pm.require` are unavailable. A Promise or callback that cannot complete through local microtasks fails the script.

## Response visualizers

Post-response scripts can call [`pm.visualizer.set(template, data)`](https://learning.postman.com/docs/tests-and-scripts/write-scripts/postman-sandbox-reference/pm-visualizer) with a string and an optional JSON object or array. The script captures a snapshot of the data. Use `pm.visualizer.clear()` to remove it. Compiler options and template scripts are unsupported.

The last call determines the result. The host receives `visualizer: {template, data}` for a new view, `visualizer: null` for a clear operation and no field if unchanged. Rust limits the UTF-8 template to 32 KiB and the serialized view to 256 KiB. Treat both fields as untrusted input.

## Host contract

Call `src/lib.rs` → `execute` with a JSON object containing `script`, `phase` (`prerequest` or `test`) and `request`. Tests also require `response` with a numeric `status`, textual `statusText`, header map, body string, `elapsedMs` and `bytes`. Optional maps are `variables`, `iterationData`, `environment`, `collectionVariables` and `globals`. Optional metadata includes `requestName`, `iteration`, `iterationCount`, `environmentName`, `environmentId`, `collectionName`, `collectionId`, `folderPath` and `scriptOwnerName`.

The result contains the complete request, `skipRequest`, optional `nextRequest`, all four writable scope maps, `tests` and `logs`. Replace the maps to preserve deletions. An absent `nextRequest` preserves the default order. An explicit `null` ends the run. Tests provide `name`, `ok` and optionally `error` or `skipped`. Logs provide `level` and `body`. Uncaught errors discard the result. The host owns consent, request validation, dispatch and persistence. It must recheck the final destination and permissions after any edits.

Limits per invocation are 64 KiB of source, 2 MiB of serialized input data, 1 MiB of script output, 100 tests, 100 log entries, a 16 MiB JS heap and a 384 KiB JS stack. QuickJS checks a 300 ms wall-clock deadline at interrupt points. The runtime shares the host process. The deadline is cooperative and native operations can finish later.

Run `cargo gc test -p orbit-scripts --locked` from the Voyager workspace to exercise the runtime and resource limits.
