use super::*;
use mongodb::bson::{DateTime, oid::ObjectId};

fn config(port: u16) -> Config {
    serde_json::from_value(json!({
        "id":"test.mongo","name":"Mongo test","engine":"mongo","host":"127.0.0.1",
        "port":port,"database":"nexus_driver_test","authDb":"admin","username":"",
        "tls":false,"readOnly":false,"hasPassword":false
    }))
    .unwrap()
}

#[test]
fn endpoint_options_are_explicit_and_never_relax_tls() {
    let mut c = config(27017);
    c.username = "alice".into();
    c.tls = true;
    let options = client_options(&c, "a@b/c?d").unwrap();
    assert_eq!(options.direct_connection, Some(true));
    assert_eq!(options.retry_writes, Some(false));
    assert_eq!(options.tls, Some(Tls::Enabled(TlsOptions::default())));
    assert_eq!(options.credential.unwrap().source.as_deref(), Some("admin"));
    c.host = "user@example.invalid/?tls=false".into();
    assert!(client_options(&c, "").is_err());
    c.host = "/tmp/test.sock".into();
    assert!(client_options(&c, "").is_err());
    for name in ["", "a.b", "a/b", "a$", "admin\0foo"] {
        assert!(database_name(name).is_err());
    }
    assert!(collection_name("orders.archive").is_ok());
    assert!(collection_name("orders\0archive").is_err());
}

#[test]
fn canonical_ejson_round_trips_without_coercions() {
    let original = doc! {"_id":ObjectId::new(),"arr":[i64::MAX,i64::MIN,3_i32,3_i64,3.0_f64,-0.0_f64],
    "when":DateTime::from_millis(1_750_000_123_456),"embedded":{"$name":"value","a.b":false}};
    let wire = Bson::Document(original.clone()).into_canonical_extjson();
    assert_eq!(wire["arr"][0]["$numberLong"], i64::MAX.to_string());
    assert_eq!(wire["arr"][1]["$numberLong"], i64::MIN.to_string());
    assert_eq!(wire["arr"][2], json!({"$numberInt":"3"}));
    assert_eq!(wire["arr"][4], json!({"$numberDouble":"3.0"}));
    assert_eq!(wire["arr"][5], json!({"$numberDouble":"-0.0"}));
    assert_eq!(query::document(&wire).unwrap(), original);
    assert!(query::document(&json!({"n":9_007_199_254_740_992_i64})).is_err());
    assert!(query::document(&json!({"n":u64::MAX})).is_err());
    assert!(query::document(&json!({"bad":{"$numberInt":"2147483648"}})).is_err());
    assert!(query::document(&json!({"bad":{"$oid":"123"}})).is_err());
    assert_eq!(
        query::document(&json!({"price":{"$gte":5000}})).unwrap(),
        doc! {"price":{"$gte":5000}}
    );
}

#[test]
fn scripting_and_mutating_stages_fail_at_any_depth() {
    for k in [
        "$out",
        "$merge",
        "$where",
        "$function",
        "$accumulator",
        "$code",
        "$changeStream",
    ] {
        let nested = json!({"$facet":{"revenue":[{"$lookup":{"pipeline":[{(k):"x"}]}}]}});
        assert_eq!(query::document(&nested).unwrap_err(), "unsafe_query");
    }
    assert!(query::document(&json!({"$match":{"note":"$out"}})).is_ok());
    assert!(query::document(&json!({"$group":{"_id":"$city","n":{"$sum":1}}})).is_ok());
    assert!(query::document(&json!({"$out\0":"copy"})).is_err());
    let huge = json!({"x":"X".repeat(MAX_BYTES)});
    assert_eq!(bounded(huge).unwrap_err(), "limit_exceeded");
}

