//! Render only numeric run metadata and fixed labels, even if a future runner
//! attaches request or response data to a result.
use serde_json::{Value, json};
use std::fmt::Write;

const MAX_RESULTS: usize = 1000;

fn number(row: &Value, key: &str) -> u64 {
    row[key].as_u64().unwrap_or(0)
}

// Preserve existing JSON diagnostics without forwarding arbitrary error text.
fn category(row: &Value) -> Option<&'static str> {
    const MESSAGES: &[&str] = &[
        "Request outside allowed origin",
        "Script execution failed",
        "HTTP request failed",
        "Unknown next request",
        "Execution limit exceeded",
        "Invalid HTTP URL",
        "Use HTTP(S) without embedded credentials or fragments",
        "Expected an array",
        "Expected a scalar value",
        "Missing variable name",
        "Unclosed variable",
        "Unresolved variable",
        "Expanded value exceeds 512 KiB",
        "Unsupported HTTP method",
        "Invalid header name",
        "Reserved routing or framing header",
        "Invalid header value",
        "Duplicate headers are unsupported",
        "Missing request URL",
        "Missing URL path variable",
        "Invalid URL path variable",
        "Invalid URL path",
        "URL exceeds 16 KiB",
        "Missing query key",
        "Invalid headers",
        "Headers exceed 64 KiB",
        "Missing HTTP method",
        "Invalid body",
    ];
    if row["error"].is_null() {
        return None;
    }
    let raw = row["error"].as_str().unwrap_or_default();
    Some(
        MESSAGES
            .iter()
            .copied()
            .find(|msg| *msg == raw)
            .unwrap_or("Execution failed"),
    )
}

fn json_report(rows: &[Value]) -> String {
    let results: Vec<_> = rows
        .iter()
        .map(|r| {
            json!({
                "iteration":number(r,"iteration"),"request":number(r,"request"),
                "status":r["status"].as_u64(),"ok":r["ok"]==true,"skipped":r["skipped"]==true,
                "assertions":number(r,"assertions"),"failedAssertions":number(r,"failedAssertions"),
                "elapsedMs":number(r,"elapsedMs"),"error":category(r)
            })
        })
        .collect();
    json!({"executions":rows.len(),"failed":rows.iter().filter(|r|r["ok"]!=true).count(),
        "skipped":rows.iter().filter(|r|r["skipped"]==true).count(),"results":results})
    .to_string()
}

fn seconds(ms: u128) -> String {
    format!("{}.{:03}", ms / 1000, ms % 1000)
}

fn junit(rows: &[Value], failures: usize, skipped: usize, total: u128) -> String {
    let errors = rows
        .iter()
        .filter(|r| r["ok"] != true && !r["error"].is_null())
        .count();
    let mut out = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<testsuite name="Voyager" tests="{}" failures="{}" errors="{errors}" skipped="{skipped}" time="{}">
"#,
        rows.len(),
        failures - errors,
        seconds(total)
    );
    for (i, row) in rows.iter().enumerate() {
        let _ = write!(
            out,
            r#"  <testcase classname="Voyager.Iteration{}" name="Request {} (execution {})" time="{}">"#,
            number(row, "iteration"),
            number(row, "request"),
            i + 1,
            seconds(number(row, "elapsedMs").into())
        );
        if row["ok"] != true {
            if !row["error"].is_null() {
                out.push_str(
                    r#"<error type="ExecutionError" message="Request execution failed"/>"#,
                );
            } else if number(row, "failedAssertions") > 0 {
                let _ = write!(
                    out,
                    r#"<failure type="AssertionFailure" message="{} failed assertions"/>"#,
                    number(row, "failedAssertions")
                );
            } else {
                let _ = write!(
                    out,
                    r#"<failure type="HttpStatus" message="HTTP status {}"/>"#,
                    number(row, "status")
                );
            }
        } else if row["skipped"] == true {
            out.push_str("<skipped/>");
        }
        out.push_str("</testcase>\n");
    }
    out.push_str("</testsuite>");
    out
}

