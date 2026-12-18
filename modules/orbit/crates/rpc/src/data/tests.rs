use crate::{MAX_INPUT, run, text};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{atomic::AtomicBool, mpsc};

fn data(req: &Value) -> Result<Value, String> {
    let result = run(
        req,
        &AtomicBool::new(false),
        &mpsc::channel().1,
        &mut |_| {},
    )?;
    assert_eq!(result["status"], 200);
    assert_eq!(result["bytes"], text(&result["body"]).len());
    Ok(serde_json::from_str(text(&result["body"])).unwrap())
}

#[test]
fn csv_quoting_projection_schema_and_row_limit() {
    let mut req = json!({
        "protocol":"data", "url":"file:upload.csv",
        "options":{"fileData":"id,title,qty\n001,\"tea, coffee\",2\n002,milk,12", "maxRows":1},
        "body":"SELECT id, title, qty + 1 AS next FROM data ORDER BY qty"
    });
    let result = data(&req).unwrap();
    assert_eq!(result["columns"], json!(["id", "title", "next"]));
    assert_eq!(result["rows"], json!([["001", "tea, coffee", 3]]));
    assert_eq!(result["truncated"], true);
    req["options"]["discover"] = json!(true);
    let schema = data(&req).unwrap();
    assert_eq!(schema["rows"], json!([["data", "id"]]));
}

#[test]
fn json_missing_columns_and_quoted_identifiers() {
    let req = json!({
        "protocol":"data", "url":"file:upload.json",
        "options":{"fileData":r#"[{"a\"b":1,"id":2},{"id":1}]"#},
        "body":r#"SELECT "a""b" FROM data ORDER BY id"#
    });
    let result = data(&req).unwrap();
    assert_eq!(result["rows"], json!([[null], [1]]));
    assert_eq!(result["truncated"], false);
}

#[test]
fn file_sql_cannot_write_access_paths_or_ignore_deadlines() {
    let mut req = json!({"protocol":"data", "url":"file:input.csv", "options":{"fileData":"x\na"}});
    for sql in [
        "UPDATE data SET x=5",
        "ATTACH DATABASE ':memory:' AS other",
        "PRAGMA query_only=OFF",
        "SELECT * FROM data; SELECT * FROM data",
        "SELECT load_extension('unavailable')",
        "SELECT zeroblob(99999999)",
    ] {
        req["body"] = json!(sql);
        assert!(data(&req).is_err(), "{sql}");
    }
    req["body"] = json!("SELECT zeroblob(350000) FROM data");
    let large = data(&req).unwrap();
    assert_eq!(large["truncated"], true);
    assert_eq!(large["rows"], json!([]));
    req["timeoutMs"] = json!(5);
    req["body"] =
        json!("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n) SELECT max(i) FROM n");
    assert_eq!(data(&req).unwrap_err(), "Request timed out");
    req["body"] = json!("SELECT * FROM data");
    req["options"] = json!({});
    assert!(data(&req).is_err());
    req["options"]["fileData"] = json!("x".repeat(MAX_INPUT + 1));
    assert!(data(&req).is_err());
}

#[test]
fn remote_csv_wire_uses_authentication() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/file.csv", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let (mut client, _) = listener.accept().unwrap();
        let fields = BufReader::new(&client)
            .lines()
            .map(Result::unwrap)
            .take_while(|line| !line.is_empty())
            .collect::<Vec<_>>();
        assert!(
            fields
                .iter()
                .any(|line| line.eq_ignore_ascii_case("authorization: Bearer test"))
        );
        let body = "name,value\na,1\nb,2";
        write!(
            client,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
    });
    let result = data(&json!({
        "protocol":"data", "url":url, "headers":{"Authorization":"Bearer test"},
        "body":"SELECT sum(value) FROM data", "timeoutMs":3000
    }))
    .unwrap();
    assert_eq!(result["rows"], json!([[3]]));
    server.join().unwrap();
}

#[test]
fn rejects_unsafe_db_settings_before_connecting() {
    for db in ["postgresql", "mysql"] {
        let mut req = json!({
            "protocol":"data", "url":format!("{db}://test@127.0.0.1/db"),
            "body":"DROP TABLE example",
        });
        assert!(data(&req).unwrap_err().contains("Read-only"));
        req["body"] = json!("SELECT 1");
        req["url"] = json!(format!("{db}://test@127.0.0.1/db?sslkey=local-file"));
        assert!(data(&req).unwrap_err().contains("sslmode"));
    }
}

