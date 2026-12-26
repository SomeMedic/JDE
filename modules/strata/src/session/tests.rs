use super::*;

fn cancel() -> AtomicBool {
    AtomicBool::new(false)
}
fn session() -> Session {
    let mut session = Session::new();
    session.handle("connect",json!({"config":{"id":"test","name":"Test","engine":"sqlite","database":":memory:","readOnly":false}}),&cancel()).unwrap();
    session
        .handle(
            "query",
            json!({"sql":"CREATE TABLE customers(id INTEGER PRIMARY KEY,name TEXT)"}),
            &cancel(),
        )
        .unwrap();
    session.handle("query",json!({"sql":"CREATE TABLE orders(id INTEGER PRIMARY KEY,customer_id INTEGER NOT NULL REFERENCES customers(id),status TEXT DEFAULT 'new',note TEXT)"}),&cancel()).unwrap();
    session
        .handle(
            "query",
            json!({"sql":"INSERT INTO customers VALUES(1,'First')"}),
            &cancel(),
        )
        .unwrap();
    session
        .handle(
            "query",
            json!({"sql":"INSERT INTO orders VALUES(1,1,'new',NULL)"}),
            &cancel(),
        )
        .unwrap();
    session
        .handle("commit", json!({"confirmed":true}), &cancel())
        .unwrap();
    session
}
fn edit() -> Value {
    json!({"schema":"main","table":"orders","changes":[{"kind":"update","original":{"id":1,"customer_id":1,"status":"new","note":null},"values":{"status":"paid"}}]})
}

#[test]
fn reviewed_write_stays_uncommitted_until_explicit_commit_or_rollback() {
    let mut s = session();
    let review = s.handle("review_changes", edit(), &cancel()).unwrap();
    let applied = s
        .handle(
            "apply_changes",
            json!({"reviewId":review["reviewId"]}),
            &cancel(),
        )
        .unwrap();
    assert_eq!(applied["committed"], false);
    assert_eq!(applied["transaction"]["state"], "open");
    assert!(s.handle("commit", json!({}), &cancel()).is_err());
    s.handle("rollback", json!({"confirmed":true}), &cancel())
        .unwrap();
    let data = s
        .handle("data", json!({"schema":"main","table":"orders"}), &cancel())
        .unwrap();
    assert_eq!(data["rows"][0][2], "new");
    let review = s.handle("review_changes", edit(), &cancel()).unwrap();
    s.handle(
        "apply_changes",
        json!({"reviewId":review["reviewId"]}),
        &cancel(),
    )
    .unwrap();
    s.handle("commit", json!({"confirmed":true}), &cancel())
        .unwrap();
    let data = s
        .handle("data", json!({"schema":"main","table":"orders"}), &cancel())
        .unwrap();
    assert_eq!(data["rows"][0][2], "paid");
}

#[test]
fn optimistic_conflict_rolls_back_whole_batch() {
    let mut s = session();
    let mut args = edit();
    args["changes"][0]["original"]["status"] = json!("external");
    let review = s.handle("review_changes", args, &cancel()).unwrap();
    assert!(
        s.handle(
            "apply_changes",
            json!({"reviewId":review["reviewId"]}),
            &cancel()
        )
        .unwrap_err()
        .contains("conflict")
    );
    assert_eq!(s.transaction, "idle");
    assert_eq!(
        s.handle("data", json!({"schema":"main","table":"orders"}), &cancel())
            .unwrap()["rows"][0][2],
        "new"
    );
}

#[test]
fn connection_replacement_and_stale_review_require_explicit_decisions() {
    let mut s = session();
    let review = s.handle("review_changes", edit(), &cancel()).unwrap();
    assert!(
        s.handle("apply_changes", json!({"reviewId":"another"}), &cancel())
            .is_err()
    );
    assert!(
        s.handle(
            "apply_changes",
            json!({"reviewId":review["reviewId"]}),
            &cancel()
        )
        .is_err()
    );
    s.handle("begin", json!({}), &cancel()).unwrap();
    assert!(s.handle("disconnect", json!({}), &cancel()).is_err());
    assert!(
        s.handle("query", json!({"sql":"/* hidden */ COMMIT"}), &cancel())
            .is_err()
    );
}

