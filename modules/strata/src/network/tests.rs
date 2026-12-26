use super::*;

fn config(engine: &str) -> ConnectionConfig {
    serde_json::from_value(json!({
        "id":"test", "name":"Test", "engine":engine, "host":"db.example.test",
        "database":"strata_test", "username":"strata_test", "timeoutSeconds":2
    }))
    .unwrap()
}

#[test]
fn tls_verification_is_the_default_and_cannot_silently_downgrade() {
    let c = config("postgres");
    assert!(matches!(
        pg_options(&c).unwrap().get_ssl_mode(),
        PgSslMode::VerifyFull
    ));
    assert_eq!(pg_options(&c).unwrap().get_host(), "db.example.test");
    assert_eq!(pg_options(&c).unwrap().get_port(), 5432);
    assert!(
        pg_options(&c)
            .unwrap()
            .get_options()
            .unwrap()
            .contains("statement_timeout=2250")
    );
    let mut invalid = c;
    invalid.tls.mode = "disable".into();
    invalid.tls.ca_pem = "CA".into();
    assert_eq!(
        pg_options(&invalid).err().unwrap(),
        "tls_required_for_certificates"
    );
    invalid.tls.mode = "verify-full".into();
    invalid.tls.certificate_pem = "certificate".into();
    assert_eq!(
        pg_options(&invalid).err().unwrap(),
        "tls_client_identity_incomplete"
    );
}

#[test]
fn mysql_defaults_and_credentials_remain_explicit() {
    let mut c = config("mysql");
    c.password = "not-for-logs".into();
    let options = mysql_options(&c).unwrap();
    assert_eq!(options.get_host(), "db.example.test");
    assert_eq!(options.get_port(), 3306);
    assert_eq!(options.get_username(), "strata_test");
    assert!(matches!(
        options.get_ssl_mode(),
        MySqlSslMode::VerifyIdentity
    ));
    assert!(!serde_json::to_string(&c).unwrap().contains("not-for-logs"));
}

#[test]
fn tunnel_endpoints_retain_the_configured_tls_server_name() {
    let c = config("mysql");
    let options = mysql_options(&c).unwrap().host("127.0.0.1").port(55555);
    assert_eq!(options.get_host(), "127.0.0.1");
    assert!(matches!(
        options.get_ssl_mode(),
        MySqlSslMode::VerifyIdentity
    ));
    // The dependency exposes no server-name getter; its documented Debug output
    // lets this unit test verify the independent, non-secret SNI configuration.
    assert!(format!("{options:?}").contains("tls_sni_servername: Some(\"db.example.test\")"));
    let pg = pg_options(&config("postgres"))
        .unwrap()
        .hostaddr(std::net::Ipv4Addr::LOCALHOST)
        .port(55555);
    assert_eq!(pg.get_host(), "db.example.test");
    assert!(matches!(pg.get_ssl_mode(), PgSslMode::VerifyFull));
}

#[test]
fn grammar_gate_rejects_implicit_commits_exports_and_compound_writes() {
    for sql in [
        "UPDATE orders SET status='paid'",
        "DROP TABLE orders",
        "CALL mutate()",
        "COMMIT; DELETE FROM orders",
        "SELECT * INTO OUTFILE '/tmp/leak' FROM orders",
        "SELECT * FROM orders FOR UPDATE",
        "WITH x AS (DELETE FROM orders RETURNING *) SELECT * FROM x",
        "SELECT 1 /*!50000 INTO OUTFILE '/tmp/leak' */",
        "SELECT 1 /*M! INTO OUTFILE '/tmp/leak' */",
    ] {
        assert!(read_only_sql(sql, true).is_err(), "{sql}");
    }
    for sql in [
        "SELECT 1",
        "/* comment */ SELECT 1",
        "WITH x AS (SELECT 1) SELECT * FROM x",
        "EXPLAIN SELECT 1",
        "SELECT 1 UNION ALL SELECT 2",
        "SELECT '/*!50000 INTO OUTFILE */'",
        "SELECT 'COMMIT; DELETE FROM orders'",
    ] {
        assert!(read_only_sql(sql, true).is_ok(), "{sql}");
    }
}

