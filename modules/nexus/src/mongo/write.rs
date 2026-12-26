//! Writes are reachable only through the session's reviewed operation path.
use super::{
    Bson, Collection, Database, Document, MAX_TIME, Result, Value, doc, json, query, write_failure,
};
use mongodb::{
    IndexModel,
    options::{Collation, IndexOptions},
};

fn editable(value: &Value) -> Result<Document> {
    let d = query::document(value).map_err(|_| "invalid_document")?;
    // A replacement is always a document, never an update expression.
    if d.keys().any(|key| key.starts_with('$')) {
        return Err("invalid_document".into());
    }
    Ok(d)
}

fn numeric_guards(
    value: &Bson,
    path: &Bson,
    guards: &mut Vec<Bson>,
    depth: usize,
    path_cost: usize,
    budget: &mut usize,
) -> Result<()> {
    // Server equality treats numeric BSON types as comparable. A concurrent
    // change from Int32 to Long must still invalidate the before image.
    // A long field name with thousands of children would otherwise multiply
    // into a large command when constructing paths to the leaves.
    *budget = budget.checked_sub(path_cost).ok_or("limit_exceeded")?;
    if depth > 20 || guards.len() > 4096 {
        return Err("limit_exceeded".into());
    }
    match value {
        Bson::Document(d) => {
            for (key, v) in d {
                let field = doc! {"$getField":{"input":path.clone(),"field":{"$literal":key}}};
                numeric_guards(
                    v,
                    &field.into(),
                    guards,
                    depth + 1,
                    path_cost + key.len() + 64,
                    budget,
                )?;
            }
        }
        Bson::Array(a) => {
            for (pos, v) in a.iter().enumerate() {
                let item = doc! {"$arrayElemAt":[path.clone(),pos as i64]};
                numeric_guards(v, &item.into(), guards, depth + 1, path_cost + 40, budget)?;
            }
        }
        Bson::Int32(_) | Bson::Int64(_) | Bson::Double(_) | Bson::Decimal128(_) => {
            let kind = match value {
                Bson::Int32(_) => "int",
                Bson::Int64(_) => "long",
                Bson::Double(_) => "double",
                _ => "decimal",
            };
            guards.push(doc! {"$eq":[{"$type":path.clone()},kind]}.into());
            if matches!(value, Bson::Decimal128(_) | Bson::Double(0.0)) {
                guards.push(doc!{"$eq":[{"$toString":path.clone()},{"$toString":{"$literal":value.clone()}}]}.into());
            }
        }
        _ => {}
    }
    Ok(())
}

pub(super) fn condition(before: Document) -> Result<Document> {
    let id = before.get("_id").cloned().ok_or("invalid_document")?;
    let mut guards = Vec::new();
    let original = Bson::Document(before);
    let mut budget = 1024 * 1024;
    numeric_guards(
        &original,
        &Bson::String("$$ROOT".into()),
        &mut guards,
        0,
        8,
        &mut budget,
    )?;
    // Never use a document supplied by the UI as a match predicate. Preserve
    // arbitrary field names as literals, including dots and operator prefixes.
    // Evaluate nested guards only when the shape still matches.
    let same = doc! {"$eq":["$$ROOT", {"$literal":original}]};
    let expr = if guards.is_empty() {
        same
    } else {
        doc! {"$cond":[same,{"$and":guards},false]}
    };
    Ok(doc! {"_id":{"$eq":id},"$expr":expr})
}

pub(super) fn index(args: &Value) -> Result<IndexModel> {
    let keys = query::document(&args["key"]).map_err(|_| "invalid_index")?;
    let unique = args
        .get("unique")
        .map_or(Ok(false), |v| v.as_bool().ok_or("invalid_index"))?;
    if keys.is_empty() || keys.len() > 32 || (keys.len() == 1 && keys.contains_key("_id")) {
        return Err("invalid_index".into());
    }
    for (field, mode) in &keys {
        if field.is_empty()
            || field.starts_with('$')
            || field.chars().any(char::is_control)
            || !(matches!(mode, Bson::Int32(-1 | 1) | Bson::Int64(-1 | 1))
                || !unique && matches!(mode.as_str(), Some("text" | "hashed" | "2dsphere")))
        {
            return Err("invalid_index".into());
        }
    }
    let opts = IndexOptions::builder().unique(unique).build();
    Ok(IndexModel::builder().keys(keys).options(opts).build())
}

pub(super) fn index_name(args: &Value) -> Result<&str> {
    // MongoDB interprets '*' as dropping all indexes.
    args["name"]
        .as_str()
        .filter(|v| !matches!(*v, "" | "*" | "_id_") && !v.chars().any(char::is_control))
        .ok_or_else(|| "invalid_index".into())
}

pub(super) async fn execute(
    db: &Database,
    coll: &Collection<Document>,
    op: &str,
    args: &Value,
) -> Result<Value> {
    match op {
        "insert" => {
            coll.insert_one(editable(&args["document"])?)
                .await
                .map_err(write_failure)?;
        }
        "replace" | "delete" => {
            let before = editable(&args["before"])?;
            let binary = Collation::builder().locale("simple".to_owned()).build();
            let changed = if op == "replace" {
                let replacement = editable(&args["document"])?;
                if replacement.get("_id") != before.get("_id") {
                    return Err("invalid_document".into());
                }
                coll.replace_one(condition(before)?, replacement)
                    .collation(binary)
                    .await
                    .map_err(write_failure)?
                    .matched_count
            } else {
                coll.delete_one(condition(before)?)
                    .collation(binary)
                    .await
                    .map_err(write_failure)?
                    .deleted_count
            };
            if changed != 1 {
                return Err("conflict".into());
            }
        }
        "create_collection" => db
            .create_collection(coll.name())
            .await
            .map_err(write_failure)?,
        "drop_collection" => coll.drop().await.map_err(write_failure)?,
        "create_index" => {
            coll.create_index(index(args)?)
                .max_time(MAX_TIME)
                .await
                .map_err(write_failure)?;
        }
        "drop_index" => coll
            .drop_index(index_name(args)?)
            .max_time(MAX_TIME)
            .await
            .map_err(write_failure)?,
        _ => return Err("unknown_operation".into()),
    }
    Ok(json!({"changed":true}))
}