#[test]
fn schema_relations_metadata_and_plan_are_real_sqlite_results() {
    let mut s = session();
    let schema = s.handle("schema", json!({}), &cancel()).unwrap();
    assert_eq!(schema["tables"].as_array().unwrap().len(), 2);
    let structure = s
        .handle(
            "structure",
            json!({"schema":"main","table":"orders"}),
            &cancel(),
        )
        .unwrap();
    assert_eq!(structure["primaryKey"], json!(["id"]));
    assert_eq!(structure["foreignKeys"][0]["referencedTable"], "customers");
    let relations = s.handle("relations", json!({}), &cancel()).unwrap();
    assert_eq!(relations["relationships"].as_array().unwrap().len(), 1);
    let plan = s
        .handle(
            "explain",
            json!({"sql":"SELECT * FROM orders WHERE id=1"}),
            &cancel(),
        )
        .unwrap();
    assert_eq!(plan["estimated"], true);
    assert!(!plan["result"]["rows"].as_array().unwrap().is_empty());
}

#[test]
fn readonly_database_and_authorizer_block_writes_attach_and_query_only_reset() {
    let mut s = Session::new();
    s.handle(
        "connect",
        json!({"config":{"id":"r","name":"Read","engine":"sqlite","database":":memory:"}}),
        &cancel(),
    )
    .unwrap();
    for sql in [
        "CREATE TABLE x(id)",
        "PRAGMA query_only=OFF",
        "ATTACH DATABASE ':memory:' AS other",
        "SELECT load_extension('file')",
    ] {
        assert!(
            s.handle("query", json!({"sql":sql}), &cancel()).is_err(),
            "{sql}"
        );
    }
    assert_eq!(
        s.handle("query", json!({"sql":"SELECT 1"}), &cancel())
            .unwrap()["rows"][0][0],
        1
    );
}

#[test]
fn bounded_result_preserves_null_large_integer_and_binary() {
    let mut s = session();
    let result=s.handle("query",json!({"sql":"SELECT NULL AS n,9223372036854775807 AS big,x'ff' AS blob UNION ALL SELECT NULL,1,x'00'","limit":1}),&cancel()).unwrap();
    assert_eq!(result["rows"][0][0], Value::Null);
    assert_eq!(result["rows"][0][1], "9223372036854775807");
    assert_eq!(result["rows"][0][2]["base64"], "/w==");
    assert_eq!(result["truncated"], true);
}

#[test]
fn file_transaction_isolation_and_drop_rollback_use_the_same_physical_connection() {
    let file = tempfile::NamedTempFile::new().unwrap();
    let path = file.path().to_str().unwrap().to_owned();
    let observer = rusqlite::Connection::open(&path).unwrap();
    observer.execute_batch("CREATE TABLE items(id INTEGER PRIMARY KEY,note TEXT);INSERT INTO items VALUES(1,'old');").unwrap();
    let mut s = Session::new();
    s.handle("connect",json!({"config":{"id":"file","name":"File","engine":"sqlite","database":path,"readOnly":false}}),&cancel()).unwrap();
    s.handle(
        "query",
        json!({"sql":"UPDATE items SET note=? WHERE id=?","params":["new",1]}),
        &cancel(),
    )
    .unwrap();
    let observed: String = observer
        .query_row("SELECT note FROM items", [], |row| row.get(0))
        .unwrap();
    assert_eq!(observed, "old");
    let in_session = s
        .handle("data", json!({"schema":"main","table":"items"}), &cancel())
        .unwrap();
    assert_eq!(in_session["rows"][0][1], "new");
    drop(s);
    let observed: String = observer
        .query_row("SELECT note FROM items", [], |row| row.get(0))
        .unwrap();
    assert_eq!(observed, "old");
}

