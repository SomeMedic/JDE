//! Bounded MongoDB reads and canonical Extended JSON at the SDK boundary.
use super::{
    Bson, Collection, Database, Document, MAX_BYTES, MAX_TIME, Result, Value, doc, failure, json,
};
use futures_util::TryStreamExt;
use mongodb::Cursor;

pub(super) fn validate(v: &Value, depth: usize) -> Result<()> {
    if depth > 64 {
        return Err("limit_exceeded".into());
    }
    match v {
        Value::Array(values) => {
            for value in values {
                validate(value, depth + 1)?
            }
        }
        Value::Object(map) => {
            for (name, value) in map {
                if name.contains('\0') {
                    return Err("invalid_query".into());
                }
                // Also covers stages in $lookup, $facet and $unionWith, plus
                // expressions buried inside filters, projections and accumulators.
                if matches!(
                    name.as_str(),
                    "$out"
                        | "$merge"
                        | "$function"
                        | "$accumulator"
                        | "$where"
                        | "$code"
                        | "$eval"
                        | "$changeStream"
                        | "$currentOp"
                        | "$listLocalSessions"
                        | "$listSessions"
                        | "$changeStreamSplitLargeEvent"
                        | "$listSampledQueries"
                        | "$queryStats"
                ) || name.starts_with("$_internal")
                {
                    return Err("unsafe_query".into());
                }
                validate(value, depth + 1)?;
            }
        }
        // JavaScript transports larger integers exactly only as $numberLong.
        Value::Number(n)
            if (n.is_i64() || n.is_u64())
                && n.as_i64()
                    .is_none_or(|i| i.unsigned_abs() > 9_007_199_254_740_991) =>
        {
            return Err("invalid_query".into());
        }
        _ => {}
    }
    Ok(())
}

pub(super) fn document(value: &Value) -> Result<Document> {
    let object = value.as_object().ok_or("invalid_query")?;
    validate(value, 0)?;
    Document::try_from(object.clone()).map_err(|_| "invalid_query".into())
}

fn optional(args: &Value, key: &str) -> Result<Document> {
    args.get(key)
        .map(document)
        .unwrap_or_else(|| Ok(Document::new()))
}

fn page(args: &Value) -> Result<(u64, usize)> {
    let number = |key: &str, default| {
        args.get(key)
            .map_or(Ok(default), |v| v.as_u64().ok_or("invalid_pagination"))
    };
    let (skip, limit) = (number("skip", 0)?, number("limit", 16)?);
    if skip > i64::MAX as u64 || !(1..=100).contains(&limit) {
        return Err("invalid_pagination".into());
    }
    Ok((skip, limit as usize))
}

fn pipeline(args: &Value, skip: u64, limit: usize) -> Result<Vec<Document>> {
    let stages = args["pipeline"].as_array().ok_or("invalid_query")?;
    if stages.len() > 64 {
        return Err("limit_exceeded".into());
    }
    let mut list = Vec::with_capacity(stages.len() + 2);
    for value in stages {
        let stage = document(value)?;
        if stage.len() != 1 {
            return Err("invalid_query".into());
        }
        match stage.keys().next().map(String::as_str) {
            Some(
                "$addFields" | "$bucket" | "$bucketAuto" | "$collStats" | "$count" | "$densify"
                | "$documents" | "$facet" | "$fill" | "$geoNear" | "$graphLookup" | "$group"
                | "$indexStats" | "$limit" | "$lookup" | "$match" | "$project" | "$redact"
                | "$replaceRoot" | "$replaceWith" | "$sample" | "$search" | "$searchMeta" | "$set"
                | "$setWindowFields" | "$skip" | "$sort" | "$sortByCount" | "$unionWith" | "$unset"
                | "$unwind" | "$vectorSearch",
            ) => {}
            _ => return Err("unsafe_query".into()),
        }
        list.push(stage);
    }
    if skip > 0 {
        list.push(doc! {"$skip":skip as i64})
    }
    list.push(doc! {"$limit":limit as i64+1});
    Ok(list)
}