#[test]
#[ignore = "requires a disposable PostgreSQL cluster on ORBIT_TEST_PG_PORT"]
fn disposable_postgres() {
    let port: u16 = std::env::var("ORBIT_TEST_PG_PORT")
        .unwrap()
        .parse()
        .unwrap();
    let mut req = json!({
        "protocol":"data", "timeoutMs":4000,
        "url":format!("postgresql://orbit_test@127.0.0.1:{port}/postgres"),
        "options":{"password":std::env::var("ORBIT_TEST_PG_PASSWORD").unwrap()},
        "body":"SELECT 42::int AS answer, NULL AS optional, 42.002::numeric AS precise, true AS enabled"
    });
    assert!(data(&req).is_err(), "untrusted certificate was accepted");
    req["options"]["caCert"] = json!(std::env::var("ORBIT_TEST_PG_CA").unwrap());
    assert_eq!(
        data(&req).unwrap()["rows"],
        json!([[42, null, "42.002", true]])
    );
    req["body"] = json!("SELECT 1 AS name WHERE false");
    assert_eq!(data(&req).unwrap()["columns"], json!(["name"]));
    req["body"] = json!("SELECT 1; SELECT 2");
    assert!(data(&req).is_err());
    req["options"]["readOnly"] = json!(false);
    req["body"] = json!("CREATE TABLE orbit_sample (id integer)");
    data(&req).unwrap();
    req["options"]["maxRows"] = json!(1);
    req["body"] = json!("INSERT INTO orbit_sample VALUES (1), (2) RETURNING id");
    let written = data(&req).unwrap();
    assert_eq!(written["affected"], 2);
    assert_eq!(written["truncated"], true);
    assert_eq!(written["rows"], json!([[1]]));
    req["options"]["maxRows"] = json!(1000);
    req["options"]["discover"] = json!(true);
    assert_eq!(data(&req).unwrap()["rows"][0][1], "orbit_sample");
    req["options"]["discover"] = json!(false);
    req["options"]["readOnly"] = json!(true);
    req["body"] = json!("WITH gone AS (DELETE FROM orbit_sample RETURNING *) SELECT * FROM gone");
    assert!(data(&req).is_err());
    req["body"] = json!("SELECT * FROM orbit_sample ORDER BY id");
    assert_eq!(data(&req).unwrap()["rows"], json!([[1], [2]]));
}

// A deterministic MySQL protocol 4.1 peer. No real credentials or database
// service required. Verify connection selection, transaction mode, prepare,
// text result metadata and row decoding across an actual TCP socket.
#[test]
fn mysql_protocol_round_trip() {
    use std::io::Read;
    use std::net::TcpStream;
    use std::time::Duration;

    fn send(socket: &mut TcpStream, seq: u8, data: &[u8]) {
        let header = [u8::try_from(data.len()).unwrap(), 0, 0, seq];
        socket
            .write_all(&[header.as_slice(), data].concat())
            .unwrap();
    }
    fn receive(socket: &mut TcpStream) -> Vec<u8> {
        let mut header = [0; 4];
        socket.read_exact(&mut header).unwrap();
        assert_eq!(&header[1..3], &[0, 0]);
        let mut payload = vec![0; usize::from(header[0])];
        socket.read_exact(&mut payload).unwrap();
        payload
    }

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!(
        "mysql://{}/sample?ssl-mode=disabled",
        listener.local_addr().unwrap()
    );
    let server = std::thread::spawn(move || {
        let (mut client, _) = listener.accept().unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut handshake = b"\x0a8.0.36\0\x01\0\0\0abcdefgh\0".to_vec();
        // CLIENT_MYSQL, CONNECT_WITH_DB, PROTOCOL_41, SECURE_CONNECTION, PLUGIN_AUTH.
        handshake.extend([9, 0x82, 45, 2, 0, 8, 0, 21]);
        handshake.extend([0; 10]);
        handshake.extend(b"ijklmnopqrst\0mysql_native_password\0");
        send(&mut client, 0, &handshake);
        let auth = receive(&mut client);
        assert!(auth.windows(7).any(|s| s == b"tester\0"));
        assert!(auth.windows(7).any(|s| s == b"sample\0"));
        const OK: &[u8] = &[0, 0, 0, 2, 0, 0, 0];
        const EOF: &[u8] = &[0xfe, 0, 0, 2, 0];
        send(&mut client, 2, OK);
        assert!(receive(&mut client).starts_with(b"\x03SET "));
        send(&mut client, 1, OK);
        assert_eq!(receive(&mut client), b"\x03START TRANSACTION READ ONLY");
        send(&mut client, 1, OK);
        assert_eq!(receive(&mut client), b"\x16SELECT 42 AS n");
        // COM_STMT_PREPARE_OK and ColumnDefinition41 (one MYSQL_TYPE_LONG).
        send(&mut client, 1, &[0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
        let column = b"\x03def\0\0\0\x01n\0\x0c\x3f\0\x0b\0\0\0\x03\0\0\0\0\0";
        send(&mut client, 2, column);
        send(&mut client, 3, EOF);
        assert_eq!(receive(&mut client), b"\x03SELECT 42 AS n");
        send(&mut client, 1, &[1]);
        send(&mut client, 2, column);
        send(&mut client, 3, EOF);
        send(&mut client, 4, b"\x0242");
        send(&mut client, 5, EOF);
    });
    let result = data(&json!({
        "protocol":"data", "url":url, "options":{"username":"tester"},
        "body":"SELECT 42 AS n", "timeoutMs":3000
    }));
    server.join().unwrap();
    let result = result.unwrap();
    assert_eq!(result["columns"], json!(["n"]));
    assert_eq!(result["rows"], json!([[42]]));
}