#[test]
fn external_change_after_review_is_detected_before_any_batch_commit() {
    let file = tempfile::NamedTempFile::new().unwrap();
    let path = file.path().to_str().unwrap().to_owned();
    let observer = rusqlite::Connection::open(&path).unwrap();
    observer.execute_batch("CREATE TABLE items(id INTEGER PRIMARY KEY,note TEXT);INSERT INTO items VALUES(1,'old');").unwrap();
    let mut s = Session::new();
    s.handle("connect",json!({"config":{"id":"file","name":"File","engine":"sqlite","database":path,"readOnly":false}}),&cancel()).unwrap();
    let review=s.handle("review_changes",json!({"schema":"main","table":"items","changes":[{"kind":"update","original":{"id":1,"note":"old"},"values":{"note":"ours"}}]}),&cancel()).unwrap();
    observer
        .execute("UPDATE items SET note='theirs' WHERE id=1", [])
        .unwrap();
    assert!(
        s.handle(
            "apply_changes",
            json!({"reviewId":review["reviewId"]}),
            &cancel()
        )
        .unwrap_err()
        .contains("conflict")
    );
    let observed: String = observer
        .query_row("SELECT note FROM items", [], |row| row.get(0))
        .unwrap();
    assert_eq!(observed, "theirs");
}

#[test]
fn cancelled_long_query_discards_the_pinned_connection_without_replay() {
    use std::sync::Arc;
    let mut s = session();
    let stop = Arc::new(AtomicBool::new(false));
    let query_stop = stop.clone();
    let worker = std::thread::spawn(move || {
        let result=s.handle("query",json!({"sql":"WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<1000000000) SELECT sum(x) FROM n"}),&query_stop);
        (s, result)
    });
    std::thread::sleep(std::time::Duration::from_millis(50));
    stop.store(true, Ordering::Release);
    let (s, result) = worker.join().unwrap();
    assert!(result.is_err());
    assert!(s.driver.is_none());
    assert_eq!(s.transaction, "unknown");
}

#[test]
fn administration_requires_review_and_confirmation_and_keeps_transactional_ddl_open() {
    let mut s = session();
    let review = s
        .handle(
            "admin_review",
            json!({"sql":"CREATE TABLE admin_test(id INTEGER PRIMARY KEY)"}),
            &cancel(),
        )
        .unwrap();
    assert!(
        s.handle(
            "admin_apply",
            json!({"reviewId":review["reviewId"]}),
            &cancel()
        )
        .is_err()
    );
    let applied = s
        .handle(
            "admin_apply",
            json!({"reviewId":review["reviewId"],"confirmed":true}),
            &cancel(),
        )
        .unwrap();
    assert_eq!(applied["committed"], false);
    assert_eq!(applied["transaction"]["state"], "open");
    s.handle("rollback", json!({"confirmed":true}), &cancel())
        .unwrap();
    assert!(
        !s.handle("schema", json!({}), &cancel()).unwrap()["tables"]
            .as_array()
            .unwrap()
            .iter()
            .any(|table| table["name"] == "admin_test")
    );
}

struct FaultDriver {
    fail_rollback: bool,
}
impl Driver for FaultDriver {
    fn query(
        &mut self,
        sql: &str,
        _params: &[Value],
        _limit: usize,
        _cancel: &AtomicBool,
    ) -> Result<QueryResult, String> {
        if sql == "ROLLBACK" && self.fail_rollback {
            Err("connection_lost".into())
        } else {
            Ok(QueryResult::default())
        }
    }
    fn explain(
        &mut self,
        _sql: &str,
        _analyze: bool,
        _buffers: bool,
        _cancel: &AtomicBool,
    ) -> Result<Value, String> {
        Err("query_failed".into())
    }
}

#[test]
fn conflict_with_failed_rollback_is_unknown_and_cannot_be_cleared_by_disconnect() {
    let mut s = session();
    let review = s.handle("review_changes", edit(), &cancel()).unwrap();
    s.driver = Some(Box::new(FaultDriver {
        fail_rollback: true,
    }));
    let error = s
        .handle(
            "apply_changes",
            json!({"reviewId":review["reviewId"]}),
            &cancel(),
        )
        .unwrap_err();
    assert!(error.starts_with("transaction_outcome_unknown:"));
    assert!(s.driver.is_none());
    assert_eq!(s.transaction, "unknown");
    let closed = s
        .handle("disconnect", json!({"confirmed":true}), &cancel())
        .unwrap();
    assert_eq!(closed["outcomeUnknown"], true);
    assert_eq!(closed["rollbackOnDisconnect"], false);
    assert_eq!(closed["transaction"]["state"], "unknown");
    assert!(closed.get("rolledBack").is_none());
}