#[test]
fn mysql_raw_gate_resolves_exact_targets_and_preserves_ordinary_reads() {
    for (sql, schema, table) in [
        ("INSERT INTO orders VALUES (?)", None, "orders"),
        (
            "UPDATE `other-db`.`strange``table` SET n=?",
            Some("other-db"),
            "strange`table",
        ),
        (
            "DELETE FROM archive.old_orders WHERE id=?",
            Some("archive"),
            "old_orders",
        ),
        ("EXPLAIN ANALYZE UPDATE orders SET n=1", None, "orders"),
        ("ANALYZE FORMAT=JSON UPDATE orders SET n=1", None, "orders"),
    ] {
        assert_eq!(
            mysql_plan(sql, &[json!(1)]).unwrap(),
            MySqlPlan::Write {
                schema: schema.map(str::to_owned),
                table: table.into(),
            },
            "{sql}"
        );
    }
    for sql in [
        "SELECT COALESCE(custom_function(1), 0)",
        "SELECT * FROM orders FOR UPDATE",
        "WITH x AS (SELECT 1) SELECT * FROM x",
        "SELECT '/*! executable-looking text */'",
        "SHOW CREATE TABLE orders",
        "SHOW TABLES",
        "EXPLAIN SELECT * FROM orders",
        "EXPLAIN FORMAT=JSON UPDATE orders SET n=1",
        "ANALYZE FORMAT=JSON SELECT * FROM orders",
    ] {
        assert_eq!(mysql_plan(sql, &[]).unwrap(), MySqlPlan::Read, "{sql}");
    }
    for sql in [
        "UPDATE orders JOIN archive.old_orders USING(id) SET orders.n=1",
        "DELETE orders, old_orders FROM orders JOIN old_orders USING(id)",
        "SELECT 1 INTO OUTFILE '/tmp/not-created'",
        "SELECT 1 /*!50000 INTO OUTFILE '/tmp/not-created' */",
        "SELECT 1 /*M! INTO OUTFILE '/tmp/not-created' */",
        "CALL mutate()",
        "SET autocommit=1",
        "USE archive",
        "SAVEPOINT jde_strata_transaction",
        "ROLLBACK TO SAVEPOINT jde_strata_transaction",
        "COMMIT; DELETE FROM orders",
        "TRUNCATE TABLE orders",
        "ALTER TABLE orders ENGINE=MyISAM",
        "CREATE TEMPORARY TABLE orders(id int)",
    ] {
        assert!(mysql_plan(sql, &[]).is_err(), "{sql}");
    }
}

#[test]
fn mysql_reviewed_administration_keeps_trigger_workflow_separate_from_raw_queries() {
    let trigger = "CREATE TRIGGER audit_order AFTER INSERT ON orders FOR EACH ROW BEGIN INSERT INTO audit_orders VALUES (NEW.id); END";
    assert!(mysql_administration_sql(trigger).is_ok());
    assert!(mysql_plan(trigger, &[]).is_err());
    assert!(mysql_administration_sql("CREATE TABLE one(id INT); DROP TABLE two").is_err());
    for sql in [
        "/*! CREATE TABLE hidden(id INT) */",
        "/*!99999 CREATE TABLE hidden(id INT) */",
        "/*M! CREATE TABLE hidden(id INT) */",
        "CREATE /*!50000 TEMPORARY */ TABLE hidden(id INT)",
    ] {
        assert!(mysql_administration_sql(sql).is_err(), "{sql}");
    }
    for sql in [
        "CREATE TABLE valid_name(note VARCHAR(128) DEFAULT '/*! ordinary text */')",
        "CREATE TABLE valid_name(note VARCHAR(128) COMMENT '/*M! ordinary text */')",
        "/* ordinary comment */ CREATE TABLE valid_name(id INT)",
    ] {
        assert!(mysql_administration_sql(sql).is_ok(), "{sql}");
    }
}

#[test]
fn mysql_reviewed_engine_change_has_a_complete_narrow_grammar() {
    for sql in [
        "ALTER TABLE orders ENGINE=MyISAM",
        "ALTER TABLE `other-db`.`strange``table` ENGINE = InnoDB;",
        "/* reviewed */ ALTER TABLE orders ENGINE MEMORY",
    ] {
        assert!(mysql_administration_sql(sql).is_ok(), "{sql}");
        assert!(mysql_plan(sql, &[]).is_err(), "{sql}");
    }
    for sql in [
        "ALTER TABLE orders ENGINE=MyISAM; DROP TABLE other_table",
        "ALTER TABLE orders ENGINE=MyISAM;;",
        "ALTER TABLE orders ENGINE=MyISAM, DROP COLUMN id",
        "ALTER TABLE orders ENGINE=MyISAM /*!50000 ROW_FORMAT=DYNAMIC */",
        "ALTER TABLE orders ENGINE=MyISAM /*M! ROW_FORMAT=DYNAMIC */",
        "ALTER TABLE orders ENGINE=MyISAM DATA DIRECTORY='/tmp/elsewhere'",
        "ALTER TABLE one, two ENGINE=MyISAM",
    ] {
        assert!(!mysql_engine_change(sql), "{sql}");
    }
}

#[test]
fn postgres_gate_and_backend_guards_complement_each_other() {
    assert!(read_only_sql("SELECT 1; UPDATE t SET n=0", false).is_err());
    assert!(read_only_sql("SELECT * INTO new_table FROM old_table", false).is_err());
    assert!(read_only_sql("EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON) SELECT 1", false).is_ok());
    assert!(read_only_sql("SELECT pg_catalog.version()", false).is_ok());
}

