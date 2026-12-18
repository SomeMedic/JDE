use orbit_scripts::execute;
use serde_json::{Value, json};

fn post(script: &str) -> Result<Value, String> {
    execute(
        json!({"phase":"test","script":script,"request":{},"response":{
            "status":200,"body":r#"{"items":[{"name":"Sample"}]}"#
        }}),
    )
}

#[test]
fn post_response_visualizers_distinguish_unchanged_set_and_clear() {
    assert!(post("").unwrap().get("visualizer").is_none());
    let output = post(
        r#"
        const value = pm.response.json();
        pm.visualizer.set("<p>{{items.0.name}}</p>", value);
        value.items[0].name = "changed";
    "#,
    )
    .unwrap();
    assert_eq!(
        output["visualizer"],
        json!({"template":"<p>{{items.0.name}}</p>","data":{"items":[{"name":"Sample"}]}})
    );
    let clear = post("pm.visualizer.set('old'); pm.visualizer.clear()").unwrap();
    assert_eq!(clear.get("visualizer"), Some(&Value::Null));
    assert_eq!(
        post("pm.visualizer.clear(); pm.visualizer.set('new')").unwrap()["visualizer"],
        json!({"template":"new","data":{}})
    );
    assert_eq!(
        post("pm.visualizer.set('list',[1, 2],{})").unwrap()["visualizer"]["data"],
        json!([1, 2])
    );
}

#[test]
fn visualizer_is_unavailable_before_dispatch_and_rejects_malformed_results() {
    let output = execute(json!({"phase":"prerequest","request":{},"script":"pm.expect(pm.visualizer).to.be.undefined"})).unwrap();
    assert!(output.get("visualizer").is_none());
    for script in [
        "pm.visualizer.set(42)",
        "pm.visualizer.set('x',false)",
        "pm.visualizer.set('x',{},{noEscape:true})",
        "pm.visualizer.set('x',{toJSON:()=>false})",
        "const data={}; data.item=data; pm.visualizer.set('x', data)",
    ] {
        assert!(post(script).is_err(), "{script}");
    }
}

#[test]
fn visualizer_limits_count_utf8_and_serialized_json_bytes() {
    assert!(post("pm.visualizer.set('🪐'.repeat(8192))").is_ok());
    assert!(post("pm.visualizer.set('🪐'.repeat(8192)+'x')").is_err());
    let size = json!({"template":"t","data":{"x":""}}).to_string().len();
    let script = |n: usize| format!("pm.visualizer.set('t',{{x:'a'.repeat({n})}})");
    assert!(post(&script(256 * 1024 - size)).is_ok());
    assert!(post(&script(256 * 1024 - size + 1)).is_err());
    assert!(post(r#"pm.visualizer.set("x",{line:"\n".repeat(132000)})"#).is_err());
}
