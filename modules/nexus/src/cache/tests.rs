use super::*;
use std::collections::BTreeSet;

fn bulk(s: &str) -> Resp {
    Resp::BulkString(s.as_bytes().to_vec())
}

#[test]
fn values_round_trip_without_lossy_utf8_or_duplicate_fields() {
    assert_eq!(
        decode("string", Resp::BulkString(vec![255])).unwrap_err(),
        "unsupported_binary"
    );
    assert_eq!(
        decode("set", Resp::Array(vec![bulk("b"), bulk("a")])).unwrap(),
        json!(["a", "b"])
    );
    assert_eq!(
        decode("list", Resp::Array(vec![bulk("b"), bulk("a")])).unwrap(),
        json!(["b", "a"])
    );
    assert!(
        decode(
            "hash",
            Resp::Array(vec![bulk("x"), bulk("a"), bulk("x"), bulk("b")])
        )
        .is_err()
    );
    assert!(decode("zset", Resp::Array(vec![bulk("hi"), bulk("inf")])).is_err());
    assert_eq!(
        checked(json!("\n".repeat(MAX_BYTES / 2))).unwrap_err(),
        "result_too_large"
    );
}

async fn live() -> Cache {
    let port = std::env::var("NEXUS_REDIS_PORT")
        .expect("disposable Redis required")
        .parse::<u16>()
        .unwrap();
    let config: Config = serde_json::from_value(json!({
        "id":"redis-test","name":"Redis test","engine":"redis","host":"127.0.0.1",
        "port":port,"database":"0","username":"","authDb":"","tls":false,
        "readOnly":false,"hasPassword":false
    }))
    .unwrap();
    let (cache, detail) = Cache::connect(&config, "").await.unwrap();
    assert_eq!(detail["databases"], json!(["0"]));
    cache
}

#[tokio::test]
#[ignore = "NEXUS_REDIS_PORT must point at an isolated Redis 7+ server"]
async fn live_redis_change_preserves_expiration_and_conflicts_on_external_edits() {
    let mut store = live().await;
    let prefix = format!("nexus:typed:{}:", std::process::id());
    for (kind, first, second) in [
        ("string", json!("hello"), json!("world")),
        ("list", json!(["ab", "c"]), json!(["c", "c", "ab"])),
        ("set", json!(["a", "z"]), json!(["b", "z"])),
        ("hash", json!({"k":"v","y":"x"}), json!({"hello":"world"})),
        (
            "zset",
            json!([{"member":"a","score":1.0}]),
            json!([{"member":"z","score":-0.125}]),
        ),
    ] {
        let name = format!("{prefix}{kind}");
        let args = json!({"key":name,"type":kind,"value":first,"ttlMs":120000,"before":null});
        store.execute("redis_set", &args).await.unwrap();
        assert_eq!(
            store.execute("redis_set", &args).await.unwrap_err(),
            "conflict"
        );
        let before = store.get(&name).await.unwrap();
        assert_eq!(before["value"], first);
        let change = json!({"key":name,"type":kind,"value":second,"before":before});
        store.execute("redis_set", &change).await.unwrap();
        let latest = store.get(&name).await.unwrap();
        assert_eq!(latest["value"], second);
        assert!(latest["ttlMs"].as_i64().unwrap() > 0);
        assert_eq!(before["expiresAtMs"], latest["expiresAtMs"]);
        assert_eq!(
            store.execute("redis_set", &change).await.unwrap_err(),
            "conflict"
        );
        store
            .execute("redis_ttl", &json!({"key":name,"before":latest,"ttlMs":-1}))
            .await
            .unwrap();
        assert_eq!(
            store
                .execute("redis_delete", &json!({"key":name,"before":latest}))
                .await
                .unwrap_err(),
            "conflict"
        );
        let now = store.get(&name).await.unwrap();
        assert_eq!(now["ttlMs"], -1);
        store.read_only = true;
        for op in ["redis_set", "redis_delete", "redis_ttl"] {
            assert_eq!(
                store
                    .execute(op, &json!({"key":name,"before":now}))
                    .await
                    .unwrap_err(),
                "read_only"
            );
        }
        store.read_only = false;
        store
            .execute("redis_delete", &json!({"key":name,"before":now}))
            .await
            .unwrap();
        assert_eq!(store.get(&name).await.unwrap()["ttlMs"], -2);
    }
}