fn sort_spec(args: &Value) -> Result<Document> {
    let mut sort = optional(args, "sort")?;
    if !sort.contains_key("_id") {
        sort.insert("_id", 1);
    }
    if sort.len() > 32
        || sort.values().any(|v| {
            !matches!(v, Bson::Int32(-1 | 1) | Bson::Int64(-1 | 1))
                && v.as_document()
                    .is_none_or(|obj| obj.len() != 1 || !obj.contains_key("$meta"))
        })
    {
        return Err("invalid_query".into());
    }
    Ok(sort)
}

async fn read_page(mut cursor: Cursor<Document>, limit: usize) -> Result<Value> {
    let mut rows = Vec::with_capacity(limit);
    let mut bytes = 0;
    while cursor.advance().await.map_err(failure)? {
        if rows.len() == limit {
            return Ok(json!({"rows":rows,"more":true}));
        }
        // Avoid expanding a multi-megabyte value to a tree of owned BSON and
        // Extended JSON objects just to reject it at the bridge.
        if cursor.current().as_bytes().len() > MAX_BYTES {
            return Err("limit_exceeded".into());
        }
        let row = cursor.deserialize_current().map_err(failure)?;
        let value = Bson::Document(row).into_canonical_extjson();
        bytes += serde_json::to_vec(&value)
            .map_err(|_| "database_error")?
            .len();
        if bytes > MAX_BYTES {
            return Err("limit_exceeded".into());
        }
        rows.push(value);
    }
    Ok(json!({"rows":rows,"more":false}))
}

async fn explain(db: &Database, command: Document) -> Result<Value> {
    let plan = db
        .run_command(doc! {
            "explain":command,
            "verbosity":"queryPlanner",
            "maxTimeMS":MAX_TIME.as_millis() as i64
        })
        .await
        .map_err(failure)?;
    Ok(json!({"plan":Bson::Document(plan).into_canonical_extjson()}))
}

pub(super) async fn execute(
    db: &Database,
    coll: &Collection<Document>,
    op: &str,
    args: &Value,
) -> Result<Value> {
    let (skip, limit) = page(args)?;
    if op == "aggregate" || (op == "explain" && args.get("pipeline").is_some()) {
        let stages = pipeline(args, skip, limit)?;
        if op == "explain" {
            return explain(
                db,
                doc! {"aggregate":coll.name(),"pipeline":stages,"cursor":{},"allowDiskUse":false},
            )
            .await;
        }
        let cursor = coll
            .aggregate(stages)
            .batch_size(limit as u32 + 1)
            .allow_disk_use(false)
            .max_time(MAX_TIME)
            .await
            .map_err(failure)?;
        return read_page(cursor, limit).await;
    }
    let filter = optional(args, "filter")?;
    if op == "count" {
        return Ok(
            json!({"total":coll.count_documents(filter).max_time(MAX_TIME).await.map_err(failure)?}),
        );
    }
    let sort = sort_spec(args)?;
    let projection = optional(args, "projection")?;
    if op == "explain" {
        return explain(
            db,
            doc! {
                "find":coll.name(), "filter":filter, "sort":sort, "projection":projection,
                "skip":skip as i64, "limit":limit as i64
            },
        )
        .await;
    }
    // Count on the server. Fetch one lookahead document so concurrent inserts
    // or deletes between the count and find do not decide whether "Next" works.
    let total = coll
        .count_documents(filter.clone())
        .max_time(MAX_TIME)
        .await
        .map_err(failure)?;
    let cursor = coll
        .find(filter)
        .projection(projection)
        .sort(sort)
        .skip(skip)
        .limit(limit as i64 + 1)
        .batch_size(limit as u32 + 1)
        .max_time(MAX_TIME)
        .allow_disk_use(false)
        .await
        .map_err(failure)?;
    let mut response = read_page(cursor, limit).await?;
    response["total"] = json!(total);
    Ok(response)
}

pub(super) async fn indexes(coll: &Collection<Document>) -> Result<Value> {
    let mut indexes = Vec::new();
    let mut cursor = coll
        .list_indexes()
        .max_time(MAX_TIME)
        .await
        .map_err(failure)?;
    while let Some(index) = cursor.try_next().await.map_err(failure)? {
        let options = index.options.unwrap_or_default();
        let name = options.name.ok_or("invalid_index")?;
        let unique = options.unique.unwrap_or(false) || name == "_id_";
        indexes.push(json!({"name":name,"key":index.keys,"unique":unique,
            "sparse":options.sparse.unwrap_or(false),"hidden":options.hidden.unwrap_or(false),
            "expireAfterSeconds":options.expire_after.map(|d|d.as_secs())}));
    }
    Ok(json!({"indexes":indexes}))
}

