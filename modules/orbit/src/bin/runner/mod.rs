mod auth;
pub(crate) mod report;
mod request;
#[cfg(test)]
mod tests;
use super::{Config, Result, Url, Value, json};
pub(super) use request::variables;
use request::{enabled, rows};
use std::sync::{atomic::AtomicBool, mpsc};

pub(super) fn parse_url(raw: &str) -> Result<Url> {
    let url = Url::parse(raw).map_err(|_| "Invalid HTTP URL")?;
    if raw.chars().any(char::is_control)
        || raw.contains('\\')
        || !matches!(url.scheme(), "http" | "https")
        || !url.has_host()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("Use HTTP(S) without embedded credentials or fragments");
    }
    Ok(url)
}

struct Step<'a> {
    item: &'a Value,
    owners: Vec<&'a Value>,
    template: Value,
    auth: Option<&'a Value>,
}

// Keep the full ancestry for inherited auth and scripts, even when running a subtree.
fn folder_path(doc: &Value, selector: &str) -> Result<Vec<usize>> {
    let mut path = None;
    let mut pending = vec![(doc, Vec::new())];
    while let Some((folder, prefix)) = pending.pop() {
        if prefix.len() > 20 {
            return Err("Nesting limit exceeded");
        }
        for (index, child) in rows(&folder["item"])?.iter().enumerate() {
            if !child["item"].is_array() {
                continue;
            }
            let mut next = prefix.clone();
            next.push(index);
            if child["name"] == selector || child["id"] == selector {
                if path.is_some() {
                    return Err("Ambiguous folder selector. Use a unique folder ID");
                }
                path = Some(next.clone());
            }
            pending.push((child, next));
        }
    }
    path.ok_or("Folder not found")
}
fn script_source(event: &Value) -> Result<String> {
    if event["script"].get("src").is_some() {
        return Err("External scripts are unsupported");
    }
    match &event["script"]["exec"] {
        Value::String(s) => Ok(s.clone()),
        Value::Array(a) => Ok(a
            .iter()
            .map(|line| line.as_str().ok_or("Invalid script line"))
            .collect::<Result<Vec<_>>>()?
            .join("\n")),
        _ => Err("Expected inline script source"),
    }
}

fn collect<'a>(
    parent: &'a Value,
    owners: &mut Vec<&'a Value>,
    steps: &mut Vec<Step<'a>>,
    cfg: &Config,
    path: &[usize],
) -> Result<()> {
    if owners.len() > 20 {
        return Err("Nesting limit exceeded");
    }
    owners.push(parent);
    for event in rows(&parent["event"])?.iter().filter(|e| enabled(e)) {
        if !cfg.scripts {
            return Err("Review the collection and pass --allow-scripts to run enabled scripts");
        }
        if !matches!(event["listen"].as_str(), Some("test" | "prerequest"))
            || script_source(event)?.len() > 65536
        {
            return Err("Invalid script phase or script exceeds 64 KiB");
        }
    }
    if parent["item"].is_array() && parent.get("request").is_none() {
        if let Some((&index, remaining)) = path.split_first() {
            collect(&parent["item"][index], owners, steps, cfg, remaining)?;
        } else {
            for child in rows(&parent["item"])? {
                collect(child, owners, steps, cfg, &[])?;
            }
        }
    } else if parent.get("request").is_some() && parent.get("item").is_none() {
        if steps.len() >= 500 {
            return Err("Collection exceeds 500 requests");
        }
        let auth = std::iter::once(&parent["request"]["auth"])
            .chain(owners.iter().rev().map(|o| &o["auth"]))
            .find(|a| !a.is_null() && a["type"] != "inherit")
            .filter(|a| a["type"] != "noauth");
        if let Some(helper) = auth {
            auth::validate(helper, &cfg.origin)?;
        }
        let template = request::template(parent)?;
        let url = template["url"].as_str().ok_or("Missing URL")?;
        if !url.contains("{{") && parse_url(url)?.origin() != cfg.origin.origin() {
            return Err("Request outside allowed origin");
        }
        steps.push(Step {
            item: parent,
            owners: owners.clone(),
            template,
            auth,
        });
    } else {
        return Err("Invalid collection item");
    }
    owners.pop();
    Ok(())
}

#[derive(Default)]
struct Outcome {
    assertions: usize,
    failed: usize,
    skipped: bool,
    status: Option<u64>,
    next: Option<Value>,
}

