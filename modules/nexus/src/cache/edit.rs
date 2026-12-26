//! Exactly one write after a reviewed before-image, on the same connection
//! through WATCH and EXEC. Never retry a conflict or ambiguous network error.
use super::{Cache, MAX_BYTES, MAX_MEMBERS, Reply, error, key};
use redis::{Cmd, cmd};
use serde_json::{Value, json};
use std::collections::HashSet;

const MAX_TTL_MS: i64 = 315_360_000_000;
const MAX_JS_INTEGER: i64 = (1 << 53) - 1;

fn ttl(args: &Value) -> Result<Option<i64>, String> {
    args.get("ttlMs")
        .map(|v| {
            v.as_i64()
                .filter(|n| matches!(n, -1 | 1..=MAX_TTL_MS))
                .ok_or("invalid_ttl".into())
        })
        .transpose()
}

fn string(value: &Value) -> Result<&str, String> {
    value.as_str().ok_or("invalid_value".into())
}

fn members(value: &Value) -> Result<&[Value], String> {
    value
        .as_array()
        .filter(|a| (1..=MAX_MEMBERS).contains(&a.len()))
        .map(Vec::as_slice)
        .ok_or("invalid_value".into())
}

fn append_value(c: &mut Cmd, kind: &str, value: &Value) -> Result<(), String> {
    match kind {
        "string" => {
            c.arg(string(value)?);
        }
        "hash" => {
            let fields = value
                .as_object()
                .filter(|o| (1..=MAX_MEMBERS).contains(&o.len()))
                .ok_or("invalid_value")?;
            for (name, v) in fields {
                c.arg(name).arg(string(v)?);
            }
        }
        "list" | "set" => {
            let mut seen = HashSet::new();
            for item in members(value)? {
                let v = string(item)?;
                if kind == "set" && !seen.insert(v) {
                    return Err("invalid_value".into());
                }
                c.arg(v);
            }
        }
        "zset" => {
            let mut seen = HashSet::new();
            for item in members(value)? {
                let member = string(&item["member"])?;
                let score = item["score"]
                    .as_f64()
                    .filter(|n| n.is_finite())
                    .ok_or("invalid_value")?;
                if !seen.insert(member) || item.as_object().is_none_or(|fields| fields.len() != 2) {
                    return Err("invalid_value".into());
                }
                c.arg(score.to_string()).arg(member);
            }
        }
        _ => return Err("redis_type_unsupported".into()),
    }
    Ok(())
}

fn expiry(args: &Value, current: &Value) -> Result<(&'static str, i64), String> {
    match ttl(args)? {
        Some(-1) => Ok(("persistent", 0)),
        Some(n) => Ok(("PX", n)),
        None => match current["expiresAtMs"].as_i64() {
            Some(-1 | -2) => Ok(("persistent", 0)),
            Some(n @ 1..=MAX_JS_INTEGER) => Ok(("PXAT", n)),
            _ => Err("invalid_ttl".into()),
        },
    }
}

fn matches_snapshot(before: &Value, current: &Value) -> bool {
    if before.is_null() {
        return current["type"] == "none";
    }
    // ttlMs naturally decreases. Only the exact absolute server timestamp can
    // distinguish normal time passing from someone else rescheduling expiry.
    if current["type"] == "none"
        || ["key", "type", "expiresAtMs"]
            .iter()
            .any(|k| before[*k] != current[*k])
    {
        return false;
    }
    if current["type"] == "zset" {
        // JavaScript can re-encode a score of 1.0 as 1 on the roundtrip.
        let (Some(a), Some(b)) = (before["value"].as_array(), current["value"].as_array()) else {
            return false;
        };
        return a.len() == b.len()
            && a.iter().zip(b).all(|(a, b)| {
                a["member"] == b["member"] && a["score"].as_f64() == b["score"].as_f64()
            });
    }
    before["value"] == current["value"]
}

