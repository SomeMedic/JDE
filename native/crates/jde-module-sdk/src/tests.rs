use super::*;
use std::io::{Cursor, ErrorKind};

fn manifest() -> Value {
    let title = json!({"en":"Count lines", "ru":"Число строк"});
    json!({
        "id":"jde.demo", "version":"1.0.0-beta.2", "protocol":PROTOCOL,
        "os":"macos", "arch":"aarch64",
        "name":title, "description":title,
        "commands":[{"id":"count", "title":title, "shortcut":"cmd+alt+u"}],
        "settings":[{"id":"blank", "title":title, "default":false}]
    })
}

#[test]
fn bilingual_manifest_defaults_and_permissions_are_stable() {
    let item: Manifest = serde_json::from_value(manifest()).unwrap();
    item.validate().unwrap();
    assert_eq!(item.commands[0].surface, Surface::Message);
    assert_eq!(item.name.get(false), "Count lines");
    assert_eq!(item.name.get(true), "Число строк");
    assert_eq!(item.jde, "*");
    assert!(item.permissions.is_empty() && item.requires.is_empty());
    use Permission::*;
    for permission in [
        ReadProject,
        ReadDocuments,
        WriteProject,
        ProjectUpload,
        ProjectDownload,
        Network,
        RunProcess,
        Connections,
        InvokeModule,
        Outbound,
        Interactive,
        LoopbackListener,
        Git,
        LocalFiles,
        Secrets,
    ] {
        assert_eq!(json!(permission), permission.id());
    }
}

#[test]
fn git_permission_round_trips_with_every_existing_capability() {
    let mut value = manifest();
    value["permissions"] = json!([
        "read_project",
        "write_project",
        "network",
        "run_process",
        "connections",
        "invoke_module",
        "outbound",
        "interactive",
        "loopback_listener",
        "git"
    ]);
    let parsed: Manifest = serde_json::from_value(value.clone()).unwrap();
    parsed.validate().unwrap();
    assert_eq!(parsed.permissions.len(), 10);
    assert_eq!(
        serde_json::to_value(&parsed).unwrap()["permissions"],
        value["permissions"]
    );
    value["permissions"]
        .as_array_mut()
        .unwrap()
        .push(json!("git"));
    assert!(
        serde_json::from_value::<Manifest>(value)
            .unwrap()
            .validate()
            .is_err()
    );
}

#[test]
fn identifiers_are_single_components() {
    assert!(valid_id("one-2.three_four"));
    assert!(valid_id(&"a".repeat(80)));
    for id in [
        "",
        ".",
        "..",
        ".profile",
        "a..b",
        "id.",
        "../file",
        "x/y",
        "x\\y",
        "MixedCase",
        "а",
        "a\0",
        &"a".repeat(81),
    ] {
        assert!(!valid_id(id), "accepted {id:?}");
    }
}

#[test]
fn malformed_declarations_never_reach_the_ui() {
    for (field, invalid) in [
        ("/commands", json!([])),
        ("/commands/0/id", json!("/")),
        ("/commands/0/shortcut", json!("a")),
        ("/commands/0/shortcut", json!("cmd+shift+a ctrl+b")),
        ("/commands/0/shortcut", json!("cmd+cmd+a")),
        ("/commands/0/shortcut", json!("shift+u")),
        ("/commands/0/title/ru", json!(" ")),
        ("/description/en", json!("\u{202e}foo")),
        ("/settings/0/default", json!(null)),
        ("/settings/0/default", json!([])),
        ("/settings/0/default", json!("x".repeat(4097))),
        ("/version", json!("latest")),
        ("/protocol", json!(0)),
    ] {
        let mut data = manifest();
        *data.pointer_mut(field).unwrap() = invalid;
        let item: Manifest = serde_json::from_value(data).unwrap();
        assert!(item.validate().is_err(), "accepted invalid {field}");
    }
    for key in ["commands", "settings"] {
        let mut data = manifest();
        let dup = data[key][0].clone();
        data[key].as_array_mut().unwrap().push(dup);
        assert!(
            serde_json::from_value::<Manifest>(data)
                .unwrap()
                .validate()
                .is_err()
        );
    }
    let mut data = manifest();
    data["permissions"] = json!(["network", "network"]);
    assert!(
        serde_json::from_value::<Manifest>(data.clone())
            .unwrap()
            .validate()
            .is_err()
    );
    data["permissions"] = json!(["root"]);
    assert!(serde_json::from_value::<Manifest>(data.clone()).is_err());
    data["permissions"] = json!([]);
    data["jde"] = json!("latest");
    assert!(
        serde_json::from_value::<Manifest>(data.clone())
            .unwrap()
            .validate()
            .is_err()
    );
    data["unknown"] = json!(true);
    assert!(serde_json::from_value::<Manifest>(data).is_err());
}