#[test]
fn typed_values_preserve_decimal_and_large_identifier_precision() {
    assert_eq!(
        parse_parameter::<i64>(&json!("9223372036854775807")).unwrap(),
        Some(i64::MAX)
    );
    assert_eq!(
        parse_parameter::<BigDecimal>(&json!("12345678901234567890.1234567890"))
            .unwrap()
            .unwrap()
            .to_string(),
        "12345678901234567890.1234567890"
    );
    assert_eq!(parse_parameter::<i64>(&Value::Null).unwrap(), None);
    assert!(parse_parameter::<i16>(&json!(40000)).is_err());
    assert!(parameter_text(&json!({"nested":"value"})).is_err());
    assert_eq!(float_value(f64::INFINITY), json!("inf"));
    assert_eq!(
        temporal_parameter(&json!("2026-03-19 12:34:56.123"), parse_timestamp)
            .unwrap()
            .map(temporal::timestamp)
            .as_deref(),
        Some("2026-03-19 12:34:56.123")
    );
    assert_eq!(
        temporal_parameter(&Value::Null, parse_timestamp).unwrap(),
        None
    );
}

#[test]
fn temporal_values_preserve_precision_and_validate_offsets() {
    assert_eq!(temporal::clock(parse_time("07:08").unwrap()), "07:08:00");
    assert_eq!(
        temporal::clock(parse_time("07:08:09.000001").unwrap()),
        "07:08:09.000001"
    );
    assert_eq!(
        parse_timestamptz("2024-03-01T00:01:02.123456+05:30"),
        parse_timestamptz("2024-02-29T18:31:02.123456Z")
    );
    assert!(parse_timestamp("2023-02-29T01:02:03").is_none());
    assert!(parse_timestamptz("2024-03-01T00:01:02+25:30").is_none());
    assert!(temporal_parameter(&json!("24:01:02"), parse_time).is_err());
}

#[test]
fn postgres_non_finite_values_keep_their_sql_meaning() {
    assert_eq!(
        pg_non_finite("DATE", &i32::MAX.to_be_bytes()),
        Some("infinity")
    );
    assert_eq!(
        pg_non_finite("TIMESTAMP", &i64::MIN.to_be_bytes()),
        Some("-infinity")
    );
    assert_eq!(
        pg_non_finite("NUMERIC", &[0, 0, 0, 0, 0xc0, 0, 0, 0]),
        Some("NaN")
    );
    assert_eq!(
        pg_non_finite("NUMERIC", &[0, 0, 0, 0, 0xd0, 0, 0, 0]),
        Some("Infinity")
    );
    assert_eq!(pg_non_finite("INT4", &i32::MAX.to_be_bytes()), None);
}

#[test]
fn mysql_zero_and_partial_dates_are_values_not_sql_null() {
    assert_eq!(mysql_temporal(&[0], true).unwrap(), "0000-00-00");
    assert_eq!(mysql_temporal(&[0], false).unwrap(), "0000-00-00 00:00:00");
    assert_eq!(
        mysql_temporal(&[4, 0xea, 7, 0, 0], true).unwrap(),
        "2026-00-00"
    );
    assert_eq!(
        mysql_temporal(&[7, 0xea, 7, 3, 19, 12, 34, 56], false).unwrap(),
        "2026-03-19 12:34:56"
    );
    assert!(mysql_temporal(&[4], true).is_err());
}

#[test]
fn cancellation_and_deadline_do_not_wait_for_a_remote_reply() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    assert_eq!(
        bounded(
            &runtime,
            Duration::from_secs(30),
            &AtomicBool::new(true),
            async { Ok::<_, String>(1) }
        )
        .unwrap_err(),
        "query_cancelled"
    );
    let start = std::time::Instant::now();
    let result = bounded(
        &runtime,
        Duration::from_millis(20),
        &AtomicBool::new(false),
        async {
            std::future::pending::<()>().await;
            Ok::<_, String>(())
        },
    );
    assert_eq!(result.unwrap_err(), "query_timeout");
    assert!(start.elapsed() < Duration::from_secs(1));
}

fn live_config(engine: &str, variable: &str) -> ConnectionConfig {
    let port: u16 = std::env::var(variable)
        .expect("Use a disposable local database server")
        .parse()
        .unwrap();
    let mut c = config(engine);
    c.host = "127.0.0.1".into();
    c.port = port;
    c.tls.mode = "disable".into();
    c.read_only = false;
    if let Ok(username) = std::env::var("STRATA_TEST_DB_USER") {
        c.username = username;
    }
    c.password = std::env::var("STRATA_TEST_DB_PASSWORD").unwrap_or_default();
    c
}