fn mutation(op: &str, args: &Value, current: &Value) -> Result<Cmd, String> {
    let name = key(args)?;
    let before = args.get("before").ok_or("invalid_request")?;
    if !matches_snapshot(before, current) {
        return Err("conflict".into());
    }
    if current["type"] == "stream" {
        return Err("redis_type_unsupported".into());
    }
    if before.is_null() && op != "redis_set" {
        return Err("conflict".into());
    }
    match op {
        "redis_delete" => {
            let mut c = cmd("DEL");
            c.arg(name);
            Ok(c)
        }
        "redis_ttl" => {
            let time = ttl(args)?.ok_or("invalid_ttl")?;
            let mut c = cmd(if time == -1 { "PERSIST" } else { "PEXPIRE" });
            c.arg(name);
            if time > 0 {
                c.arg(time);
            }
            Ok(c)
        }
        "redis_set" => {
            let kind = string(&args["type"])?;
            if !before.is_null() && current["type"] != kind {
                return Err("invalid_value".into());
            }
            let (mode, time) = expiry(args, current)?;
            // Leave room to read the key back with its metadata. JSON
            // escaping, and not only the raw UTF-8 bytes, counts here.
            if serde_json::to_vec(&(name, &args["value"]))
                .map_err(|_| "invalid_value")?
                .len()
                + 128
                > MAX_BYTES
            {
                return Err("result_too_large".into());
            }
            let mut c = cmd("EVAL");
            c.arg(include_str!("replace.lua"))
                .arg(2)
                .arg(name)
                .arg(format!("{name}\0jde.nexus.stage"))
                .arg(kind)
                .arg(mode)
                .arg(time);
            append_value(&mut c, kind, &args["value"])?;
            Ok(c)
        }
        _ => Err("invalid_request".into()),
    }
}

impl Cache {
    pub(super) async fn edit(&mut self, op: &str, args: &Value) -> Reply {
        if self.read_only {
            return Err("read_only".into());
        }
        let name = key(args)?;
        // Clear any pending WATCH left by cancellation before the last EXEC.
        redis::pipe()
            .cmd("UNWATCH")
            .cmd("WATCH")
            .arg(name)
            .query_async::<()>(&mut self.conn)
            .await
            .map_err(error)?;
        let result = self.compare_and_write(name, op, args).await;
        if result.is_err() {
            let _ = cmd("UNWATCH").query_async::<()>(&mut self.conn).await;
        }
        result
    }

    async fn compare_and_write(&mut self, name: &str, op: &str, args: &Value) -> Reply {
        let current = self.get(name).await?;
        let command = mutation(op, args, &current)?;
        let result: Option<(i64,)> = redis::pipe()
            .atomic()
            .add_command(command)
            .query_async(&mut self.conn)
            .await
            .map_err(|e| {
                if e.is_timeout() || e.is_io_error() {
                    "write_outcome_unknown".into()
                } else {
                    error(e)
                }
            })?;
        match result {
            Some((1,)) => Ok(json!({"changed":true})),
            Some((-1,)) => Err("permission_denied".into()),
            Some((-2,)) => Err("redis_type_unsupported".into()),
            Some((0,)) if op == "redis_ttl" && args["ttlMs"] == -1 => Ok(json!({"changed":false})),
            None | Some((0,)) => Err("conflict".into()),
            _ => Err("write_outcome_unknown".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_deadline_survives_roundtrip_and_external_ttl_conflicts() {
        let mut current = json!({"key":"cart","type":"string","value":"hello","ttlMs":1234,"expiresAtMs":123456789});
        let args = json!({"key":"cart","type":"string","value":"new","before":current});
        current["ttlMs"] = json!(777);
        assert!(mutation("redis_set", &args, &current).is_ok());
        assert_eq!(expiry(&args, &current).unwrap(), ("PXAT", 123456789));
        current["expiresAtMs"] = json!(123456790);
        assert_eq!(
            mutation("redis_set", &args, &current).err().as_deref(),
            Some("conflict")
        );
    }
    #[test]
    fn invalid_ttl_and_missing_before_do_not_modify_a_key() {
        for n in [
            json!(0),
            json!(false),
            json!(-2),
            json!(null),
            json!(315360000001_i64),
            json!("123"),
        ] {
            assert!(ttl(&json!({"ttlMs":n})).is_err());
        }
        let args = json!({"key":"item","type":"string","value":"new"});
        let current = json!({"key":"item","type":"none"});
        assert!(mutation("redis_set", &args, &current).is_err());
        assert!(
            mutation(
                "redis_delete",
                &json!({"key":"item","before":null}),
                &current
            )
            .is_err()
        );
    }
    #[test]
    fn malformed_collection_edits_are_rejected_before_publication() {
        for (kind, v) in [
            ("hash", json!({})),
            ("list", json!([])),
            ("set", json!(["x", "x"])),
            (
                "zset",
                json!([{"member":"a","score":1},{"member":"a","score":2}]),
            ),
            ("stream", json!([])),
            ("list", json!([1])),
            ("hash", json!({"x":false})),
        ] {
            assert!(append_value(&mut cmd("EVAL"), kind, &v).is_err());
        }
    }
}