#[test]
fn framing_roundtrips_nested_results_and_keeps_each_json_on_one_line() {
    let mut bytes = vec![];
    let frames = [
        ModuleFrame::Ready { protocol: PROTOCOL },
        ModuleFrame::Progress {
            percent: 40,
            message: "Working".into(),
        },
        ModuleFrame::Call {
            id: 8,
            request: Request::Invoke {
                module: "jde.demo".into(),
                command: "count".into(),
                args: json!({"text":"one\ntwo\nthree\n","number":u64::MAX}),
            },
        },
        ModuleFrame::Call {
            id: 9,
            request: Request::ProjectIo {
                op: "write".into(),
                args: json!({"path":"example.bin", "offset":0, "data":"AA==", "last":true}),
            },
        },
        ModuleFrame::Done {
            result: Err("cancelled".into()),
        },
    ];
    for f in &frames {
        write_frame(&mut bytes, f).unwrap();
    }
    assert_eq!(bytes.iter().filter(|&&b| b == b'\n').count(), frames.len());
    let mut input = Cursor::new(bytes);
    for f in &frames {
        assert!(read_frame::<_, ModuleFrame>(&mut input).unwrap() == *f);
    }
    assert_eq!(
        read_frame::<_, Value>(&mut input).unwrap_err().kind(),
        ErrorKind::UnexpectedEof
    );
}

#[test]
fn malformed_frames_reject_unknown_fields_and_hide_raw_values() {
    for line in [
        "{\"type\":\"hello\",\"protocol\":1,\"permissions\":[],\"private\":42}\n",
        "{\"type\":\"reply\",\"id\":1,\"id\":2,\"result\":{\"Ok\":\"private\"}}\n",
        "{\"type\":\"private\"}\n",
        "private\n",
        "private",
        "",
    ] {
        let error = read_frame::<_, HostFrame>(&mut line.as_bytes())
            .err()
            .unwrap();
        assert!(!error.to_string().contains("private"));
    }
}

#[test]
fn frame_limits_are_symmetric_and_leave_output_untouched_on_error() {
    let largest = "x".repeat(MAX_FRAME - 2);
    let mut bytes = vec![];
    write_frame(&mut bytes, &largest).unwrap();
    assert_eq!(bytes.len(), MAX_FRAME + 1);
    assert_eq!(
        read_frame::<_, String>(&mut bytes.as_slice()).unwrap(),
        largest
    );
    assert_eq!(
        write_frame(&mut bytes, &"x".repeat(MAX_FRAME - 1))
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidData
    );
    assert_eq!(bytes.len(), MAX_FRAME + 1);
    let mut input = Cursor::new(vec![b'x'; MAX_FRAME + 50]);
    assert_eq!(
        read_frame::<_, Value>(&mut input).unwrap_err().kind(),
        ErrorKind::InvalidData
    );
    assert_eq!(input.position(), MAX_FRAME as u64 + 1);
}

#[test]
fn prompts_limit_plain_text_in_bytes_and_disallow_ambiguous_choices() {
    assert!(valid_prompt(&"я".repeat(120), &[]));
    let mut choices: Vec<_> = (0..100).map(|id| id.to_string()).collect();
    assert!(valid_prompt("Choose", &choices));
    choices.push("101".into());
    assert!(!valid_prompt("Choose", &choices));
    assert!(!valid_prompt("Choose", &["x".into(), "x".into()]));
    for bad in [
        "",
        "  ",
        "\t",
        "hidden\u{200f}",
        "doc\u{202e}",
        "text\u{2069}",
        &"a".repeat(241),
        &"я".repeat(121),
    ] {
        assert!(!valid_prompt(bad, &[]));
        assert!(!valid_prompt("Choose", &[bad.to_owned()]));
    }
}