#[test]
#[ignore = "requires disposable PostgreSQL at STRATA_TEST_PG_PORT"]
fn postgres_real_prepared_values_transactions_limits_and_cancellation() {
    let c = live_config("postgres", "STRATA_TEST_PG_PORT");
    let cancel = AtomicBool::new(false);
    let mut driver = open(&c, &cancel).unwrap();
    let query =
        "SELECT $1::bigint AS id, $2::numeric AS amount, $3::text AS note, $4::boolean AS ready";
    let result = driver
        .query(
            query,
            &[
                json!("9223372036854775807"),
                json!("12345678901234567890.1234567890"),
                Value::Null,
                json!(true),
            ],
            10,
            &cancel,
        )
        .unwrap();
    assert_eq!(
        result.rows[0],
        vec![
            json!("9223372036854775807"),
            json!("12345678901234567890.1234567890"),
            Value::Null,
            json!(true)
        ]
    );
    let result = driver
        .query(
            "SELECT $1::timestamp, $2::date, $3::uuid, $4::bytea, $5::jsonb, $6::bigint",
            &[
                json!("2026-03-19 12:34:56.123"),
                json!("2026-03-19"),
                json!("00000000-0000-0000-0000-000000000001"),
                json!({"base64":"AAH/"}),
                json!("{\"quoted\":\"'; DROP TABLE ignored; --\"}"),
                Value::Null,
            ],
            10,
            &cancel,
        )
        .unwrap();
    assert_eq!(result.rows[0][0], "2026-03-19 12:34:56.123");
    assert_eq!(result.rows[0][1], "2026-03-19");
    assert_eq!(result.rows[0][2], "00000000-0000-0000-0000-000000000001");
    assert_eq!(result.rows[0][3], json!({"base64":"AAH/"}));
    assert_eq!(
        result.rows[0][4],
        json!({"json":{"quoted":"'; DROP TABLE ignored; --"}})
    );
    assert_eq!(result.rows[0][5], Value::Null);
    let dates = driver
        .query(
            "SELECT $1::time, $2::timestamptz, $3::timestamp, $4::timestamptz",
            &[
                json!("01:02:03.000001"),
                json!("2024-03-01T00:01:02.123456+05:30"),
                json!("1969-12-31T23:59:59"),
                Value::Null,
            ],
            10,
            &cancel,
        )
        .unwrap();
    assert_eq!(
        dates.rows[0],
        vec![
            json!("01:02:03.000001"),
            json!("2024-02-29T18:31:02.123456+00:00"),
            json!("1969-12-31 23:59:59"),
            Value::Null
        ]
    );
    let distinct = driver
        .query("SELECT NULL::jsonb, 'null'::jsonb", &[], 10, &cancel)
        .unwrap();
    assert_eq!(distinct.rows[0], vec![Value::Null, json!({"json":null})]);
    let result = driver
        .query(
            "SELECT 'NaN'::numeric, 'Infinity'::numeric, '-infinity'::timestamp, 'infinity'::date",
            &[],
            10,
            &cancel,
        )
        .unwrap();
    assert_eq!(
        result.rows[0],
        vec![
            json!("NaN"),
            json!("Infinity"),
            json!("-infinity"),
            json!("infinity")
        ]
    );
    let special = driver
        .query(
            "SELECT $1::numeric, $2::numeric, $3::timestamp, $4::date",
            &[
                json!("NaN"),
                json!("Infinity"),
                json!("-infinity"),
                json!("infinity"),
            ],
            10,
            &cancel,
        )
        .unwrap();
    assert_eq!(special.rows[0], result.rows[0]);
    driver
        .query(
            "CREATE TEMP TABLE strata_network (id bigint PRIMARY KEY, amount numeric(30,10))",
            &[],
            10,
            &cancel,
        )
        .unwrap();
    driver.query("BEGIN", &[], 10, &cancel).unwrap();
    driver
        .query(
            "INSERT INTO strata_network VALUES ($1,$2)",
            &[json!(1), json!("99.1234567890")],
            10,
            &cancel,
        )
        .unwrap();
    driver.query("ROLLBACK", &[], 10, &cancel).unwrap();
    assert_eq!(
        driver
            .query("SELECT count(*) FROM strata_network", &[], 10, &cancel)
            .unwrap()
            .rows[0][0],
        "0"
    );
    driver.query("BEGIN", &[], 10, &cancel).unwrap();
    driver
        .query(
            "INSERT INTO strata_network VALUES ($1,$2)",
            &[json!(1), json!("99.1234567890")],
            10,
            &cancel,
        )
        .unwrap();
    driver.query("COMMIT", &[], 10, &cancel).unwrap();
    assert_eq!(
        driver
            .query("SELECT count(*) FROM strata_network", &[], 10, &cancel)
            .unwrap()
            .rows[0][0],
        "1"
    );
    let result = driver
        .query("SELECT * FROM generate_series(1,10000)", &[], 3, &cancel)
        .unwrap();
    assert_eq!(result.rows.len(), 3);
    assert!(result.truncated);
    let result = driver
        .query(
            "SELECT repeat('x', 100000) FROM generate_series(1,10)",
            &[],
            1000,
            &cancel,
        )
        .unwrap();
    assert_eq!(result.rows.len(), 3);
    assert!(result.truncated);
    let too_many = format!(
        "SELECT {}",
        (0..257)
            .map(|n| format!("{n} AS c{n}"))
            .collect::<Vec<_>>()
            .join(",")
    );
    assert_eq!(
        driver.query(&too_many, &[], 10, &cancel).unwrap_err(),
        "column_limit_exceeded"
    );
    assert_eq!(
        driver
            .query("SELECT 42::int", &[], 10, &cancel)
            .unwrap()
            .rows[0][0],
        42
    );
    let flag = std::sync::Arc::new(AtomicBool::new(false));
    let trigger = flag.clone();
    let worker = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(50));
        trigger.store(true, Ordering::Release);
    });
    let error = driver
        .query("SELECT pg_sleep(30)", &[], 10, &flag)
        .unwrap_err();
    worker.join().unwrap();
    assert_eq!(error, "query_cancelled");
    flag.store(false, Ordering::Release);
    assert_eq!(
        driver.query("SELECT 1", &[], 10, &flag).unwrap_err(),
        "connection_lost"
    );
}