#[test]
fn failed_actual_plan_requires_rollback_before_further_writes() {
    let mut s = session();
    s.config.as_mut().unwrap().engine = "sqlserver".into();
    s.driver = Some(Box::new(FaultDriver {
        fail_rollback: false,
    }));
    assert!(
        s.handle(
            "explain",
            json!({"sql":"SELECT 1","analyze":true,"confirmed":true}),
            &cancel(),
        )
        .is_err()
    );
    assert_eq!(s.transaction, "failed");
    assert_eq!(
        s.ensure_write().unwrap_err(),
        "transaction_requires_rollback"
    );
}

#[test]
fn discarded_adapter_is_not_reported_connected_after_a_generic_error() {
    struct Disconnected;
    impl Driver for Disconnected {
        fn is_connected(&self) -> bool {
            false
        }
        fn query(
            &mut self,
            _sql: &str,
            _params: &[Value],
            _limit: usize,
            _cancel: &AtomicBool,
        ) -> Result<QueryResult, String> {
            Err("query_failed".into())
        }
    }
    let mut s = session();
    s.handle("begin", json!({}), &cancel()).unwrap();
    s.driver = Some(Box::new(Disconnected));
    assert_eq!(
        s.handle("query", json!({"sql":"SELECT 1"}), &cancel())
            .unwrap_err(),
        "query_failed"
    );
    assert_eq!(s.status()["connected"], false);
    assert_eq!(s.status()["transaction"]["state"], "unknown");
}

#[test]
fn reviewed_insert_update_and_delete_share_one_explicit_transaction() {
    let mut s = session();
    let review = s
        .handle(
            "review_changes",
            json!({"schema":"main","table":"customers","changes":[
                {"kind":"insert","values":{"id":2,"name":"Second"}},
                {"kind":"update","original":{"id":1,"name":"First"},"values":{"name":"Updated"}},
                {"kind":"delete","original":{"id":2,"name":"Second"}}
            ]}),
            &cancel(),
        )
        .unwrap();
    let applied = s
        .handle(
            "apply_changes",
            json!({"reviewId":review["reviewId"]}),
            &cancel(),
        )
        .unwrap();
    assert_eq!(applied["applied"], 3);
    assert_eq!(applied["committed"], false);
    s.handle("commit", json!({"confirmed":true}), &cancel())
        .unwrap();
    let data = s
        .handle(
            "data",
            json!({"schema":"main","table":"customers"}),
            &cancel(),
        )
        .unwrap();
    assert_eq!(data["rows"], json!([[1, "Updated"]]));
}