pub(super) async fn stats(db: &Database, name: &str) -> Result<Value> {
    let mut info = db
        .run_command(doc! {"collStats":name,"scale":1,"maxTimeMS":MAX_TIME.as_millis() as i64})
        .await
        .map_err(failure)?;
    // No storage-engine internals, hosts or operation-level data in the UI.
    let mut fields = Document::new();
    for field in [
        "ns",
        "count",
        "size",
        "avgObjSize",
        "storageSize",
        "nindexes",
        "totalIndexSize",
        "totalSize",
        "capped",
    ] {
        if let Some(value) = info.remove(field) {
            fields.insert(field, value);
        }
    }
    Ok(json!({"stats":fields}))
}

pub(super) async fn schema(coll: &Collection<Document>) -> Result<Value> {
    // Inspect only the first 128 documents. Group and count BSON types on
    // the server so even a collection of large or sensitive values stays local.
    let stages = [
        doc! {"$limit":128},
        doc! {"$facet":{
            "documents":[{"$count":"n"}],
            "fields":[{"$project":{"kv":{"$objectToArray":"$$ROOT"}}},{"$unwind":"$kv"},
                {"$group":{"_id":"$kv.k","types":{"$addToSet":{"$type":"$kv.v"}},"count":{"$sum":1}}},
                {"$sort":{"_id":1}},{"$limit":2049},
                {"$project":{"_id":0,"name":"$_id","types":1,"count":1}}]
        }},
        doc! {"$project":{"sampled":{"$ifNull":[{"$arrayElemAt":["$documents.n",0]},0]},"fields":1}},
    ];
    let mut cursor = coll
        .aggregate(stages)
        .allow_disk_use(false)
        .max_time(MAX_TIME)
        .await
        .map_err(failure)?;
    let result = cursor
        .try_next()
        .await
        .map_err(failure)?
        .ok_or("database_error")?;
    if result
        .get_array("fields")
        .map_err(|_| "database_error")?
        .len()
        > 2048
    {
        return Err("limit_exceeded".into());
    }
    Ok(Bson::Document(result).into_relaxed_extjson())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_pages_do_not_mutate_user_order() {
        let args = json!({"sort":{"status":-1,"date":1}});
        let fields = sort_spec(&args).unwrap();
        assert_eq!(
            fields.keys().map(String::as_str).collect::<Vec<_>>(),
            ["status", "date", "_id"]
        );
        assert_eq!(
            sort_spec(&json!({"sort":{"_id":-1}})).unwrap(),
            doc! {"_id":-1}
        );
        assert_eq!(page(&args), Ok((0, 16)));
        for bad in [
            json!({"limit":101}),
            json!({"limit":-1}),
            json!({"skip":"1"}),
            json!({"limit":12.5}),
        ] {
            assert_eq!(page(&bad).unwrap_err(), "invalid_pagination");
        }
    }

    #[test]
    fn bounded_pipeline_rejects_embedded_mutations_and_invalid_stages() {
        let args = json!({"pipeline":[{"$match":{"price":{"$gte":20}}},{"$limit":20}]});
        let stages = pipeline(&args, 2, 7).unwrap();
        assert_eq!(stages[1], doc! {"$limit":20});
        assert_eq!(stages[2], doc! {"$skip":2_i64});
        assert_eq!(stages[3], doc! {"$limit":8_i64});
        for bad in [
            json!({"$match":{},"$limit":1}),
            json!({"$merge":"orders"}),
            json!({"$lookup":{"from":"orders","as":"view","pipeline":[{"$out":"overwrite"}]}}),
            json!({"$set":{"total":{"$function":{"body":"disabled"}}}}),
            json!({"$futureStage":1}),
        ] {
            assert!(pipeline(&json!({"pipeline":[bad]}), 0, 1).is_err());
        }
    }
}
