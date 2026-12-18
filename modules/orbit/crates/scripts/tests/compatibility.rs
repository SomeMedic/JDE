use orbit_scripts::execute;
use serde_json::{Value, json};

fn post(source: &str) -> Value {
    execute(json!({
        "phase": "test", "script": source,
        "request": {"method":"GET", "name":"Read", "headers":{"Cookie":"help=on; item=eQ=="}},
        "response":{"status":200, "statusText":"OK", "elapsedMs":37, "bytes":48,
            "headers":{"Content-Type":"application/json","Set-Cookie":"test=ok; Path=/"},
            "body":r#"{"items":[{"id":7,"name":"Orbit"}],"enabled":true}"#},
        "environmentName":"Local","environmentId":"e1","collectionName":"Inventory",
        "collectionId":"c1","folderPath":"Public/Items"
    }))
    .unwrap()
}

#[test]
fn response_and_values_have_bounded_local_schema_assertions() {
    let output = post(
        r##"
        const schema = {
            type:"object", required:["items","enabled"], additionalProperties:false,
            properties:{
                items:{type:"array", minItems:1, uniqueItems:true, items:{$ref:"#/definitions/item"}},
                enabled:{type:"boolean"}
            },
            definitions:{item:{
                type:"object", required:["id","name"], properties:{
                    id:{type:"integer", minimum:1}, name:{type:"string",pattern:"^[A-Z]",maxLength:8}
                }
            }}
        };
        pm.response.to.have.jsonSchema(schema);
        pm.expect(pm.response.json()).to.have.jsonSchema(schema);
        pm.expect(["hello",7]).to.have.jsonSchema({
            type:"array",items:[{type:"string"},{const:7}],additionalItems:false,
            contains:{type:"number",multipleOf:0.5}
        });
        pm.expect({x:1}).not.to.have.jsonSchema({required:["y"]});
        pm.expect("mail@example.com").to.have.jsonSchema({type:"string",format:"email"});
        pm.expect("abc").not.to.have.jsonSchema({format:"date-time"});
        pm.expect(9).to.have.jsonSchema({oneOf:[{type:"null"},{minimum:5,not:{const:6}}]});
        pm.expect({port: 42}).to.have.jsonSchema({
            if:{required:["port"]}, then:{properties:{port:{allOf:[{minimum:1},{maximum:65535}]}}}
        });
        pm.test("report path", () => {
            schema.definitions.item.properties.id.minimum=8;
            pm.response.to.have.jsonSchema(schema);
        });
    "##,
    );
    assert_eq!(output["tests"][0]["ok"], false);
    assert!(
        output["tests"][0]["error"]
            .as_str()
            .unwrap()
            .contains("/items/0/id")
    );
}

#[test]
fn invalid_schemas_and_external_refs_never_pass_a_negative_check() {
    let output = post(
        r##"
        for (const schema of [
            {$ref: "https://example.test/other.json"}, {$ref:"#"}, {$ref:"#/missing"},
            {type:"blah"}, {required:"id"}, {pattern:"["}, {unsupportedKeyword:1},
            {properties:{missing:{$ref:"file:///invalid"}}}
        ]) {
            pm.test("invalid", () => pm.expect(43).not.to.have.jsonSchema(schema));
        }
    "##,
    );
    assert_eq!(output["tests"].as_array().unwrap().len(), 8);
    assert!(
        output["tests"]
            .as_array()
            .unwrap()
            .iter()
            .all(|test| test["ok"] == false)
    );
}

#[test]
fn request_url_preserves_raw_query_pairs_and_edits_only_named_fields() {
    let output = execute(json!({
        "phase":"prerequest","request":{
            "url":"https://api.example.test:8443/v1/hello?tag=one&tag=two&raw=a%2Bb&flag#anchor",
            "headers":{"x-demo":"value"},"body":"before","options":{"privateKey":"opaque"}
        },
        "script":r#"
            const link = pm.request.url;
            pm.expect(link.protocol).to.equal("https");
            pm.expect(link.host).to.deep.equal(["api","example","test"]);
            pm.expect(link.getHost()).to.equal("api.example.test");
            pm.expect(link.port).to.equal("8443");
            pm.expect(link.path).to.deep.equal(["v1","hello"]);
            pm.expect(link.getPath()).to.equal("/v1/hello");
            pm.expect(link.query.count()).to.equal(4);
            pm.expect(link.query.idx(1).value).to.equal("two");
            link.query.remove("tag");
            link.addQueryParams([{key:"limit",value:5}]);
            link.query.upsert({key:"limit",value:10});
            link.query.add({key:"q",value:"test & sample"});
            pm.expect(link.getPathWithQuery()).to.equal("/v1/hello?raw=a%2Bb&flag&limit=10&q=test%20%26%20sample");
            pm.request.headers.add("Accept: text/plain");
            pm.expect(pm.request.headers.toJSON()).to.have.lengthOf(2);
            pm.expect(pm.request.toJSON()).not.to.have.property("options");
            pm.request.body.update({mode:"raw",raw:"after"});
        "#
    })).unwrap();
    assert_eq!(
        output["request"]["url"],
        "https://api.example.test:8443/v1/hello?raw=a%2Bb&flag&limit=10&q=test%20%26%20sample#anchor"
    );
    assert_eq!(output["request"]["body"], "after");
    assert_eq!(output["request"]["headers"]["Accept"], "text/plain");
}

#[test]
fn chai_and_postman_matchers_work_on_common_collection_examples() {
    let output = post(
        r#"
        pm.response.to.be.ok.and.withBody.and.json;
        pm.response.to.have.body(/"items"/);
        pm.response.to.have.body({enabled:true,items:[{name:"Orbit",id:7}]});
        pm.expect(pm.response.reason()).to.equal("OK");
        pm.expect(pm.response.responseTime).to.be.finite.and.greaterThanOrEqual(0);
        pm.expect(pm.response.headers).to.respondTo("get");
        pm.expect(new Set(["x"])).to.have.lengthOf(1);
        pm.expect([1,2,3]).to.include.ordered.members([1,2]);
        pm.expect([1,2,3]).to.not.include.ordered.members([2,3]);
        pm.expect([{id:1},{id:2}]).to.have.deep.ordered.members([{id:1},{id:2}]);
        pm.expect(pm.response.json()).to.have.ownProperty("items").that.is.instanceOf(Array);
        pm.expect({a:{b:2}}).to.nested.include({"a.b":2});
        pm.expect(() => {throw new Error("useful")}).to.throw(Error,/useful/);
        pm.test("error message matters", () => pm.expect(() => {throw new Error("wrong")}).to.throw(Error,/useful/));
    "#,
    );
    assert_eq!(output["tests"][0]["ok"], false);
}

#[test]
fn scope_metadata_and_cookie_views_expose_only_explicit_http_values() {
    post(
        r#"
        pm.expect(pm.environment.name).to.equal("Local");
        pm.expect(pm.environment.id).to.equal("e1");
        pm.expect(pm.collectionVariables.id).to.equal("c1");
        pm.expect(pm.execution.location).to.eql(["Inventory","Public","Items","Read"]);
        pm.expect(pm.cookies.has("item")).to.be.true;
        pm.expect(pm.cookies.get("item")).to.equal("eQ==");
        pm.expect(pm.cookies.toObject()).to.include({help:"on",test:"ok"});
        pm.expect(pm.cookies.jar).to.be.undefined;
        pm.expect(pm.environment.toObject()).to.eql({});
        pm.expect(pm.request.headers.get("authorization")).to.be.undefined;
    "#,
    );
}

#[test]
fn dynamic_values_and_legacy_scripts_round_trip_through_bounded_scopes() {
    let output = post(
        r#"
        pm.expect(pm.variables.replaceIn("{{$randomEmail}}")).to.match(/^[^@]+@[^@]+[.][^@]+$/);
        pm.expect(pm.variables.replaceIn("{{$randomBoolean}}")).to.be.oneOf(["true","false"]);
        pm.expect(pm.variables.replaceIn("{{$randomHexColor}}")).to.match(/^#[0-9a-f]{6}$/i);
        pm.expect(pm.variables.replaceIn("{{$randomIP}}")).to.match(/^\d+(\.\d+){3}$/);
        pm.expect(pm.variables.replaceIn("{{$randomFullName}}")).not.to.include("{{");
        pm.expect(pm.variables.replaceIn("{{$unsupported}}")).to.equal("{{$unsupported}}");
        postman.setEnvironmentVariable("last",JSON.parse(responseBody).items[0].id);
        postman.setGlobalVariable("test","ok");
        postman.setNextRequest(null);
        tests["status"] = responseCode.code === 200;
        tests["failed"] = false;
    "#,
    );
    assert_eq!(output["tests"][0]["ok"], true);
    assert_eq!(output["tests"][1]["ok"], false);
    assert_eq!(output["environment"]["last"], 7);
    assert_eq!(output["globals"]["test"], "ok");
    assert_eq!(output["nextRequest"], Value::Null);
}

#[test]
fn no_op_scripts_preserve_url_bytes_and_do_not_gain_host_cookies() {
    for url in [
        "https://[::1]:8080/path?q=a%20b&flag&x=3+4#ok",
        "{{base.url}}/space here?x={{unresolved}}&x=%zz",
        "https://example.test?#",
        "https://example.test?x=3&x=4",
        "wss://example.test/?q=☄",
        "http://example.test/",
        "/relative/items",
    ] {
        let output = execute(json!({
            "phase":"prerequest","request":{"url":url,"options":{"cookies":{"hidden":"yes"}}},
            "script":r#"
                pm.expect(pm.cookies.toObject()).to.be.empty;
                pm.expect(pm.request.url.toJSON()).to.equal(String(pm.request.url));
                pm.expect(pm.execution.location.current).to.equal("");
                pm.expect(pm.request.body.mode).to.equal("raw");
            "#
        }))
        .unwrap();
        assert_eq!(output["request"]["url"], url);
    }
    execute(json!({
        "phase":"test","request":{},"response":{"status":200,"headers":{"set-cookie":"id=123; Secure; HttpOnly"}},
        "script":"pm.expect(pm.cookies.has('id')).to.equal(false)"
    })).unwrap();
}

#[test]
fn sdk_helpers_are_consistent_with_wire_fields() {
    let output = execute(json!({
        "phase":"prerequest","request":{"url":"https://example.test","name":"Read"},
        "scriptOwnerName":"Items", "folderPath":["Items"],
        "script":r#"
            pm.expect(pm.execution.location.current).to.equal("Items");
            pm.expect(pm.request.url.getRemote(true)).to.equal("example.test:443");
            pm.request.url.addQueryParams("first=1&second=2");
            pm.request.url.removeQueryParams(["first", "second"]);
            pm.request.url.query.add({key:"q",value:"{{query}}"});
            pm.request.headers.upsert("Accept: application/json");
            pm.request.to.have.header("accept","application/json");
            pm.expect(pm.request).not.to.have.header("x-unused");
            pm.expect(pm.request.headers.find(h => h.key === "Accept")).to.have.property("value");
        "#
    }))
    .unwrap();
    assert_eq!(output["request"]["url"], "https://example.test?q={{query}}");
    post(
        r#"
        pm.expect(pm.response).to.have.status(200);
        pm.response.to.have.responseTime.below(100);
        pm.response.to.have.responseSize(48);
        pm.expect(pm.response).to.have.jsonSchema({required:["items"]});
        pm.expect(pm.response.toJSON()).to.have.keys("code","status","header","body","responseTime","responseSize");
        pm.expect([{"item":1}]).to.have.nested.property("[0].item",1);
    "#,
    );
}

#[test]
fn schemas_reject_bad_data_with_a_useful_path_and_match_local_recursion() {
    post(
        r##"
        const node = {type:"object",required:["name"],properties:{
            name:{minLength:1,type:"string"}, child:{$ref:"#"}
        }};
        pm.expect({name:"A",child:{name:"B"}}).to.have.jsonSchema(node);
        pm.expect({name:"A",child:{name:""}}).not.to.have.jsonSchema(node);
        pm.expect([1,2,1]).not.to.have.jsonSchema({uniqueItems:true});
        pm.expect({x:1,y:"x"}).not.to.have.jsonSchema({patternProperties:{"^[xy]$":{type:"number"}}});
        pm.expect({x:0}).not.to.have.jsonSchema({dependencies:{x:["y"]}});
        pm.expect({"a/b":3}).to.have.jsonSchema({
            definitions:{"a/b":{const:3}},properties:{"a/b":{$ref:"#/definitions/a~1b"}}
        });
        pm.expect("🪐").to.have.jsonSchema({maxLength:1});
        pm.expect(0.3).to.have.jsonSchema({multipleOf:0.1});
        pm.expect("2026-02-29").not.to.have.jsonSchema({format:"date"});
        pm.expect(false).not.to.have.jsonSchema(false);
    "##,
    );
}

#[test]
fn legacy_entry_points_preserve_limits_and_error_handling() {
    for script in [
        "for(let i = 0; i < 101; i++) tests['test' + i] = true",
        "pm.request.body.update({mode:'formdata',formdata:[]})",
        "postman.setEnvironmentVariable('x',1); throw new Error('discard edits')",
        "postman.setNextRequest({})",
    ] {
        assert!(execute(json!({"phase":"prerequest","request":{},"script":script})).is_err());
    }
}
