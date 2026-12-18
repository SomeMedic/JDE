//! Explicit, single-origin Postman collection execution for terminal and CI.
#![forbid(unsafe_code)]
mod runner;

use reqwest::Url;
use serde_json::{Value, json};
use std::{env, fs::File, io::Read, process::ExitCode};

type Result<T> = std::result::Result<T, &'static str>;
const USAGE: &str = "orbit-run COLLECTION.json --origin https://api.example.test
  [--folder NAME_OR_ID] [--environment FILE] [--globals FILE] [--iteration-data FILE.json|FILE.csv]
  [--reporter json|junit|html] [--delay-request 0..60000]
  [--iterations 1..100] [--timeout-ms 1..60000] [--allow-scripts] [--bail]

Runs the specified collection against exactly one HTTP(S) origin.
Review each collection before running. Enabled scripts require --allow-scripts.
Outputs a redacted report to stdout (JSON by default). Exit 0 passed, 1 failed, 2 invalid input.";

struct Config {
    origin: Url,
    iterations: usize,
    timeout: usize,
    folder: Option<String>,
    delay: u64,
    scripts: bool,
    bail: bool,
    scopes: Value,
    data: Vec<Value>,
}

fn read_input(path: &str) -> Result<Vec<u8>> {
    let file = File::open(path).map_err(|_| "Cannot open input file")?;
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return Err("Expected a regular file");
    }
    let mut bytes = Vec::new();
    file.take(2_097_153)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read input file")?;
    if bytes.len() > 2_097_152 {
        return Err("Input exceeds 2 MiB");
    }
    Ok(bytes)
}

fn read_json(path: &str) -> Result<Value> {
    serde_json::from_slice(&read_input(path)?).map_err(|_| "Invalid JSON input")
}

fn csv_data(bytes: &[u8]) -> Result<Vec<Value>> {
    let mut reader = csv::Reader::from_reader(bytes);
    let headers = reader.headers().map_err(|_| "Invalid CSV header")?.clone();
    let mut seen = std::collections::BTreeSet::new();
    if headers.is_empty()
        || headers.len() > 256
        || headers
            .iter()
            .any(|key| key.trim().is_empty() || !seen.insert(key))
    {
        return Err("CSV requires 1 to 256 unique, nonempty column names");
    }
    let mut rows = Vec::new();
    for record in reader.records() {
        if rows.len() == 100 {
            return Err("Supply up to 100 CSV data rows");
        }
        let record = record.map_err(|_| "Invalid CSV record or column count")?;
        let row: serde_json::Map<_, _> = headers
            .iter()
            .zip(record.iter())
            .map(|(key, value)| (key.to_owned(), Value::from(value)))
            .collect();
        rows.push(Value::Object(row));
    }
    if rows.is_empty() {
        return Err("Supply at least one CSV data row");
    }
    Ok(rows)
}

fn execute(args: &[String]) -> Result<(Value, &str)> {
    let path = args
        .first()
        .filter(|s| !s.starts_with('-'))
        .ok_or("Pass a collection file and --origin. See --help")?;
    let mut opts = std::collections::BTreeMap::new();
    let mut iter = args[1..].iter();
    while let Some(k) = iter.next() {
        let v = match k.as_str() {
            "--allow-scripts" | "--bail" => "",
            "--origin" | "--iterations" | "--environment" | "--globals" | "--iteration-data"
            | "--timeout-ms" | "--folder" | "--delay-request" | "--reporter" => iter
                .next()
                .filter(|s| !s.starts_with('-'))
                .ok_or("Missing option value")?
                .as_str(),
            _ => return Err("Unknown option. See --help"),
        };
        if opts.insert(k.as_str(), v).is_some() {
            return Err("Duplicate option");
        }
    }
    let reporter = *opts.get("--reporter").unwrap_or(&"json");
    if !matches!(reporter, "json" | "html" | "junit") {
        return Err("Use json, html or junit for --reporter");
    }
    let delay = opts
        .get("--delay-request")
        .unwrap_or(&"0")
        .parse::<u64>()
        .ok()
        .filter(|n| *n <= 60000)
        .ok_or("Use 0 to 60000 ms for --delay-request")?;
    let folder = opts.get("--folder").map(|v| v.to_string());
    if folder.as_ref().is_some_and(|s| s.trim().is_empty()) {
        return Err("Missing folder name or ID");
    }
    let raw = *opts.get("--origin").ok_or("Required --origin is missing")?;
    let origin = runner::parse_url(raw)?;
    if raw.trim_end_matches('/') != origin.origin().ascii_serialization()
        || origin.path() != "/"
        || origin.query().is_some()
    {
        return Err("Specify a canonical HTTP(S) origin without path, credentials or query");
    }
    let mut scopes = json!({"variables":{},"environment":{},"globals":{}});
    for (flag, key) in [("--environment", "environment"), ("--globals", "globals")] {
        if let Some(path) = opts.get(flag) {
            let v = read_json(path)?;
            if !v["values"].is_array() {
                return Err("Expected a Postman variable file with values");
            }
            scopes[key] = runner::variables(&v["values"])?;
            if key == "environment" {
                scopes["environmentName"] = v["name"].clone();
            }
        }
    }
    let data: Vec<Value> = if let Some(path) = opts.get("--iteration-data")
        && std::path::Path::new(path)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("csv"))
    {
        csv_data(&read_input(path)?)?
    } else if let Some(path) = opts.get("--iteration-data") {
        let Value::Array(rows) = read_json(path)? else {
            return Err("Expected a JSON array of records");
        };
        if rows.is_empty() || rows.len() > 100 || !rows.iter().all(Value::is_object) {
            return Err("Supply 1 to 100 JSON objects");
        }
        rows
    } else {
        Vec::new()
    };
    let iterations = opts
        .get("--iterations")
        .map(|v| v.parse::<usize>())
        .transpose()
        .map_err(|_| "Invalid iteration count")?
        .unwrap_or(data.len().max(1));
    if !(1..=100).contains(&iterations) || (!data.is_empty() && data.len() != iterations) {
        return Err("Use 1 to 100 iterations matching the number of data rows");
    }
    let timeout = opts
        .get("--timeout-ms")
        .unwrap_or(&"30000")
        .parse()
        .map_err(|_| "Invalid timeout")?;
    if !(1..=60000).contains(&timeout) {
        return Err("Use 1 to 60000 ms");
    }
    let mut cfg = Config {
        origin,
        iterations,
        timeout,
        folder,
        delay,
        scripts: opts.contains_key("--allow-scripts"),
        bail: opts.contains_key("--bail"),
        scopes,
        data,
    };
    Ok((runner::run(&read_json(path)?, &mut cfg)?, reporter))
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os()
        .skip(1)
        .map(|s| s.into_string())
        .collect::<std::result::Result<_, _>>()
        .unwrap_or_default();
    if args == ["--help"] || args == ["-h"] {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let (report, code) = match execute(&args) {
        Ok((report, kind)) => {
            let code = if report["failed"] == 0 { 0 } else { 1 };
            (runner::report::render(kind, &report), code)
        }
        Err(msg) => (json!({"error":msg}).to_string(), 2),
    };
    println!("{report}");
    ExitCode::from(code)
}