#[tokio::test]
#[ignore = "NEXUS_REDIS_PORT must point at an isolated Redis 7+ server"]
async fn live_redis_scan_bounds_streams_binary_and_read_limits() {
    let mut store = live().await;
    let prefix = format!("nexus:paged:{}:", std::process::id());
    let keys: Vec<_> = (0..51).map(|i| format!("{prefix}{i}")).collect();
    let mut inserts = redis::pipe();
    for key in &keys {
        inserts
            .cmd("SET")
            .arg(key)
            .arg("value")
            .arg("EX")
            .arg(120)
            .arg("NX");
    }
    inserts.query_async::<()>(&mut store.conn).await.unwrap();
    let mut seen = BTreeSet::new();
    let mut cursor = "0".to_string();
    for _ in 0..500 {
        let v = store
            .execute(
                "scan",
                &json!({"cursor":cursor,"pattern":format!("{prefix}*"),"limit":2}),
            )
            .await
            .unwrap();
        let values = v["keys"].as_array().unwrap();
        assert!(values.len() <= 2);
        seen.extend(values.iter().map(|k| k.as_str().unwrap().to_string()));
        cursor = v["cursor"].as_str().unwrap().into();
        if cursor == "0" {
            break;
        }
    }
    assert_eq!(cursor, "0");
    assert_eq!(seen, keys.into_iter().collect());
    assert_eq!(
        store
            .execute("scan", &json!({"limit":101}))
            .await
            .unwrap_err(),
        "invalid_limit"
    );
    assert_eq!(
        store
            .execute("scan", &json!({"cursor":"page-999999"}))
            .await
            .unwrap_err(),
        "invalid_cursor"
    );
    assert!(
        store.execute("redis_stats", &json!({})).await.unwrap()["stats"]["keys"]
            .as_i64()
            .unwrap()
            >= 51
    );
    let stream = format!("{prefix}stream");
    let id: String = cmd("XADD")
        .arg(&stream)
        .arg("*")
        .arg("state")
        .arg("ok")
        .query_async(&mut store.conn)
        .await
        .unwrap();
    let item = store.get(&stream).await.unwrap();
    assert_eq!(item["value"], json!([{"id":id,"fields":{"state":"ok"}}]));
    assert_eq!(
        store
            .execute("redis_delete", &json!({"key":stream,"before":item}))
            .await
            .unwrap_err(),
        "redis_type_unsupported"
    );
    let binary = format!("{prefix}binary");
    cmd("SET")
        .arg(&binary)
        .arg(vec![255u8])
        .query_async::<()>(&mut store.conn)
        .await
        .unwrap();
    assert_eq!(store.get(&binary).await.unwrap_err(), "unsupported_binary");
    let large = format!("{prefix}oversize");
    cmd("SET")
        .arg(&large)
        .arg("a".repeat(MAX_BYTES + 1))
        .query_async::<()>(&mut store.conn)
        .await
        .unwrap();
    assert_eq!(store.get(&large).await.unwrap_err(), "result_too_large");
    cmd("DEL")
        .arg(&[stream, binary, large])
        .query_async::<()>(&mut store.conn)
        .await
        .unwrap();
}

#[tokio::test]
#[ignore = "NEXUS_REDIS_PORT must point at an isolated Redis 7+ server"]
async fn live_redis_collision_and_field_expiry_leave_original_untouched() {
    let mut store = live().await;
    assert_eq!(
        store
            .execute("scan", &json!({"database":"1"}))
            .await
            .unwrap_err(),
        "invalid_database"
    );
    let name = format!("nexus:staging:{}:hash", std::process::id());
    let stage = format!("{name}\0jde.nexus.stage");
    store
        .execute(
            "redis_set",
            &json!({"key":name,"type":"hash","value":{"a":"v"},"before":null}),
        )
        .await
        .unwrap();
    let before = store.get(&name).await.unwrap();
    let change = json!({"key":name,"type":"hash","value":{"a":"changed"},"before":before});
    cmd("SET")
        .arg(&stage)
        .arg("do not overwrite")
        .arg("EX")
        .arg(120)
        .arg("NX")
        .query_async::<()>(&mut store.conn)
        .await
        .unwrap();
    assert_eq!(
        store.execute("redis_set", &change).await.unwrap_err(),
        "conflict"
    );
    assert_eq!(store.get(&name).await.unwrap(), before);
    assert_eq!(
        cmd("GET")
            .arg(&stage)
            .query_async::<String>(&mut store.conn)
            .await
            .unwrap(),
        "do not overwrite"
    );
    cmd("DEL")
        .arg(&stage)
        .query_async::<()>(&mut store.conn)
        .await
        .unwrap();
    let status = store.stats().await.unwrap();
    let version: Vec<_> = status["stats"]["version"]
        .as_str()
        .unwrap()
        .split('.')
        .take(2)
        .map(|s| s.parse::<u32>().unwrap())
        .collect();
    if version.as_slice() >= &[7, 4][..] {
        cmd("HPEXPIRE")
            .arg(&name)
            .arg(120000)
            .arg("FIELDS")
            .arg(1)
            .arg("a")
            .query_async::<()>(&mut store.conn)
            .await
            .unwrap();
        assert_eq!(
            store.execute("redis_set", &change).await.unwrap_err(),
            "redis_type_unsupported"
        );
        assert_eq!(store.get(&name).await.unwrap(), before);
    }
    store
        .execute("redis_delete", &json!({"key":name,"before":before}))
        .await
        .unwrap();
}

#[test]
fn scan_page_tokens_replay_the_original_redis_cursor_without_retaining_older_pages() {
    assert_eq!(scan_cursor("0").unwrap(), (0, 0));
    assert_eq!(
        scan_cursor("page-18446744073709551615-16").unwrap(),
        (u64::MAX, 16)
    );
    for token in ["page-8-0", "page-8-1000000000", "page-8", "-1", ""] {
        assert!(scan_cursor(token).is_err());
    }
}