#[test]
#[ignore = "requires disposable PostgreSQL at STRATA_TEST_PG_PORT"]
fn postgres_real_timeout_discards_the_interrupted_connection() {
    let mut c = live_config("postgres", "STRATA_TEST_PG_PORT");
    c.timeout_seconds = 1;
    let cancel = AtomicBool::new(false);
    let mut driver = open(&c, &cancel).unwrap();
    let pid = driver
        .query("SELECT pg_backend_pid()", &[], 10, &cancel)
        .unwrap()
        .rows[0][0]
        .clone();
    let start = std::time::Instant::now();
    assert_eq!(
        driver
            .query("SELECT pg_sleep(30)", &[], 10, &cancel)
            .unwrap_err(),
        "query_timeout"
    );
    assert!(start.elapsed() < Duration::from_secs(3));
    assert_eq!(
        driver.query("SELECT 1", &[], 10, &cancel).unwrap_err(),
        "connection_lost"
    );
    let observer_config = live_config("postgres", "STRATA_TEST_PG_PORT");
    let mut observer = open(&observer_config, &cancel).unwrap();
    loop {
        let active = observer
            .query(
                "SELECT count(*) FROM pg_stat_activity WHERE pid=$1 AND state='active'",
                std::slice::from_ref(&pid),
                10,
                &cancel,
            )
            .unwrap()
            .rows[0][0]
            .clone();
        if active == "0" {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(3),
            "server did not enforce statement_timeout"
        );
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[test]
#[ignore = "requires disposable PostgreSQL TLS fixture at STRATA_TEST_PG_TLS_PORT and STRATA_TEST_TLS_DIR"]
fn postgres_real_tls_requires_trusted_ca_matching_hostname_and_client_identity() {
    let mut c = live_config("postgres", "STRATA_TEST_PG_TLS_PORT");
    c.username = "strata_test".into();
    c.host = "localhost".into();
    c.tls.mode = "verify-full".into();
    let directory = std::path::PathBuf::from(std::env::var("STRATA_TEST_TLS_DIR").unwrap());
    c.tls.ca_pem = std::fs::read_to_string(directory.join("ca.crt")).unwrap();
    c.tls.certificate_pem = std::fs::read_to_string(directory.join("client.crt")).unwrap();
    c.tls.private_key_pem = std::fs::read_to_string(directory.join("client.key")).unwrap();
    let cancel = AtomicBool::new(false);
    let mut driver = open(&c, &cancel).unwrap();
    assert_eq!(
        driver
            .query(
                "SELECT ssl FROM pg_stat_ssl WHERE pid=pg_backend_pid()",
                &[],
                10,
                &cancel
            )
            .unwrap()
            .rows[0][0],
        true
    );
    drop(driver);
    let mut wrong_host = c.clone();
    wrong_host.host = "127.0.0.1".into();
    assert_eq!(
        open(&wrong_host, &cancel).err().unwrap(),
        "database_connection_failed"
    );
    let mut unknown_ca = c.clone();
    unknown_ca.tls.ca_pem.clear();
    assert_eq!(
        open(&unknown_ca, &cancel).err().unwrap(),
        "database_connection_failed"
    );
    c.tls.certificate_pem.clear();
    c.tls.private_key_pem.clear();
    assert_eq!(
        open(&c, &cancel).err().unwrap(),
        "database_connection_failed"
    );
}

#[test]
#[ignore = "requires disposable PostgreSQL at STRATA_TEST_PG_PORT"]
fn postgres_real_read_only_is_backend_enforced_and_cannot_be_reset_by_sql() {
    let mut c = live_config("postgres", "STRATA_TEST_PG_PORT");
    c.read_only = true;
    let cancel = AtomicBool::new(false);
    let mut driver = open(&c, &cancel).unwrap();
    assert_eq!(
        driver
            .query(
                "SELECT current_setting('transaction_read_only')",
                &[],
                10,
                &cancel
            )
            .unwrap()
            .rows[0][0],
        "on"
    );
    for sql in [
        "CREATE TABLE forbidden (id int)",
        "SET default_transaction_read_only = off",
        "SELECT 1; COMMIT; CREATE TABLE forbidden(id int)",
        "SELECT set_config('transaction_read_only', 'off', false)",
    ] {
        assert!(driver.query(sql, &[], 10, &cancel).is_err());
    }
    assert_eq!(
        driver
            .query(
                "SELECT current_setting('transaction_read_only')",
                &[],
                10,
                &cancel
            )
            .unwrap()
            .rows[0][0],
        "on"
    );
}

#[test]
#[ignore = "requires disposable MySQL/MariaDB at STRATA_TEST_MYSQL_PORT"]
fn mysql_real_prepared_values_transactions_and_read_only() {
    let c = live_config("mysql", "STRATA_TEST_MYSQL_PORT");
    let cancel = AtomicBool::new(false);
    let mut driver = open(&c, &cancel).unwrap();
    let result = driver
        .query(
            "SELECT CAST(? AS SIGNED) AS id, CAST(? AS DECIMAL(30,10)) AS amount, ? AS note",
            &[
                json!("9223372036854775807"),
                json!("12345678901234567890.1234567890"),
                Value::Null,
            ],
            10,
            &cancel,
        )
        .unwrap();
    assert_eq!(result.rows[0][0], "9223372036854775807");
    assert_eq!(result.rows[0][1], "12345678901234567890.1234567890");
    assert_eq!(result.rows[0][2], Value::Null);
    let temporal = driver.query("SELECT CAST('0000-00-00' AS DATE), CAST('2026-03-19 12:34:56.123' AS DATETIME(3)), CAST('-72:34:56.123' AS TIME(3)), NULL", &[], 10, &cancel).unwrap();
    assert_eq!(temporal.rows[0][0], "0000-00-00");
    assert_eq!(temporal.rows[0][1], "2026-03-19 12:34:56.123000");
    assert!(
        temporal.rows[0][2]
            .as_str()
            .unwrap()
            .starts_with("-72:34:56.123")
    );
    assert_eq!(temporal.rows[0][3], Value::Null);
    let bytes = driver
        .query(
            "SELECT ? AS bytes",
            &[json!({"base64":"AAH/"})],
            10,
            &cancel,
        )
        .unwrap();
    assert_eq!(bytes.rows[0][0], json!({"base64":"AAH/"}));
    let result = driver.query("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<100) SELECT i FROM n", &[], 3, &cancel).unwrap();
    assert_eq!(result.rows.len(), 3);
    assert!(result.truncated);
    driver
        .administration(
            "CREATE TEMPORARY TABLE strata_network (id bigint PRIMARY KEY)",
            &cancel,
        )
        .unwrap();
    driver.query("START TRANSACTION", &[], 10, &cancel).unwrap();
    driver
        .query(
            "INSERT INTO strata_network VALUES (?)",
            &[json!(1)],
            10,
            &cancel,
        )
        .unwrap();
    driver.query("ROLLBACK", &[], 10, &cancel).unwrap();
    assert_eq!(
        driver
            .query("SELECT COUNT(*) FROM strata_network", &[], 10, &cancel)
            .unwrap()
            .rows[0][0],
        "0"
    );
    let mut ro = c;
    ro.read_only = true;
    let mut reader = open(&ro, &cancel).unwrap();
    assert_eq!(
        reader.query("SELECT 1", &[], 10, &cancel).unwrap().rows[0][0],
        1
    );
    assert!(
        reader
            .query("CREATE TABLE forbidden (id int)", &[], 10, &cancel)
            .is_err()
    );
    assert!(reader.query("CALL mutate()", &[], 10, &cancel).is_err());
}

#[test]
#[ignore = "requires disposable MySQL/MariaDB at STRATA_TEST_MYSQL_PORT"]
fn mysql_real_nontransactional_targets_are_read_only_and_innodb_stays_transactional() {
    let c = live_config("mariadb", "STRATA_TEST_MYSQL_PORT");
    let cancel = AtomicBool::new(false);
    let mut driver = open(&c, &cancel).unwrap();
    for (name, engine) in [
        ("strata_guard_innodb", "InnoDB"),
        ("strata_guard_myisam", "MyISAM"),
        ("strata_guard_memory", "MEMORY"),
    ] {
        driver
            .administration(
                &format!("CREATE TEMPORARY TABLE {name}(id INT PRIMARY KEY) ENGINE={engine}"),
                &cancel,
            )
            .unwrap();
    }
    // Both write and read-only connections keep the ordinary session sequence.
    driver.query("BEGIN", &[], 10, &cancel).unwrap();
    driver.query("SELECT 1", &[], 10, &cancel).unwrap();
    driver
        .query(
            "INSERT INTO strata_guard_innodb VALUES (?)",
            &[json!(1)],
            10,
            &cancel,
        )
        .unwrap();
    driver.query("COMMIT", &[], 10, &cancel).unwrap();
    driver.query("BEGIN", &[], 10, &cancel).unwrap();
    driver
        .query(
            "UPDATE strata_guard_innodb SET id=? WHERE id=?",
            &[json!(2), json!(1)],
            10,
            &cancel,
        )
        .unwrap();
    driver.query("ROLLBACK", &[], 10, &cancel).unwrap();
    assert_eq!(
        driver
            .query("SELECT id FROM strata_guard_innodb", &[], 10, &cancel)
            .unwrap()
            .rows[0][0],
        1
    );
    // Estimated DML plans work while idle. Actual MariaDB plans preserve the
    // write target's engine guard and their changes remain rollbackable.
    driver
        .query(
            "EXPLAIN FORMAT=JSON UPDATE strata_guard_innodb SET id=2",
            &[],
            10,
            &cancel,
        )
        .unwrap();
    driver
        .query("ANALYZE FORMAT=JSON SELECT 1", &[], 10, &cancel)
        .unwrap();
    driver.query("BEGIN", &[], 10, &cancel).unwrap();
    driver
        .query(
            "ANALYZE FORMAT=JSON UPDATE strata_guard_innodb SET id=2",
            &[],
            10,
            &cancel,
        )
        .unwrap();
    driver.query("ROLLBACK", &[], 10, &cancel).unwrap();
    assert_eq!(
        driver
            .query("SELECT id FROM strata_guard_innodb", &[], 10, &cancel)
            .unwrap()
            .rows[0][0],
        1
    );
    for name in ["strata_guard_myisam", "strata_guard_memory"] {
        for sql in [
            format!(
                "INSERT INTO `{}`.`{name}` VALUES (?)",
                c.database.replace('`', "``")
            ),
            format!("UPDATE {name} SET id=?"),
            format!("DELETE FROM {name} WHERE id=?"),
            format!("ANALYZE FORMAT=JSON UPDATE {name} SET id=?"),
        ] {
            driver.query("BEGIN", &[], 10, &cancel).unwrap();
            assert_eq!(
                driver.query(&sql, &[json!(1)], 10, &cancel).unwrap_err(),
                "non_transactional_table_read_only"
            );
            driver.query("ROLLBACK", &[], 10, &cancel).unwrap();
        }
        assert_eq!(
            driver
                .query(&format!("SELECT COUNT(*) FROM {name}"), &[], 10, &cancel)
                .unwrap()
                .rows[0][0],
            "0"
        );
    }
    // DDL cannot silently commit an existing query transaction.
    driver.query("BEGIN", &[], 10, &cancel).unwrap();
    assert_eq!(
        driver
            .query(
                "CREATE TABLE forbidden_implicit_commit(id INT)",
                &[],
                10,
                &cancel
            )
            .unwrap_err(),
        "mysql_implicit_commit_requires_administrative_workflow"
    );
    assert_eq!(
        driver
            .administration("CREATE TABLE forbidden_implicit_commit(id INT)", &cancel)
            .unwrap_err(),
        "finish_open_transaction_first"
    );
    driver.query("ROLLBACK", &[], 10, &cancel).unwrap();
    let mut ro = c;
    ro.read_only = true;
    let mut reader = open(&ro, &cancel).unwrap();
    reader.query("BEGIN", &[], 10, &cancel).unwrap();
    reader.query("SELECT 1", &[], 10, &cancel).unwrap();
    reader.query("COMMIT", &[], 10, &cancel).unwrap();
}

#[test]
#[ignore = "requires disposable MySQL/MariaDB at STRATA_TEST_MYSQL_PORT"]
fn mysql_real_rollback_warning1196_and_implicit_transaction_loss_are_never_success() {
    let c = live_config("mariadb", "STRATA_TEST_MYSQL_PORT");
    let cancel = AtomicBool::new(false);
    let runtime = Runtime::new().unwrap();
    let connection = runtime
        .block_on(async {
            let mut connection = mysql_options(&c)?.connect().await.map_err(database_error)?;
            mysql_query(
                &mut connection,
                "CREATE TEMPORARY TABLE strata_unsafe_rollback(id INT PRIMARY KEY) ENGINE=MyISAM",
                &[],
                10,
                false,
            )
            .await?;
            mysql_query(&mut connection, "BEGIN", &[], 10, false).await?;
            mysql_query(
                &mut connection,
                "INSERT INTO strata_unsafe_rollback VALUES(1)",
                &[],
                10,
                false,
            )
            .await?;
            assert_eq!(
                mysql_query(&mut connection, "ROLLBACK", &[], 10, false)
                    .await
                    .unwrap_err(),
                "rollback_incomplete_non_transactional"
            );
            assert_eq!(
                mysql_query(
                    &mut connection,
                    "SELECT COUNT(*) FROM strata_unsafe_rollback",
                    &[],
                    10,
                    false
                )
                .await?
                .rows[0][0],
                "1"
            );
            Ok::<_, String>(connection)
        })
        .unwrap();
    let mut driver = Network {
        runtime,
        connection: Some(Connection::MySql(connection)),
        timeout: Duration::from_secs(2),
        read_only: false,
        mysql: true,
        mysql_transaction: false,
        _tunnel: None,
    };
    driver.query("BEGIN", &[], 10, &cancel).unwrap();
    // Simulate an implicit server commit outside the guarded query path.
    let Some(Connection::MySql(connection)) = driver.connection.as_mut() else {
        unreachable!()
    };
    driver
        .runtime
        .block_on(sqlx::raw_sql("COMMIT").execute(connection))
        .unwrap();
    assert_eq!(
        driver.query("ROLLBACK", &[], 10, &cancel).unwrap_err(),
        "transaction_state_lost"
    );
    assert!(!driver.is_connected());
}

#[test]
#[ignore = "requires disposable MySQL/MariaDB at STRATA_TEST_MYSQL_PORT"]
fn mysql_real_timeout_cancellation_and_backend_read_only() {
    let mut c = live_config("mysql", "STRATA_TEST_MYSQL_PORT");
    c.timeout_seconds = 1;
    let cancel = AtomicBool::new(false);
    let mut driver = open(&c, &cancel).unwrap();
    let id = driver
        .query("SELECT CONNECTION_ID()", &[], 10, &cancel)
        .unwrap()
        .rows[0][0]
        .clone();
    let start = std::time::Instant::now();
    assert_eq!(
        driver
            .query("SELECT SLEEP(30)", &[], 10, &cancel)
            .unwrap_err(),
        "query_timeout"
    );
    assert!(start.elapsed() < Duration::from_secs(3));
    assert_eq!(
        driver.query("SELECT 1", &[], 10, &cancel).unwrap_err(),
        "connection_lost"
    );
    let mut observer = open(&c, &cancel).unwrap();
    loop {
        let active=observer.query("SELECT COUNT(*) FROM information_schema.processlist WHERE id=? AND command='Query'",std::slice::from_ref(&id),10,&cancel).unwrap().rows[0][0].clone();
        if active == "0" {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(3),
            "server did not enforce statement deadline"
        );
        std::thread::sleep(Duration::from_millis(25));
    }
    let mut driver = open(&c, &cancel).unwrap();
    let flag = std::sync::Arc::new(AtomicBool::new(false));
    let signal = flag.clone();
    let thread = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(50));
        signal.store(true, Ordering::Release)
    });
    assert_eq!(
        driver
            .query("SELECT SLEEP(30)", &[], 10, &flag)
            .unwrap_err(),
        "query_cancelled"
    );
    thread.join().unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    bounded(&runtime, Duration::from_secs(2), &cancel, async {
        let mut connection = mysql_options(&c)?.connect().await.map_err(database_error)?;
        mysql_query(
            &mut connection,
            "CREATE TEMPORARY TABLE ro_test(id int)",
            &[],
            10,
            false,
        )
        .await?;
        // A temporary table is allowed by backend read-only rules, so verify a
        // persistent write against a table in this disposable database instead.
        mysql_query(
            &mut connection,
            "CREATE TABLE IF NOT EXISTS strata_backend_ro(id int)",
            &[],
            10,
            false,
        )
        .await?;
        let error = mysql_query(
            &mut connection,
            "INSERT INTO strata_backend_ro VALUES (1)",
            &[],
            10,
            true,
        )
        .await
        .unwrap_err();
        assert!(error.starts_with("database_error:"));
        mysql_query(
            &mut connection,
            "DROP TABLE strata_backend_ro",
            &[],
            10,
            false,
        )
        .await?;
        Ok(())
    })
    .unwrap();
}