#[test]
fn sqlite_constraints_index_fields_and_implicit_composite_references_are_catalogued() {
    let mut s = session();
    for sql in [
        "CREATE TABLE parent(a INTEGER,b INTEGER,PRIMARY KEY(b,a))",
        "CREATE TABLE child(id INTEGER PRIMARY KEY,x INTEGER,y INTEGER,note TEXT CHECK(length(note)<100),CONSTRAINT positive CHECK(x>0),FOREIGN KEY(x,y) REFERENCES parent)",
        "CREATE UNIQUE INDEX child_note ON child(note DESC,x)",
    ] {
        s.handle("query", json!({"sql":sql}), &cancel()).unwrap();
    }
    s.handle("commit", json!({"confirmed":true}), &cancel())
        .unwrap();
    let structure = s
        .handle(
            "structure",
            json!({"schema":"main","table":"child"}),
            &cancel(),
        )
        .unwrap();
    assert_eq!(
        structure["foreignKeys"][0]["referencedColumns"],
        json!(["b", "a"])
    );
    let checks = structure["constraints"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["kind"] == "CHECK")
        .collect::<Vec<_>>();
    assert_eq!(checks.len(), 2);
    assert!(checks.iter().any(|c| c["name"] == "positive"));
    let index = structure["indexes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["name"] == "child_note")
        .unwrap();
    assert_eq!(index["unique"], true);
    assert_eq!(index["columns"][0]["name"], "note");
    assert_eq!(index["columns"][0]["descending"], true);
}

#[test]
fn sqlite_binary_cells_round_trip_through_review_and_structured_filter() {
    let mut s = session();
    for sql in [
        "CREATE TABLE binary_items(id INTEGER PRIMARY KEY,payload BLOB)",
        "INSERT INTO binary_items VALUES(1,x'00ff')",
    ] {
        s.handle("query", json!({"sql":sql}), &cancel()).unwrap();
    }
    s.handle("commit", json!({"confirmed":true}), &cancel())
        .unwrap();
    let review=s.handle("review_changes",json!({"schema":"main","table":"binary_items","changes":[{"kind":"update","original":{"id":1,"payload":{"base64":"AP8="}},"values":{"payload":{"base64":"AQI="}}}]}),&cancel()).unwrap();
    s.handle(
        "apply_changes",
        json!({"reviewId":review["reviewId"]}),
        &cancel(),
    )
    .unwrap();
    s.handle("commit", json!({"confirmed":true}), &cancel())
        .unwrap();
    let data=s.handle("data",json!({"schema":"main","table":"binary_items","filter":{"column":"payload","value":{"base64":"AQI="}}}),&cancel()).unwrap();
    assert_eq!(data["rows"], json!([[1,{"base64":"AQI="}]]));
    assert_eq!(data["columns"][0]["dataType"], "INTEGER");
    assert_eq!(data["columns"][1]["dataType"], "BLOB");
}

#[test]
fn textual_json_original_preserves_whitespace_for_optimistic_comparison() {
    let mut s = session();
    s.handle(
        "query",
        json!({"sql":"CREATE TABLE json_items(id INTEGER PRIMARY KEY,doc JSON)"}),
        &cancel(),
    )
    .unwrap();
    s.handle(
        "query",
        json!({"sql":"INSERT INTO json_items VALUES(1,?)","params":["{\"a\": 1}"]}),
        &cancel(),
    )
    .unwrap();
    s.handle("commit", json!({"confirmed":true}), &cancel())
        .unwrap();
    let review=s.handle("review_changes",json!({"schema":"main","table":"json_items","changes":[{"kind":"update","original":{"id":1,"doc":"{\"a\": 1}"},"values":{"doc":{"json":null}}}]}),&cancel()).unwrap();
    s.handle(
        "apply_changes",
        json!({"reviewId":review["reviewId"]}),
        &cancel(),
    )
    .unwrap();
    s.handle("commit", json!({"confirmed":true}), &cancel())
        .unwrap();
    assert_eq!(
        s.handle(
            "data",
            json!({"schema":"main","table":"json_items"}),
            &cancel()
        )
        .unwrap()["rows"][0][1],
        "null"
    );
}

fn live_postgres_session() -> Session {
    let port: u16 = std::env::var("STRATA_TEST_PG_PORT")
        .expect("Disposable PostgreSQL fixture required")
        .parse()
        .unwrap();
    let username = std::env::var("STRATA_TEST_DB_USER").unwrap_or_else(|_| "strata_test".into());
    let password = std::env::var("STRATA_TEST_DB_PASSWORD").unwrap_or_default();
    let mut session = Session::new();
    session.handle("connect",json!({"config":{"id":"pg-session-test","name":"Disposable PostgreSQL","engine":"postgres","host":"127.0.0.1","port":port,"database":"strata_test","username":username,"password":password,"readOnly":false,"tls":{"mode":"disable"},"timeoutSeconds":3}}),&cancel()).unwrap();
    for sql in [
        "CREATE TEMP TABLE strata_commit_probe(id INTEGER PRIMARY KEY,n INTEGER)",
        "INSERT INTO strata_commit_probe VALUES(1,10)",
    ] {
        session
            .handle("query", json!({"sql":sql}), &cancel())
            .unwrap();
    }
    session
        .handle("commit", json!({"confirmed":true}), &cancel())
        .unwrap();
    session
        .handle(
            "query",
            json!({"sql":"UPDATE strata_commit_probe SET n=20 WHERE id=1"}),
            &cancel(),
        )
        .unwrap();
    session
}

#[test]
#[ignore = "requires disposable PostgreSQL at STRATA_TEST_PG_PORT"]
fn postgres_data_error_cannot_masquerade_as_a_successful_commit() {
    let mut session = live_postgres_session();
    let error = session
        .handle(
            "data",
            json!({"schema":"public","table":"strata_definitely_missing_commit_probe"}),
            &cancel(),
        )
        .unwrap_err();
    assert_eq!(error, "database_error:42P01");
    let state_after_error = session.status()["transaction"]["state"].clone();
    let commit = session.handle("commit", json!({"confirmed":true}), &cancel());
    assert!(
        commit.is_err(),
        "data error left state {state_after_error}; COMMIT falsely claimed {commit:?}"
    );
    assert_eq!(state_after_error, "failed");
    session
        .handle("rollback", json!({"confirmed":true}), &cancel())
        .unwrap();
    let row = session
        .handle(
            "query",
            json!({"sql":"SELECT n FROM strata_commit_probe WHERE id=1"}),
            &cancel(),
        )
        .unwrap();
    assert_eq!(row["rows"][0][0], 10);
    session
        .handle("rollback", json!({"confirmed":true}), &cancel())
        .unwrap();
}

#[test]
#[ignore = "requires disposable PostgreSQL at STRATA_TEST_PG_PORT"]
fn postgres_commit_verifies_backend_transaction_health_before_reporting_success() {
    let mut session = live_postgres_session();
    // Simulate an adapter operation that encountered an error before Session bookkeeping.
    let error = session
        .driver
        .as_deref_mut()
        .unwrap()
        .query("SELECT 1/0", &[], 1, &cancel())
        .unwrap_err();
    assert_eq!(error, "database_error:22012");
    assert_eq!(session.transaction, "open");
    let commit = session.handle("commit", json!({"confirmed":true}), &cancel());
    assert!(
        commit.is_err(),
        "aborted backend transaction falsely committed: {commit:?}"
    );
    assert_eq!(session.transaction, "failed");
    session
        .handle("rollback", json!({"confirmed":true}), &cancel())
        .unwrap();
    let row = session
        .handle(
            "query",
            json!({"sql":"SELECT n FROM strata_commit_probe WHERE id=1"}),
            &cancel(),
        )
        .unwrap();
    assert_eq!(row["rows"][0][0], 10);
}

#[test]
fn postgres_client_validation_errors_preserve_an_open_transaction() {
    struct ValidationFailure;
    impl Driver for ValidationFailure {
        fn query(
            &mut self,
            _sql: &str,
            _params: &[Value],
            _limit: usize,
            _cancel: &AtomicBool,
        ) -> Result<QueryResult, String> {
            Err("invalid_parameter".into())
        }
    }
    let mut session = session();
    session.handle("begin", json!({}), &cancel()).unwrap();
    session.config.as_mut().unwrap().engine = "postgres".into();
    session.driver = Some(Box::new(ValidationFailure));
    assert_eq!(
        session
            .handle("query", json!({"sql":"SELECT $1","params":[{}]}), &cancel())
            .unwrap_err(),
        "invalid_parameter"
    );
    assert_eq!(session.transaction, "open");
    assert!(
        session
            .handle(
                "data",
                json!({"table":"valid","schema":"bad\0schema"}),
                &cancel()
            )
            .is_err()
    );
    assert_eq!(session.transaction, "open");
}

#[test]
fn postgres_server_errors_fail_every_backend_operation_in_an_open_transaction() {
    struct ServerFailure;
    impl Driver for ServerFailure {
        fn query(
            &mut self,
            _sql: &str,
            _params: &[Value],
            _limit: usize,
            _cancel: &AtomicBool,
        ) -> Result<QueryResult, String> {
            Err("database_error:42501".into())
        }
    }
    let mut session = session();
    session.config.as_mut().unwrap().engine = "postgres".into();
    for (operation, args) in [
        ("schema", json!({})),
        ("structure", json!({"schema":"public","table":"example"})),
        ("data", json!({"schema":"public","table":"example"})),
        ("monitoring", json!({})),
    ] {
        session.transaction = "open";
        session.driver = Some(Box::new(ServerFailure));
        assert_eq!(
            session.handle(operation, args, &cancel()).unwrap_err(),
            "database_error:42501"
        );
        assert_eq!(session.transaction, "failed", "{operation}");
    }
}

#[test]
fn sqlite_automatic_rollback_discards_a_connection_before_any_following_write() {
    let file = tempfile::NamedTempFile::new().unwrap();
    let observer = rusqlite::Connection::open(file.path()).unwrap();
    observer.execute_batch("CREATE TABLE customers(id INTEGER PRIMARY KEY,name TEXT); INSERT INTO customers VALUES(1,'First');").unwrap();
    let mut session = Session::new();
    session.handle("connect",json!({"config":{"id":"file-rollback","name":"File rollback","engine":"sqlite","database":file.path().to_str().unwrap(),"readOnly":false}}),&cancel()).unwrap();
    session
        .handle(
            "query",
            json!({"sql":"UPDATE customers SET name='Pending' WHERE id=1"}),
            &cancel(),
        )
        .unwrap();
    let error = session
        .handle(
            "query",
            json!({"sql":"INSERT OR ROLLBACK INTO customers VALUES(1,'Duplicate')"}),
            &cancel(),
        )
        .unwrap_err();
    assert_eq!(error, "constraint_violation");
    assert_eq!(session.status()["connected"], false);
    assert_eq!(session.transaction, "unknown");
    let name: String = observer
        .query_row("SELECT name FROM customers WHERE id=1", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(name, "First");
    assert!(
        session
            .handle(
                "query",
                json!({"sql":"INSERT INTO customers VALUES(2,'Must not autocommit')"}),
                &cancel()
            )
            .is_err()
    );
    let count: i64 = observer
        .query_row("SELECT count(*) FROM customers", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 1);
}

struct LiveMySqlTable {
    driver: Box<dyn Driver>,
    name: String,
}
impl Drop for LiveMySqlTable {
    fn drop(&mut self) {
        let _ = self
            .driver
            .administration(&format!("DROP TABLE IF EXISTS `{}`", self.name), &cancel());
    }
}
fn live_mysql_table() -> (Session, LiveMySqlTable) {
    let port: u16 = std::env::var("STRATA_TEST_MYSQL_PORT")
        .expect("Disposable MariaDB fixture required")
        .parse()
        .unwrap();
    let username = std::env::var("STRATA_TEST_MYSQL_USER").unwrap_or_else(|_| "strata_test".into());
    let password = std::env::var("STRATA_TEST_MYSQL_PASSWORD").unwrap_or_default();
    let config:ConnectionConfig=serde_json::from_value(json!({"id":"mysql-session-test","name":"Disposable MariaDB","engine":"mariadb","host":"127.0.0.1","port":port,"database":"strata_test","username":username,"password":password,"readOnly":false,"tls":{"mode":"disable"},"timeoutSeconds":3})).unwrap();
    let name = format!("strata_grid_{}", uuid::Uuid::new_v4().simple());
    let mut driver = crate::network::open(&config, &cancel()).unwrap();
    driver
        .administration(
            &format!("CREATE TABLE `{name}`(id INTEGER PRIMARY KEY,n INTEGER) ENGINE=InnoDB"),
            &cancel(),
        )
        .unwrap();
    driver.query("BEGIN", &[], 1, &cancel()).unwrap();
    driver
        .query(
            &format!("INSERT INTO `{name}` VALUES(1,10),(2,20)"),
            &[],
            100,
            &cancel(),
        )
        .unwrap();
    driver.query("COMMIT", &[], 1, &cancel()).unwrap();
    let mut session = Session::new();
    let mut profile = serde_json::to_value(&config).unwrap();
    profile["password"] = json!(config.password);
    session
        .handle("connect", json!({"config":profile}), &cancel())
        .unwrap();
    (session, LiveMySqlTable { driver, name })
}
#[test]
fn mysql_engine_review_keeps_confirmation_and_single_statement_gate() {
    let mut session = session();
    session.config.as_mut().unwrap().engine = "mariadb".into();
    let review = session
        .handle(
            "admin_review",
            json!({"sql":"ALTER TABLE items ENGINE=InnoDB"}),
            &cancel(),
        )
        .unwrap();
    assert_eq!(review["implicitCommit"], true);
    assert_eq!(
        session
            .handle(
                "admin_apply",
                json!({"reviewId":review["reviewId"]}),
                &cancel()
            )
            .unwrap_err(),
        "administration_confirmation_required"
    );
    for sql in [
        "ALTER TABLE items ENGINE=InnoDB; DROP TABLE items",
        "/*! ALTER TABLE items ENGINE=InnoDB */",
    ] {
        assert!(
            session
                .handle("admin_review", json!({"sql":sql}), &cancel())
                .is_err()
        );
    }
}

fn mysql_grid_changes(name: &str) -> Value {
    json!({"schema":"strata_test","table":name,"changes":[
        {"kind":"update","original":{"id":1,"n":10},"values":{"n":11}},
        {"kind":"update","original":{"id":2,"n":999},"values":{"n":21}}
    ]})
}

#[test]
#[ignore = "requires disposable MariaDB at STRATA_TEST_MYSQL_PORT"]
fn mysql_trigger_guard_is_visible_before_preparing_grid_changes() {
    let (mut session, mut table) = live_mysql_table();
    let audit = format!("{}_audit", table.name);
    table
        .driver
        .administration(
            &format!("CREATE TABLE `{audit}`(id INTEGER) ENGINE=InnoDB"),
            &cancel(),
        )
        .unwrap();
    table.driver.administration(&format!("CREATE TRIGGER `{}_trigger` AFTER UPDATE ON `{}` FOR EACH ROW BEGIN INSERT INTO `{audit}` VALUES (NEW.id); END",table.name,table.name), &cancel()).unwrap();
    let structure = session
        .handle(
            "structure",
            json!({"schema":"strata_test","table":table.name}),
            &cancel(),
        )
        .unwrap();
    assert_eq!(structure["transactional"], true);
    assert_eq!(structure["writeSafety"], "unknown");
    assert_eq!(structure["editable"], false);
    assert_eq!(
        session
            .handle("review_changes", mysql_grid_changes(&table.name), &cancel())
            .unwrap_err(),
        "transaction_safety_unknown"
    );
    table
        .driver
        .administration(&format!("DROP TABLE `{audit}`"), &cancel())
        .unwrap();
}

#[test]
#[ignore = "requires disposable MariaDB at STRATA_TEST_MYSQL_PORT"]
fn mysql_myisam_grid_is_read_only_before_a_review_can_apply_partial_writes() {
    let (mut session, mut table) = live_mysql_table();
    let review = session
        .handle(
            "admin_review",
            json!({"sql":format!("ALTER TABLE `{}` ENGINE=MyISAM",table.name)}),
            &cancel(),
        )
        .unwrap();
    assert_eq!(review["implicitCommit"], true);
    assert_eq!(
        session
            .handle(
                "admin_apply",
                json!({"reviewId":review["reviewId"],"confirmed":true}),
                &cancel()
            )
            .unwrap()["executed"],
        true
    );
    let structure = session
        .handle(
            "structure",
            json!({"schema":"strata_test","table":table.name}),
            &cancel(),
        )
        .unwrap();
    assert_eq!(structure["storageEngine"], "MyISAM");
    assert_eq!(structure["transactional"], false);
    assert_eq!(structure["editable"], false);
    assert_eq!(
        session
            .handle("review_changes", mysql_grid_changes(&table.name), &cancel())
            .unwrap_err(),
        "non_transactional_table_read_only"
    );
    let rows = table
        .driver
        .query(
            &format!("SELECT n FROM `{}` ORDER BY id", table.name),
            &[],
            100,
            &cancel(),
        )
        .unwrap();
    assert_eq!(
        serde_json::to_value(rows.rows).unwrap(),
        json!([[10], [20]])
    );
}

#[test]
#[ignore = "requires disposable MariaDB at STRATA_TEST_MYSQL_PORT"]
fn mysql_storage_engine_is_revalidated_between_review_and_apply() {
    let (mut session, mut table) = live_mysql_table();
    let review = session
        .handle("review_changes", mysql_grid_changes(&table.name), &cancel())
        .unwrap();
    table
        .driver
        .administration(
            &format!("ALTER TABLE `{}` ENGINE=MyISAM", table.name),
            &cancel(),
        )
        .unwrap();
    assert_eq!(
        session
            .handle(
                "apply_changes",
                json!({"reviewId":review["reviewId"]}),
                &cancel()
            )
            .unwrap_err(),
        "non_transactional_table_read_only"
    );
    assert_eq!(session.transaction, "idle");
    let rows = table
        .driver
        .query(
            &format!("SELECT n FROM `{}` ORDER BY id", table.name),
            &[],
            100,
            &cancel(),
        )
        .unwrap();
    assert_eq!(
        serde_json::to_value(rows.rows).unwrap(),
        json!([[10], [20]])
    );
}
