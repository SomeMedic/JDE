# Voyager CLI

`voyager-run` runs a reviewed local Postman v2.1 HTTP collection from a terminal or CI job. The runner uses Voyager's HTTP client and script runtime without opening JDE, reading an editor profile or signing into a service.

The earlier `orbit-run` Cargo target remains available for scripts. Older GitHub releases use that name for the download as well.

## Run a collection

For JDE 0.1.5 and later on an Apple silicon Mac, download `voyager-run-macos-arm64` and `voyager-run-macos-arm64.sha256` from the same [JDE release](https://github.com/SomeMedic/JDE/releases). In the download directory, run `shasum -a 256 -c voyager-run-macos-arm64.sha256`. Continue only if it reports OK. Run `chmod +x voyager-run-macos-arm64` and `./voyager-run-macos-arm64 --help`. Use that path in place of `voyager-run` below. The binary has an ad hoc signature and lacks Apple notarization.

Alternatively, build from the Voyager module directory with `cargo build --locked --release --bin voyager-run`. The binary is in the Cargo target directory under `release/voyager-run`.

```sh
voyager-run smoke.postman_collection.json \
  --origin https://api.example.test \
  --folder Smoke \
  --environment staging.postman_environment.json \
  --iteration-data cases.csv \
  --reporter junit --bail > report.xml
```

Passing the collection and origin authorizes real requests, including writes. Review the file and choose a disposable test service. Use the canonical origin with scheme, host and any non-default port. All requests must resolve to that origin, including requests changed by scripts. Redirects, proxies and automatic cookies are disabled. An error later in a run cannot undo earlier requests.

## Inputs

| Option | Behavior |
| --- | --- |
| `--origin` | Required HTTP or HTTPS origin. Paths, credentials, query strings and fragments are rejected. |
| `--folder` | Run one folder and its descendants by unique name or ID. Parent scripts and authentication still apply. Unknown or ambiguous selectors fail before sending. |
| `--environment`, `--globals` | Local JSON files with Postman `values` arrays. Keep secrets in private files outside source control. |
| `--iteration-data` | Local JSON array of objects or a UTF-8 `.csv` file with 1–256 unique nonempty column names. CSV values stay strings, including leading zeroes. Provide 1–100 data rows. Each record runs once. |
| `--iterations` | 1–100. Defaults to the data row count or one. If both are given the numbers must match. |
| `--timeout-ms` | Per-request HTTP deadline from 1 to 60000 ms. Defaults to 30000. |
| `--delay-request` | Delay between executions in milliseconds, including between iterations. Defaults to 0 and accepts up to 60000. |
| `--reporter` | Print `json` (default), `junit` XML or self-contained `html` to standard output. |
| `--allow-scripts` | Opt into reviewed inline JavaScript. Enabled scripts otherwise reject the collection before dispatch. Disabled events always stay disabled. |
| `--bail` | Stop at the first failing request. Script, transport and configuration errors always stop execution. |

Local variables override iteration data, environment, collection and globals in that order. Use `{{name}}` in raw URLs, query values, header values and bodies. Use `:id` path segments with Postman URL variables. Script changes stay in memory for the run.

Collections may contain nested folders, ordinary HTTP methods, a URL string or `url.raw`, header arrays, structured query parameters and raw text or JSON payloads. Disabled rows are omitted. Duplicate headers, file uploads, multipart forms, external scripts and non-HTTP protocols are unsupported. Each input file can contain up to 2 MiB. Plans are limited to 500 requests, 100 iterations and 1000 total executions including script jumps. Jumps cannot leave the selected folder.

The nearest request, folder or collection helper supplies authentication. Choose `noauth` to override inheritance. Bearer accepts a token, Basic and Digest accept a username and password, and API keys require a key, value and placement in a header or query. Use only these fields. Helpers require HTTPS or numeric loopback HTTP. Query values may be logged by a server. Generated credentials are added after pre-request scripts. Scripts may still read source variables and responses. Do not mix helpers with explicit Authorization headers.

## Scripts and reports

For each phase, scripts run from collection through enclosing folders to request. Voyager supports its local `pm` API including assertions, scope updates, `pm.execution.skipRequest()` and `pm.execution.setNextRequest()`. Approved scripts can read supplied variables and responses and send data to the permitted origin through requests. Review scripts before exposing secrets. Voyager disables events in its Postman exports, so explicitly review and enable the desired events in your local file before passing `--allow-scripts`.

The default JSON report contains a `results` array with one-based iteration and request numbers in depth-first order within the selected scope. Each entry includes HTTP status, elapsed milliseconds, assertion counts, skip state and a fixed error category. JUnit emits one test case per execution. HTML shows summary counts and a table that works offline. All three omit request names, URLs, payloads, response text, variable values, script output and assertion messages. A skipped request sends nothing and can still fail an assertion. Input errors always return a JSON diagnostic with exit code 2.

| Exit | Meaning |
| --- | --- |
| 0 | All dispatched requests returned 2xx and all executed assertions passed. |
| 1 | At least one request or assertion failed, including a rejected runtime destination. |
| 2 | Invalid arguments, input, unsupported collection or missing script consent. |

The file and iteration options follow [Newman](https://github.com/postmanlabs/newman). The use of a process exit status plus a machine-readable report follows the [Hurl test workflow](https://hurl.dev/docs/manual.html). Voyager accepts only local input files and requires one explicit origin.