#[test]
#[ignore = "requires disposable MariaDB TLS fixture at STRATA_TEST_MYSQL_TLS_PORT and STRATA_TEST_MYSQL_TLS_DIR"]
fn mysql_real_tls_requires_trusted_ca_matching_hostname_and_client_identity() {
    let mut c = live_config("mariadb", "STRATA_TEST_MYSQL_TLS_PORT");
    c.host = "localhost".into();
    c.tls.mode = "verify-full".into();
    let root = std::path::PathBuf::from(std::env::var("STRATA_TEST_MYSQL_TLS_DIR").unwrap());
    c.tls.ca_pem = std::fs::read_to_string(root.join("ca.crt")).unwrap();
    c.tls.certificate_pem = std::fs::read_to_string(root.join("client.crt")).unwrap();
    c.tls.private_key_pem = std::fs::read_to_string(root.join("client.key")).unwrap();
    let cancel = AtomicBool::new(false);
    let mut driver = open(&c, &cancel).unwrap();
    assert_eq!(
        driver.query("SELECT 42", &[], 10, &cancel).unwrap().rows[0][0],
        42
    );
    drop(driver);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    bounded(&runtime, Duration::from_secs(2), &cancel, async {
        // Simulate the transport endpoint used by an SSH tunnel: TLS must keep
        // verifying localhost from configuration, while TCP connects by IP.
        let mut connection = mysql_options(&c)?
            .host("127.0.0.1")
            .connect()
            .await
            .map_err(database_error)?;
        let result = mysql_query(&mut connection, "SELECT 42", &[], 10, false).await?;
        assert_eq!(result.rows[0][0], 42);
        Ok(())
    })
    .unwrap();
    let mut wrong_host = c.clone();
    wrong_host.host = "127.0.0.1".into();
    assert_eq!(
        open(&wrong_host, &cancel).err().unwrap(),
        "database_connection_failed"
    );
    let mut unknown_ca = c.clone();
    unknown_ca.tls.ca_pem.clear();
    assert_eq!(
        open(&unknown_ca, &cancel).err().unwrap(),
        "database_connection_failed"
    );
    c.tls.certificate_pem.clear();
    c.tls.private_key_pem.clear();
    assert_eq!(
        open(&c, &cancel).err().unwrap(),
        "database_connection_failed"
    );
}
