//! Exercise the real protocol over a pair of connected streams with bounded waits.
use super::*;
use crate::json;
use std::{os::unix::net::UnixStream, time::Duration};

fn hello() -> HostFrame {
    HostFrame::Hello {
        protocol: PROTOCOL,
        permissions: vec![Permission::ReadProject],
    }
}

fn invoke() -> HostFrame {
    HostFrame::Invoke {
        command: "count".into(),
        args: json!("notes.txt"),
        settings: json!({"blank":false}),
        locale: "ru".into(),
    }
}

fn session<H>(handler: H, driver: impl FnOnce(&mut BufReader<UnixStream>))
where
    H: FnOnce(&mut Context<'_>, Invocation) -> Result<Value, String> + Send + 'static,
{
    let (a, b) = UnixStream::pair().unwrap();
    for stream in [&a, &b] {
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        stream
            .set_write_timeout(Some(Duration::from_secs(3)))
            .unwrap();
    }
    let run = thread::spawn(move || {
        let input = BufReader::new(a.try_clone().unwrap());
        serve_io(input, &mut &a, handler).unwrap();
    });
    let mut host = BufReader::new(b);
    write_frame(host.get_mut(), &hello()).unwrap();
    assert!(matches!(
        read_frame(&mut host).unwrap(),
        ModuleFrame::Ready { protocol: PROTOCOL }
    ));
    write_frame(host.get_mut(), &invoke()).unwrap();
    driver(&mut host);
    drop(host);
    run.join().unwrap();
}

#[test]
fn command_progress_and_host_services_share_one_connection() {
    session(
        |ctx, cmd| {
            assert_eq!(cmd.command, "count");
            assert!(cmd.is_russian());
            assert!(!cmd.setting::<bool>("blank")?);
            assert!(cmd.setting::<String>("blank").is_err());
            assert!(ctx.allows(Permission::ReadProject));
            assert!(!ctx.allows(Permission::WriteProject));
            assert!(ctx.progress(101, "oops").is_err());
            ctx.progress(25, "Loading")?;
            let file = ctx.read(cmd.args.as_str().unwrap())?;
            assert_eq!(file.sha256, "old");
            let count = json!(file.text.lines().count());
            ctx.store("count", count.clone())?;
            assert_eq!(ctx.load("count")?, count);
            if ctx.available("jde.show", "print")? {
                return ctx.invoke("jde.show", "print", count);
            }
            Ok(count)
        },
        |host| {
            assert!(matches!(
                read_frame(host).unwrap(),
                ModuleFrame::Progress { percent: 25, .. }
            ));
            let replies = [
                json!({"text":"first\nsecond","sha256":"old"}),
                Value::Null,
                json!(2),
                json!(false),
            ];
            for (index, reply) in replies.into_iter().enumerate() {
                let ModuleFrame::Call { id, request } = read_frame(host).unwrap() else {
                    panic!("expected request")
                };
                assert_eq!(id, index as u64 + 1);
                assert!(match request {
                    Request::Read { path } => id == 1 && path == "notes.txt",
                    Request::Store { key, value } => id == 2 && key == "count" && value == 2,
                    Request::Load { key } => id == 3 && key == "count",
                    Request::Available { module, command } =>
                        id == 4 && module == "jde.show" && command == "print",
                    _ => false,
                });
                write_frame(
                    host.get_mut(),
                    &HostFrame::Reply {
                        id,
                        result: Ok(reply),
                    },
                )
                .unwrap();
            }
            assert!(
                matches!(read_frame(host).unwrap(),ModuleFrame::Done { result: Ok(v) } if v==2)
            );
        },
    );
}

#[test]
fn cancellation_interrupts_an_outstanding_host_call() {
    session(
        |ctx, _| ctx.load("item"),
        |host| {
            assert!(matches!(
                read_frame(host).unwrap(),
                ModuleFrame::Call { id: 1, .. }
            ));
            write_frame(host.get_mut(), &HostFrame::Cancel).unwrap();
            assert!(
                matches!(read_frame(host).unwrap(), ModuleFrame::Done{result: Err(code)} if code=="cancelled")
            );
        },
    );
}

#[test]
fn cancellation_is_observable_during_computation() {
    session(
        |ctx, _| {
            let start = std::time::Instant::now();
            while start.elapsed() < Duration::from_secs(2) {
                ctx.check_cancelled()?;
                thread::sleep(Duration::from_millis(1));
            }
            Ok(Value::Null)
        },
        |host| {
            write_frame(host.get_mut(), &HostFrame::Cancel).unwrap();
            assert!(
                matches!(read_frame(host).unwrap(), ModuleFrame::Done{result: Err(code)} if code=="cancelled")
            );
        },
    );
}

#[test]
fn a_mismatched_reply_stops_further_calls() {
    session(
        |ctx, _| {
            let reply = ctx.load("item");
            assert_eq!(ctx.load("another").unwrap_err(), "cancelled");
            reply
        },
        |host| {
            assert!(matches!(
                read_frame(host).unwrap(),
                ModuleFrame::Call { id: 1, .. }
            ));
            write_frame(
                host.get_mut(),
                &HostFrame::Reply {
                    id: 2,
                    result: Ok(Value::Null),
                },
            )
            .unwrap();
            assert!(
                matches!(read_frame(host).unwrap(), ModuleFrame::Done{result: Err(code)} if code=="invalid_reply")
            );
        },
    );
}

#[test]
fn invalid_negotiation_cannot_enter_the_handler() {
    for frames in [
        vec![invoke()],
        vec![HostFrame::Hello {
            protocol: PROTOCOL + 1,
            permissions: vec![],
        }],
        vec![HostFrame::Hello {
            protocol: PROTOCOL,
            permissions: vec![Permission::ReadProject; 2],
        }],
        vec![hello(), hello()],
    ] {
        let mut bytes = vec![];
        for frame in frames {
            write_frame(&mut bytes, &frame).unwrap();
        }
        let run = serve_io(io::Cursor::new(bytes), &mut Vec::new(), |_, _| {
            panic!("called handler")
        });
        assert_eq!(run.unwrap_err().kind(), io::ErrorKind::InvalidData);
    }
}

#[test]
fn typed_replies_distinguish_denial_conflict_and_invalid_payloads() {
    session(
        |ctx, _| {
            let hash = ctx.write("new.txt", "hello", None)?;
            assert_eq!(
                ctx.write("new.txt", "hi", Some(hash)).unwrap_err(),
                "conflict"
            );
            let reply = ctx.http("https://example.org", "GET", "", Some("live".into()))?;
            assert_eq!(reply.status, 204);
            assert!(reply.body.is_empty());
            let output = ctx.run("version", vec!["-V".into()])?;
            assert_eq!(output.code, 0);
            assert_eq!(output.stdout, "1.0");
            assert!(output.stderr.is_empty());
            assert_eq!(ctx.read("denied").err().unwrap(), "permission_denied");
            assert_eq!(ctx.read("invalid").err().unwrap(), "invalid_reply");
            ctx.invoke("jde.other", "show", json!({"page":2}))
        },
        |host| {
            let results = [
                Ok(json!({"sha256":"saved"})),
                Err("conflict".to_string()),
                Ok(json!({"status":204,"body":""})),
                Ok(json!({"code":0,"stdout":"1.0","stderr":""})),
                Err("permission_denied".to_string()),
                Ok(json!({"text":"incomplete"})),
                Ok(json!("done")),
            ];
            for result in results {
                let ModuleFrame::Call { id, request } = read_frame(host).unwrap() else {
                    panic!("expected request")
                };
                assert!(match request {
                    Request::Write { expected: None, .. } => id == 1,
                    Request::Write {
                        expected: Some(s), ..
                    } => s == "saved",
                    Request::Http { connection, .. } => connection.as_deref() == Some("live"),
                    Request::Run { program, args } => program == "version" && args == ["-V"],
                    Request::Read { .. } => matches!(id, 5 | 6),
                    Request::Invoke { command, args, .. } =>
                        command == "show" && args == json!({"page":2}),
                    _ => false,
                });
                write_frame(host.get_mut(), &HostFrame::Reply { id, result }).unwrap();
            }
            assert!(
                matches!(read_frame(host).unwrap(), ModuleFrame::Done{ result: Ok(v) } if v=="done")
            );
        },
    );
}

#[test]
fn prompts_preserve_choices_and_reject_invalid_answers() {
    session(
        |ctx, _| {
            assert!(ctx.choose("Choose", vec![]).is_err());
            assert!(ctx.prompt(" ").is_err());
            assert!(ctx.choose("Choose", vec!["x".into(), "x".into()]).is_err());
            let ask = |ctx: &mut Context<'_>| ctx.choose("Mode", vec!["One".into(), "Два".into()]);
            assert_eq!(ctx.prompt("Name")?, None);
            assert_eq!(ctx.prompt("Name")?, Some("я".repeat(2048)));
            assert_eq!(ctx.prompt("Name").unwrap_err(), "invalid_reply");
            assert_eq!(ask(ctx)?, Some("Два".into()));
            assert_eq!(ask(ctx)?, None);
            assert_eq!(ask(ctx).unwrap_err(), "invalid_reply");
            assert_eq!(ask(ctx).unwrap_err(), "invalid_reply");
            Ok(Value::Null)
        },
        |host| {
            for (index, answer) in [
                Value::Null,
                json!("я".repeat(2048)),
                json!("a".repeat(4097)),
                json!("Два"),
                Value::Null,
                json!("unknown"),
                json!(1),
            ]
            .into_iter()
            .enumerate()
            {
                let ModuleFrame::Call {
                    id,
                    request: Request::Prompt { label, items },
                } = read_frame(host).unwrap()
                else {
                    panic!("expected prompt")
                };
                assert_eq!(id, index as u64 + 1);
                if index < 3 {
                    assert_eq!(label, "Name");
                    assert!(items.is_empty());
                } else {
                    assert_eq!(label, "Mode");
                    assert_eq!(items, ["One", "Два"]);
                }
                write_frame(
                    host.get_mut(),
                    &HostFrame::Reply {
                        id,
                        result: Ok(answer),
                    },
                )
                .unwrap();
            }
            assert!(matches!(
                read_frame(host).unwrap(),
                ModuleFrame::Done {
                    result: Ok(Value::Null)
                }
            ));
        },
    );
}