impl Step<'_> {
    fn scripts(
        &self,
        cfg: &mut Config,
        req: &mut Value,
        response: Option<&Value>,
        result: &mut Outcome,
    ) -> Result<()> {
        let phase = if response.is_some() {
            "test"
        } else {
            "prerequest"
        };
        for owner in &self.owners {
            for event in rows(&owner["event"])?
                .iter()
                .filter(|e| enabled(e) && e["listen"] == phase)
            {
                let mut input = cfg.scopes.clone();
                input["request"] = req.clone();
                input["script"] = script_source(event)?.into();
                input["phase"] = phase.into();
                input["scriptOwnerName"] =
                    owner.get("name").unwrap_or(&owner["info"]["name"]).clone();
                input["folderPath"] = Value::Array(
                    self.owners[1..self.owners.len() - 1]
                        .iter()
                        .map(|f| f["name"].clone())
                        .collect(),
                );
                if let Some(res) = response {
                    input["response"] = res.clone();
                }
                let mut output =
                    orbit_scripts::execute(input).map_err(|_| "Script execution failed")?;
                for key in ["environment", "globals", "collectionVariables", "variables"] {
                    cfg.scopes[key] = output[key].take();
                }
                for test in rows(&output["tests"])? {
                    if test["skipped"] != true {
                        result.assertions += 1;
                        result.failed += usize::from(test["ok"] != true);
                    }
                }
                if let Some(next) = output.get("nextRequest") {
                    result.next = Some(next.clone());
                }
                if output["skipRequest"] == true {
                    result.skipped = true;
                    return Ok(());
                }
                if response.is_none() {
                    *req = output["request"].take();
                }
            }
        }
        Ok(())
    }
    fn execute(&self, cfg: &mut Config, result: &mut Outcome) -> Result<()> {
        let mut req = self.template.clone();
        self.scripts(cfg, &mut req, None, result)?;
        if result.skipped {
            return Ok(());
        }
        let mut sent = request::compile(&req, self.item, cfg)?;
        let mut authorized;
        let wire = if let Some(helper) = self.auth {
            authorized = sent.clone();
            auth::apply(helper, &cfg.scopes, &mut authorized)?;
            &authorized
        } else {
            &sent
        };
        let response = orbit_http::run(
            wire,
            &AtomicBool::new(false),
            &mpsc::channel().1,
            &mut |_| {},
        )
        .map_err(|_| "HTTP request failed")?;
        result.status = response["status"].as_u64();
        sent["id"] = req["id"].take();
        sent["name"] = req["name"].take();
        self.scripts(cfg, &mut sent, Some(&response), result)
    }
}

pub(super) fn run(doc: &Value, cfg: &mut Config) -> Result<Value> {
    if !doc["info"]["name"].is_string()
        || !doc["item"].is_array()
        || doc["info"]["schema"]
            .as_str()
            .is_some_and(|v| !v.contains("/v2.1.0/"))
    {
        return Err("Expected a Postman v2.1 collection");
    }
    let mut steps = Vec::new();
    let path = cfg
        .folder
        .as_deref()
        .map(|name| folder_path(doc, name))
        .transpose()?
        .unwrap_or_default();
    collect(doc, &mut Vec::new(), &mut steps, cfg, &path)?;
    if steps.is_empty() || steps.len() * cfg.iterations > 1000 {
        return Err("Plan must include 1 to 1000 request executions");
    }
    cfg.scopes["collectionVariables"] = variables(&doc["variable"])?;
    cfg.scopes["collectionName"] = doc["info"]["name"].clone();
    cfg.scopes["collectionId"] = doc["info"]["_postman_id"].clone();
    cfg.scopes["iterationCount"] = cfg.iterations.into();
    let mut report = Vec::new();
    let mut failed = 0;
    let mut skipped = 0;
    'runs: for iteration in 0..cfg.iterations {
        cfg.scopes["iteration"] = iteration.into();
        cfg.scopes["iterationData"] = cfg
            .data
            .get(iteration)
            .cloned()
            .unwrap_or_else(|| json!({}));
        let mut index = 0;
        while let Some(step) = steps.get(index) {
            if !report.is_empty() && cfg.delay > 0 {
                std::thread::sleep(std::time::Duration::from_millis(cfg.delay));
            }
            let mut outcome = Outcome::default();
            let start = std::time::Instant::now();
            let mut error = step.execute(cfg, &mut outcome).err();
            let mut next = index + 1;
            if let Some(target) = outcome.next {
                if target.is_null() {
                    next = steps.len();
                } else if let Some(i) = steps
                    .iter()
                    .position(|s| s.item["id"] == target)
                    .or_else(|| steps.iter().position(|s| s.item["name"] == target))
                {
                    next = i;
                } else {
                    error = Some("Unknown next request");
                }
            }
            if report.len() == 999 && (next < steps.len() || iteration + 1 < cfg.iterations) {
                error = Some("Execution limit exceeded");
            }
            let ok = error.is_none()
                && outcome.failed == 0
                && (outcome.skipped || outcome.status.is_some_and(|s| (200..300).contains(&s)));
            failed += usize::from(!ok);
            skipped += usize::from(outcome.skipped);
            report.push(json!({"iteration":iteration+1,"request":index+1,"status":outcome.status,"ok":ok,"skipped":outcome.skipped,
                "assertions":outcome.assertions,"failedAssertions":outcome.failed,"elapsedMs":start.elapsed().as_millis(),"error":error}));
            if error.is_some() || (!ok && cfg.bail) {
                break 'runs;
            }
            index = next;
        }
    }
    Ok(json!({"executions":report.len(),"failed":failed,"skipped":skipped,"results":report}))
}