fn html(rows: &[Value], failed: usize, skipped: usize, total: u128) -> String {
    let mut out = String::from(
        r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Voyager run report</title>
<style>
:root{color-scheme:dark;background:#202633;color:#edeeff;font:16px/1.5 system-ui,sans-serif}
body{max-width:62rem;margin:5vh auto;padding:0 1.25rem}
h1{font-size:clamp(1.7rem,5vw,2.4rem);margin:0}p{color:#c6cfe3;margin:.5rem 0 2rem}
section{overflow:auto;background:#292f40;border-radius:1rem}
table{width:100%;border-collapse:collapse;font-variant-numeric:tabular-nums;white-space:nowrap}
th,td{text-align:right;padding:.8rem 1rem}th{color:#c6cfe3;font-weight:500}
td:first-child,th:first-child{text-align:left}tbody tr{border-top:1px solid #40485c}
.pass{color:#9ff4d8}.fail{color:#ffabb4}.skip{color:#ffda8b}
</style></head><body><main><h1>Voyager run report</h1>"#,
    );
    let _ = write!(
        out,
        "<p>{} passed · {failed} failed · {skipped} skipped · {} s</p>",
        rows.len() - failed - skipped,
        seconds(total)
    );
    out.push_str("<section aria-label=\"Request results\"><table><thead><tr><th>Result</th><th>Iteration</th><th>Request</th><th>HTTP</th><th>Assertions</th><th>Failed</th><th>Time</th></tr></thead><tbody>");
    for r in rows {
        let (class, label) = if r["ok"] != true {
            (
                "fail",
                if r["error"].is_null() {
                    "Failed"
                } else {
                    "Error"
                },
            )
        } else if r["skipped"] == true {
            ("skip", "Skipped")
        } else {
            ("pass", "Passed")
        };
        let status = r["status"]
            .as_u64()
            .map(|s| s.to_string())
            .unwrap_or_else(|| "—".into());
        let _ = write!(
            out,
            r#"<tr><td class="{class}">{label}</td><td>{}</td><td>{}</td><td>{status}</td><td>{}</td><td>{}</td><td>{} ms</td></tr>"#,
            number(r, "iteration"),
            number(r, "request"),
            number(r, "assertions"),
            number(r, "failedAssertions"),
            number(r, "elapsedMs")
        );
    }
    out.push_str("</tbody></table></section></main></body></html>");
    out
}

pub(crate) fn render(kind: &str, report: &Value) -> String {
    let rows = report["results"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let rows = &rows[..rows.len().min(MAX_RESULTS)];
    let failed = rows.iter().filter(|r| r["ok"] != true).count();
    // A skipped HTTP request can still have failing pre-request assertions.
    let skipped = rows
        .iter()
        .filter(|r| r["ok"] == true && r["skipped"] == true)
        .count();
    let total = rows
        .iter()
        .map(|r| u128::from(number(r, "elapsedMs")))
        .sum();
    match kind {
        "junit" => junit(rows, failed, skipped, total),
        "html" => html(rows, failed, skipped, total),
        _ => json_report(rows),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reports_redact_untrusted_fields_and_keep_test_cases_unique() {
        let secret = "private</td><script>alert(1)</script>";
        let report = json!({"name":secret,"results":[
            {"iteration":1,"request":3,"ok":true,"elapsedMs":1002,"url":secret,"status":201},
            {"iteration":1,"request":3,"ok":false,"skipped":true,"failedAssertions":1,"elapsedMs":9},
            {"iteration":2,"request":3,"ok":true,"skipped":true},
            {"iteration":2,"request":secret,"ok":false,"error":secret,"status":secret},
            {"iteration":2,"request":4,"ok":false,"status":404}
        ]});
        for kind in ["html", "junit", "json"] {
            let text = render(kind, &report);
            assert!(!text.contains("private") && !text.contains("<script"));
        }
        let xml = render("junit", &report);
        assert!(xml.contains(r#"tests="5" failures="2" errors="1" skipped="1" time="1.011""#));
        assert!(xml.contains("Request 3 (execution 1)") && xml.contains("Request 3 (execution 2)"));
        assert_eq!(xml.matches("<skipped/>").count(), 1);
        assert_eq!(xml.matches("</testcase>").count(), 5);
        assert!(xml.contains("HTTP status 404"));
        assert!(render("html", &report).contains("1 passed · 3 failed · 1 skipped"));
    }
    #[test]
    fn json_preserves_runner_schema_and_fixed_diagnostics() {
        let report = json!({"executions":1,"failed":1,"skipped":0,"results":[
            {"iteration":1,"request":2,"status":null,"ok":false,"skipped":false,
             "assertions":0,"failedAssertions":0,"error":"HTTP request failed","elapsedMs":42}
        ]});
        assert_eq!(
            serde_json::from_str::<Value>(&render("json", &report)).unwrap(),
            report
        );
    }
    #[test]
    fn caps_result_count_and_accumulates_durations_without_overflow() {
        let rows = vec![json!({"ok":true,"elapsedMs":u64::MAX}); 1001];
        let report = json!({"results":rows});
        let xml = render("junit", &report);
        assert_eq!(xml.matches("<testcase ").count(), 1000);
        assert!(xml.contains(r#"time="18446744073709551615.000""#));
    }
}