#[test]
fn compare_and_swap_has_a_literal_document_and_guarded_id() {
    assert!(write::condition(doc! {"value":"no id"}).is_err());
    let before = doc! {"_id":{"tenant":"a","ref":2},"$cash":"$price","items":[{"a.b":13_i64}]};
    let predicate = write::condition(before.clone()).unwrap();
    assert_eq!(
        predicate.get_document("_id").unwrap().get("$eq"),
        before.get("_id")
    );
    let tests = predicate
        .get_document("$expr")
        .unwrap()
        .get_array("$cond")
        .unwrap();
    let cmp = tests[0].as_document().unwrap().get_array("$eq").unwrap();
    assert_eq!(
        cmp[1]
            .as_document()
            .unwrap()
            .get_document("$literal")
            .unwrap(),
        &before
    );
    assert_eq!(
        tests[1]
            .as_document()
            .unwrap()
            .get_array("$and")
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn only_individual_secondary_indexes_can_be_removed() {
    for name in ["*", "_id_", "", "price\0"] {
        assert!(write::index_name(&json!({"name":name})).is_err())
    }
    for key in [
        json!({"_id":1}),
        json!({"x":0}),
        json!({"x":"unknown"}),
        json!({"x":{"$gt":1}}),
        json!({}),
    ] {
        assert!(write::index(&json!({"key":key})).is_err());
    }
    let model = write::index(&json!({"key":{"status":1,"createdAt":-1},"unique":true})).unwrap();
    assert_eq!(
        model.keys.keys().map(String::as_str).collect::<Vec<_>>(),
        ["status", "createdAt"]
    );
    assert!(write::index(&json!({"key":{"x":"text"},"unique":true})).is_err());
    assert!(write::index(&json!({"key":{"x":"text"}})).is_ok());
}

async fn run(mongo: &mut Mongo, name: &str, op: &str, mut args: Value) -> Result<Value> {
    args["database"] = json!("nexus_driver_test");
    args["collection"] = json!(name);
    mongo.execute(op, &args).await
}

#[tokio::test]
#[ignore = "Requires an isolated, disposable local mongod on NEXUS_MONGO_PORT"]
async fn live_mongo_paging_aggregations_and_conditional_writes() {
    let port = std::env::var("NEXUS_MONGO_PORT").unwrap().parse().unwrap();
    let config = config(port);
    let (mut driver, info) = Mongo::connect(&config, "").await.unwrap();
    let name = format!("orders_{}", ObjectId::new().to_hex());
    assert!(
        info["databases"]
            .as_array()
            .unwrap()
            .contains(&json!(&config.database))
    );
    run(&mut driver, &name, "create_collection", json!({}))
        .await
        .unwrap();
    let collection = driver
        .client
        .database(&config.database)
        .collection::<Document>(&name);
    collection.insert_many((0..1024).map(|id|doc!{
        "_id":id,"status":if id%2==0 {"paid"}else{"pending"},"total":id as i64*100,
        "meta":[{"v":7_i32}],"long":i64::MAX,"date":DateTime::from_millis(1_750_000_123_456),
    })).await.unwrap();
    let names = run(&mut driver, &name, "collections", json!({}))
        .await
        .unwrap();
    assert!(
        names["collections"]
            .as_array()
            .unwrap()
            .contains(&json!(name))
    );
    let args = json!({"filter":{"status":"paid","total":{"$gte":5000}},"sort":{"total":-1},
        "projection":{"total":1,"_id":0},"skip":1,"limit":5});
    let result = run(&mut driver, &name, "find", args.clone()).await.unwrap();
    assert_eq!(result["total"], 487);
    assert_eq!(result["rows"].as_array().unwrap().len(), 5);
    assert_eq!(result["rows"][0], json!({"total":{"$numberLong":"102000"}}));
    assert_eq!(result["more"], true);
    assert!(run(&mut driver, &name, "explain", args).await.unwrap()["plan"].is_object());
    let pipeline = json!({"pipeline":[{"$match":{"status":"paid"}},{"$group":{"_id":"$status","n":{"$sum":1}}}]});
    assert_eq!(
        run(&mut driver, &name, "aggregate", pipeline.clone())
            .await
            .unwrap()["rows"][0]["n"]["$numberInt"],
        "512"
    );
    assert!(run(&mut driver, &name, "explain", pipeline).await.unwrap()["plan"].is_object());
    assert_eq!(
        run(&mut driver, &name, "schema", json!({})).await.unwrap()["sampled"],
        128
    );
    assert_eq!(
        run(&mut driver, &name, "stats", json!({})).await.unwrap()["stats"]["count"],
        1024
    );
    for args in [json!({"limit":101}), json!({"limit":0}), json!({"skip":-1})] {
        assert_eq!(
            run(&mut driver, &name, "find", args).await.unwrap_err(),
            "invalid_pagination"
        )
    }
    run(
        &mut driver,
        &name,
        "create_index",
        json!({"key":{"total":1}}),
    )
    .await
    .unwrap();
    assert!(
        run(&mut driver, &name, "indexes", json!({})).await.unwrap()["indexes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["name"] == "total_1")
    );
    run(&mut driver, &name, "drop_index", json!({"name":"total_1"}))
        .await
        .unwrap();
    let before = run(&mut driver, &name, "find", json!({"filter":{"_id":0}}))
        .await
        .unwrap()["rows"][0]
        .clone();
    assert_eq!(before["long"]["$numberLong"], i64::MAX.to_string());
    let mut modified = before.clone();
    modified["status"] = json!("delivered");
    let edit = json!({"before":before,"document":modified});
    driver.read_only = true;
    for op in [
        "replace",
        "delete",
        "insert",
        "create_index",
        "drop_index",
        "drop_collection",
        "create_collection",
    ] {
        assert_eq!(
            run(&mut driver, &name, op, edit.clone()).await.unwrap_err(),
            "read_only"
        )
    }
    driver.read_only = false;
    // A numeric type change is invisible to ordinary BSON equality.
    collection
        .update_one(doc! {"_id":0}, doc! {"$set":{"meta.0.v":7_i64}})
        .await
        .unwrap();
    assert_eq!(
        run(&mut driver, &name, "replace", edit.clone())
            .await
            .unwrap_err(),
        "conflict"
    );
    collection
        .update_one(doc! {"_id":0}, doc! {"$set":{"meta.0.v":7_i32}})
        .await
        .unwrap();
    run(&mut driver, &name, "replace", edit.clone())
        .await
        .unwrap();
    assert_eq!(
        run(&mut driver, &name, "delete", edit).await.unwrap_err(),
        "conflict"
    );
    let saved = collection.find_one(doc! {"_id":0}).await.unwrap().unwrap();
    assert_eq!(saved.get_i64("long").unwrap(), i64::MAX);
    assert_eq!(saved.get_str("status").unwrap(), "delivered");
    run(&mut driver, &name, "delete", json!({"before":modified}))
        .await
        .unwrap();
    run(&mut driver, &name, "insert", json!({"document":before}))
        .await
        .unwrap();
    assert_eq!(
        run(&mut driver, &name, "insert", json!({"document":before}))
            .await
            .unwrap_err(),
        "duplicate_key"
    );
    // A very large next row should only drive the pager, never force a
    // full materialization of that row or truncate it into an editable one.
    collection
        .insert_one(doc! {"_id":1024,"blob":"x".repeat(MAX_BYTES)})
        .await
        .unwrap();
    let tail = run(&mut driver, &name, "find", json!({"skip":1023,"limit":1}))
        .await
        .unwrap();
    assert_eq!(tail["more"], true);
    assert_eq!(
        run(&mut driver, &name, "find", json!({"skip":1024,"limit":1}))
            .await
            .unwrap_err(),
        "limit_exceeded"
    );
    let projected = run(
        &mut driver,
        &name,
        "find",
        json!({"skip":1024,"limit":1,"projection":{"_id":1}}),
    )
    .await
    .unwrap();
    assert_eq!(projected["more"], false);
    assert_eq!(projected["rows"][0], json!({"_id":{"$numberInt":"1024"}}));
    run(&mut driver, &name, "drop_collection", json!({}))
        .await
        .unwrap();
}
