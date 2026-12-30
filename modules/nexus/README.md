# Hubble

JDE renamed **Nexus** to **Hubble** in 0.1.5. The module ID `jde.nexus` stays the same. See the [upgrade guide](../../docs/modules.md#updating-existing-modules).

Hubble is an optional MongoDB and Redis workspace for JDE on Apple silicon. The [Hubble mark](../../port/preview/icons/pebble/nexus.svg) identifies its editor tab. Both Rust drivers are built into the standalone module and run outside the editor process.

## Connect

In JDE 0.2.0, choose **Modules → Hubble → Install**, review its permissions and open it in a trusted project. Use **New Connection** to select MongoDB or Redis, enter the host and port, then test before saving. For MongoDB you can specify a database and an authentication database. For Redis choose the numeric database. Set TLS for encrypted connections. The drivers validate the server certificate. The connection form supports a direct endpoint and password authentication. It does not configure SRV discovery, Redis Cluster routing, Sentinel, client certificates or tunnels.

Each connection starts in read-only mode. To enable writes, edit that connection and clear **Read Only**. Use a server account with the minimum permissions you need. The module requests an interactive tab, outbound connections and secret storage. JDE stores remembered passwords in macOS Keychain, scoped to the module and profile. Changes to the target or login invalidate reuse of a saved password. Saved queries and query history can include literal data in local profile storage. Keep credentials out of queries.

## Work across modules

In JDE 0.2.0, select a published MongoDB or Redis port in [Buran](../../docs/modules.md#work-across-modules) to open a connection draft in Hubble. Review the target and enter credentials here before connecting. Link a saved connection or query to a Mission task to return to it later.

## Switch Between Files and Connections

Choose **Files** or **Hubble** at the top of the primary sidebar. Search and Source Control also open beside the current tab. Select **Hubble** to return to your tree without closing the query or disconnecting. Drag the normal sidebar divider to resize it. Use **+** to add a connection and **…** beside a connection to edit it.

On large servers, **Show more** and **Show previous** page through each branch independently. Older releases can show the navigator inside the Hubble tab. To switch to the native sidebar, update JDE, then choose **Manage JDE Modules → Browse Catalog and Updates** and update Hubble.

## Explore MongoDB

Select a database and collection in the navigator. Use **Documents** to filter, sort, page through rows and inspect nested fields. A page is limited to 100 documents and a bounded response size. If a large document exceeds the limit, use a projection in **Console**. Schema summaries are samples. Use the other tabs for indexes and collection statistics.

**Console** accepts a data-only subset of the MongoDB shell. It parses queries without running JavaScript. Try this on an orders collection.

```js
db.orders.find({status: "paid"}, {city: 1, total: 1}).sort({total: -1}).limit(20)
```

```js
db.orders.aggregate([
  {$match: {status: "paid"}},
  {$group: {_id: "$city", revenue: {$sum: "$total"}}},
  {$sort: {revenue: -1}},
  {$limit: 8}
])
```

Inspect the results as rows or JSON, plot numeric fields, or request an execution plan. Open an aggregation in the builder to reorder, edit or disable stages. Console and builder drafts for up to 16 previous collections stay in memory during the session. Save important queries before disconnecting. The query path rejects server-side code and aggregation write stages.

## Explore Redis

Use Redis 7 or later. Filter keys by pattern and step through cursor batches. A scan is a live view. A changing database can produce duplicate keys or empty batches before the cursor returns to zero. Inspect strings, hashes, lists, sets, sorted sets and streams. Streams are read-only. Large or unsupported values are protected from partial replacement. Expiration changes are separate from value edits. Replacing a value keeps its original expiration instant, including the time spent on the review screen.

## Review a change

For writes, check the operation, target and before/after values. Cancel to return to the editor. Each confirmation can run once and expires after two minutes. Dropping a collection also requires typing its name. Document replacement and deletion compare against the original document. Redis checks the original value and expiration atomically. If a conflict occurs, refresh and reconcile the change. These checks do not provide a multi-operation transaction or undo for schema operations.

If a write is interrupted, the server may already have applied it. Hubble closes the session on an uncertain outcome. Reconnect and verify the actual data before retrying.

See [verification](VERIFICATION.md) for the local test setup and [the module guide](../../docs/modules.md) for packaging.
