use orbit_scripts::execute;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

fn run(script: &str) -> Result<Value, String> {
    execute(json!({
        "phase": "prerequest", "script": script, "request": {"method":"GET", "url":"https://example.org"},
    }))
}

#[test]
fn request_selection_distinguishes_stop_from_default_order() {
    let order = run("pm.execution.setNextRequest('A'); pm.execution.setNextRequest('B')").unwrap();
    assert_eq!(order["nextRequest"], "B");
    assert!(run("").unwrap().get("nextRequest").is_none());
    assert_eq!(
        run("pm.execution.setNextRequest(null)")
            .unwrap()
            .get("nextRequest"),
        Some(&Value::Null)
    );
    assert!(run("pm.execution.setNextRequest({})").is_err());
}

#[test]
fn edits_use_postman_scope_precedence_and_preserve_protocol_options() {
    let output = execute(json!({
        "phase": "prerequest", "iteration": 1, "iterationCount": 2,
        "request": {"name":"List", "url":"{{base}}/items", "method":"GET", "protocol":"http",
            "options":{"privateKey":"opaque"}, "headers":{"old":"old", "X-Id":"1"}},
        "globals": {"base":"global", "remove":0}, "collectionVariables":{"base":"collection"},
        "environment":{"base":"https://example.org","id":13}, "iterationData":{"id":17},
        "variables":{"id":11},
        "script":r#"
            pm.expect(pm.response).to.be.undefined;
            pm.expect(pm.info).to.include({requestName:"List", iteration:1, iterationCount:2});
            pm.expect(pm.request.options).to.be.undefined;
            pm.expect(pm.variables.get("id")).to.equal(11);
            pm.variables.unset("id");
            pm.expect(pm.variables.get("id")).to.equal(17);
            pm.request.url.update(pm.variables.replaceIn(pm.request.url + "/{{id}}"));
            pm.request.headers.remove("OLD");
            pm.request.headers.upsert({key:"x-id", value:pm.iterationData.get("id")});
            pm.request.headers.add({key:"Accept",value:"application/json"});
            pm.request.body.update({raw:JSON.stringify(pm.environment.toObject())});
            pm.request.method = "POST";
            pm.environment.unset("base");
            pm.variables.set("fallback",pm.variables.get("base"));
            pm.globals.clear();
            pm.collectionVariables.set("value",false);
            pm.execution.skipRequest();
            console.info("set", {id:pm.request.headers.get("X-ID")});
        "#
    }))
    .unwrap();
    assert_eq!(output["request"]["url"], "https://example.org/items/17");
    assert_eq!(
        output["request"]["headers"],
        json!({"X-Id":"17","Accept":"application/json"})
    );
    assert_eq!(output["request"]["method"], "POST");
    assert_eq!(output["request"]["options"]["privateKey"], "opaque");
    assert_eq!(
        output["request"]["body"],
        r#"{"base":"https://example.org","id":13}"#
    );
    assert_eq!(output["environment"], json!({"id":13}));
    assert_eq!(output["globals"], json!({}));
    assert_eq!(output["variables"], json!({"fallback":"collection"}));
    assert_eq!(output["collectionVariables"]["value"], false);
    assert_eq!(output["skipRequest"], true);
    assert_eq!(
        output["logs"][0],
        json!({"level":"info","body":"set {\"id\":\"17\"}"})
    );
}

#[test]
fn post_response_tests_run_in_order_and_collect_independent_failures() {
    let output = execute(json!({
        "phase":"test", "request":{"method":"POST"}, "response": {
            "status":201, "statusText":"Created", "body":r#"{"items":[{"id":7}],"active":true}"#,
            "elapsedMs":33,"bytes":34, "headers":{"Content-Type":"application/json"}},
        "script": r#"
            pm.request.method = "DELETE";
            pm.test("status", () => {
                pm.response.to.have.status(201);
                pm.response.to.have.status("Created");
                pm.response.to.be.success.and.to.not.be.serverError;
                pm.response.to.have.header("content-type","application/json");
                pm.response.to.have.jsonBody("items[0].id",7);
                pm.expect(pm.response.responseTime).to.be.at.most(40);
                pm.expect(pm.response.responseSize).to.be.within(0,100);
            }).test("bad", () => pm.response.to.have.status(401));
            pm.test("JSON", async () => {
                const value = await Promise.resolve(pm.response.json());
                pm.expect(value).to.have.property("active").that.is.true;
                pm.expect(value).to.have.nested.property("items[0].id",7);
                pm.expect(value.items).to.be.an("array").of.length(1);
                pm.expect(value.items).to.deep.include({id:7});
                pm.expect(value).to.have.allDoesNotExist;
            });
            pm.test.skip("later", () => { throw Error("not called") });
            pm.test("callback", done => Promise.resolve().then(() => done()));
            pm.test("async failure", async () => { throw Error("failed") });
            pm.test("last", () => {
                pm.expect(pm.response.text()).to.match(/items/);
                pm.expect(pm.response.json()).to.have.keys("active","items");
                pm.expect([1,2,3]).to.include.members([2,3]);
                pm.expect([1,2]).to.have.length.above(0);
                pm.environment.set("id",pm.response.json().items[0].id);
            });
            pm.expect(pm.test.index()).to.equal(7);
        "#
    }))
    .unwrap();
    assert_eq!(output["request"], json!({"method":"POST"}));
    let tests = output["tests"].as_array().unwrap();
    assert_eq!(tests.len(), 7);
    assert!(tests[0]["ok"].as_bool().unwrap(), "{tests:?}");
    assert_eq!(tests[1]["ok"], false);
    assert!(
        tests[2]["error"]
            .as_str()
            .unwrap()
            .contains("Unsupported assertion"),
        "{tests:?}"
    );
    assert_eq!(tests[3]["skipped"], true);
    assert_eq!(tests[4]["ok"], true);
    assert_eq!(tests[5]["error"], "failed");
    assert!(tests[6]["ok"].as_bool().unwrap(), "{tests:?}");
    assert_eq!(output["environment"]["id"], 7);
}

#[test]
fn runtime_has_no_host_capabilities_or_shared_state() {
    run(r#"
        for (const name of ["require","std","os","process","fetch","XMLHttpRequest","WebSocket",
            "setTimeout","Atomics","SharedArrayBuffer","Deno","Bun","Worker","WebAssembly"]) {
            pm.expect(globalThis[name],name).to.be.undefined;
        }
        pm.expect(pm.sendRequest).to.be.undefined;
        globalThis.leak = 7;
        Object.prototype.poison = 9;
    "#)
    .unwrap();
    run("pm.expect(globalThis.leak).to.be.undefined; pm.expect(({}).poison).to.be.undefined")
        .unwrap();
    assert!(run("await import('node:fs')").is_err());
    assert!(run("pm.iterationData.set('id', 2)").is_err());
    assert!(run("pm.expect(1).to.equal(2)").is_err());
    assert!(run("const invalid = ;").is_err());
    assert!(run("pm.test('hanging', done => {})").is_err());
}

#[test]
fn interrupt_terminates_sync_and_async_loops() {
    for script in ["while (true) {}", "while (true) await Promise.resolve()"] {
        let start = Instant::now();
        let err = run(script).unwrap_err();
        assert!(err.contains("time limit"), "{err}");
        assert!(start.elapsed() < Duration::from_secs(5));
    }
}

#[test]
fn resources_and_untrusted_output_are_bounded() {
    assert!(run(&" ".repeat(65 * 1024)).is_err());
    assert!(run("new ArrayBuffer(32 * 1024 * 1024)").is_err());
    assert!(run("function recurse(){ recurse() } recurse()").is_err());
    assert!(run("for(let i=0;i<101;i++) console.log(i)").is_err());
    assert!(run("for(let i=0;i<101;i++) pm.test('ok',()=>{})").is_err());
    assert!(run("pm.environment.set('large','a'.repeat(1100000))").is_err());
    assert!(run("Object.prototype.toJSON = () => ({skipRequest:true})").is_err());
    assert!(run("pm.request.method = []").is_err());
    assert!(execute(json!({"phase":"test","script":"","request":{}})).is_err());
    assert!(execute(json!({"phase":"unknown","script":"","request":{}})).is_err());
    assert_eq!(run("").unwrap()["tests"], json!([]));
}

#[test]
fn grpc_messages_metadata_and_script_variables_are_available_in_tests() {
    let output = execute(json!({
        "phase": "test", "request":{"protocol":"grpc"},
        "response":{"status":0,"statusText":"OK","headers":{"x-id":"id"},
            "trailers":{"x-end":"end"},"body":r#"[{"count":1},{"count":2}]"#},
        "script": r#"
            pm.expect(pm.response.statusCode).to.equal(0);
            pm.expect(pm.response.messages.count()).to.equal(2);
            pm.expect(pm.response.messages.idx(1).data).to.have.any.keys("count","total");
            pm.expect(pm.response.messages.idx(0).data).to.have.all.keys(["count"]);
            pm.expect(pm.response.trailers.get("x-end")).to.equal("end");
            pm.expect(pm.response.metadata.get("X-ID")).to.equal("id");
            pm.expect(pm.variables.replaceIn("{{$guid}}")).to.have.lengthOf(36);
            pm.expect(pm.variables.replaceIn("{{unknown}}")).to.equal("{{unknown}}");
            pm.variables.set("__proto__", "plain key");
            pm.expect(pm.variables.get("__proto__")).to.equal("plain key");
            pm.test("skip is unavailable", () => pm.execution.skipRequest());
        "#
    }))
    .unwrap();
    assert_eq!(output["variables"]["__proto__"], "plain key");
    assert_eq!(output["skipRequest"], false);
    assert_eq!(output["tests"][0]["ok"], false);
}
