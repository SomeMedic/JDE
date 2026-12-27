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
    session_with_permissions(vec![Permission::ReadProject], handler, driver);
}

fn session_with_permissions<H>(
    permissions: Vec<Permission>,
    handler: H,
    driver: impl FnOnce(&mut BufReader<UnixStream>),
) where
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
    write_frame(
        host.get_mut(),
        &HostFrame::Hello {
            protocol: PROTOCOL,
            permissions,
        },
    )
    .unwrap();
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
fn workspace_json_roundtrips_multibyte_fragments_beyond_a_protocol_frame() {
    session(
        |ctx, _| {
            let value = json!({"title":"🚀\"\\".repeat(180_000)});
            assert_eq!(ctx.workspace_save(8, value.clone())?, 9);
            assert_eq!(
                ctx.workspace_load()?,
                json!({"name":"Atlas", "revision":9, "value":value})
            );
            Ok(Value::Null)
        },
        |host| {
            let mut written = String::new();
            loop {
                let ModuleFrame::Call {
                    id,
                    request:
                        Request::WorkspaceSave {
                            revision: 8,
                            offset,
                            chunk,
                            last,
                        },
                } = read_frame(host).unwrap()
                else {
                    panic!("expected workspace save")
                };
                assert_eq!(offset, written.len());
                assert!(!chunk.is_empty() && chunk.len() <= crate::WORKSPACE_CHUNK);
                written.push_str(&chunk);
                write_frame(
                    host.get_mut(),
                    &HostFrame::Reply {
                        id,
                        result: Ok(if last { json!(9) } else { Value::Null }),
                    },
                )
                .unwrap();
                if last {
                    break;
                }
            }
            assert!(written.len() > crate::MAX_FRAME);
            let mut offset = 0;
            while offset < written.len() {
                let ModuleFrame::Call {
                    id,
                    request: Request::WorkspaceLoad { offset: actual },
                } = read_frame(host).unwrap()
                else {
                    panic!("expected workspace load")
                };
                assert_eq!(offset, actual);
                let end = written.floor_char_boundary(offset + crate::WORKSPACE_CHUNK);
                write_frame(
                    host.get_mut(),
                    &HostFrame::Reply {
                        id,
                        result: Ok(json!({
                            "name":"Atlas","revision":9,"chunk":&written[offset..end],
                            "last":end==written.len()
                        })),
                    },
                )
                .unwrap();
                offset = end;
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

#[test]
fn workspace_client_rejects_a_mixed_revision_and_an_invalid_save_ack() {
    session(
        |ctx, _| {
            assert_eq!(ctx.workspace_load().unwrap_err(), "invalid_reply");
            assert_eq!(
                ctx.workspace_save(3, json!({})).unwrap_err(),
                "invalid_reply"
            );
            Ok(Value::Null)
        },
        |host| {
            for reply in [
                json!({"name":"Atlas","revision":2,"chunk":"[","last":false}),
                json!({"name":"Atlas","revision":3,"chunk":"]","last":true}),
                json!(5),
            ] {
                let ModuleFrame::Call { id, .. } = read_frame(host).unwrap() else {
                    panic!("expected workspace call")
                };
                write_frame(
                    host.get_mut(),
                    &HostFrame::Reply {
                        id,
                        result: Ok(reply),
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

#[test]
fn connected_git_job_transmits_only_account_name_origin_and_typed_arguments() {
    session_with_permissions(
        vec![
            Permission::Interactive,
            Permission::Git,
            Permission::Network,
            Permission::Connections,
        ],
        |ctx, _| {
            let _messages =
                ctx.open_view("<!DOCTYPE html><html><head><!--CSP--></head><body></body></html>")?;
            assert_eq!(
                ctx.connected_git_start(
                    "github",
                    "https://api.github.com",
                    "fetch",
                    json!({"repo":".","remote":"origin"})
                )?,
                9
            );
            assert_eq!(
                ctx.job_poll(9)?,
                json!({"state":"done","error":"permission_denied"})
            );
            // A chosen connection error is returned as-is; no system Git fallback.
            Ok(Value::Null)
        },
        |host| {
            for id in 1..=3 {
                let ModuleFrame::Call {
                    id: actual,
                    request,
                } = read_frame(host).unwrap()
                else {
                    panic!("expected call");
                };
                assert_eq!(actual, id);
                let reply = match request {
                    Request::OpenView { .. } if id == 1 => Value::Null,
                    Request::StartJob { request } if id == 2 => {
                        assert!(
                            matches!(*request, Request::ConnectedGit { connection, origin, operation, args }
                            if connection == "github" && origin == "https://api.github.com" && operation == "fetch" && args == json!({"repo":".","remote":"origin"}))
                        );
                        json!({"job":9})
                    }
                    Request::PollJob { job: 9 } if id == 3 => {
                        json!({"state":"done","error":"permission_denied"})
                    }
                    _ => panic!("unexpected call or ambient fallback"),
                };
                write_frame(
                    host.get_mut(),
                    &HostFrame::Reply {
                        id,
                        result: Ok(reply),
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
fn interactive_git_jobs_preserve_input_delivery_and_message_replies() {
    session_with_permissions(
        vec![Permission::Git, Permission::Interactive],
        |ctx, _| {
            let events =
                ctx.open_view("<!DOCTYPE html><html><head><!--CSP--></head><body></body></html>")?;
            let job = ctx.git_start("fetch", json!({"repo":"."}))?;
            assert_eq!(job, 7);
            ctx.post_message(json!({"kind":"progress","busy":true}))?;
            assert_eq!(ctx.git_poll(job)?["state"], "running");
            assert_eq!(
                events.recv_timeout(Duration::from_secs(2)).unwrap()["action"],
                "cancel"
            );
            assert_eq!(ctx.git_cancel(job)?["state"], "running");
            let complete = ctx.git_poll(job)?;
            assert_eq!(complete["state"], "done");
            assert_eq!(complete["error"], "cancelled");
            Ok(Value::Null)
        },
        |host| {
            for id in 1..=6 {
                let ModuleFrame::Call { id: seen, request } = read_frame(host).unwrap() else {
                    panic!("expected call");
                };
                assert_eq!(seen, id);
                let result = match request {
                    Request::OpenView { .. } if id == 1 => Value::Null,
                    Request::StartJob { request } if id == 2 => {
                        assert!(
                            matches!(*request, Request::Git { operation, args } if operation=="fetch" && args["repo"]==".")
                        );
                        json!({"job":7})
                    }
                    Request::PostMessage { message } if id == 3 => {
                        assert_eq!(message["busy"], true);
                        Value::Null
                    }
                    Request::PollJob { job: 7 } if id == 4 => {
                        write_frame(
                            host.get_mut(),
                            &HostFrame::Input {
                                message: json!({"action":"cancel"}),
                            },
                        )
                        .unwrap();
                        json!({"state":"running"})
                    }
                    Request::CancelJob { job: 7 } if id == 5 => json!({"state":"running"}),
                    Request::PollJob { job: 7 } if id == 6 => {
                        json!({"state":"done","error":"cancelled"})
                    }
                    _ => panic!("unexpected job request"),
                };
                write_frame(
                    host.get_mut(),
                    &HostFrame::Reply {
                        id,
                        result: Ok(result),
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

#[test]
fn job_helpers_reject_nesting_tools_invalid_operations_and_zero_ids_locally() {
    session(
        |ctx, _| {
            assert_eq!(ctx.git("--help", json!({})).unwrap_err(), "invalid_request");
            assert_eq!(
                ctx.git_start("status", Value::Null).unwrap_err(),
                "invalid_request"
            );
            assert_eq!(
                ctx.job_start(Request::StartJob {
                    request: Box::new(Request::PollJob { job: 1 })
                })
                .unwrap_err(),
                "invalid_job_request"
            );
            assert_eq!(
                ctx.job_start(Request::Run {
                    program: "git".into(),
                    args: vec![]
                })
                .unwrap_err(),
                "invalid_job_request"
            );
            assert_eq!(ctx.job_poll(0).unwrap_err(), "invalid_request");
            assert_eq!(ctx.job_cancel(0).unwrap_err(), "invalid_request");
            assert_eq!(
                ctx.git_start("status", json!({})).unwrap_err(),
                "view_unavailable"
            );
            assert_eq!(ctx.job_poll(1).unwrap_err(), "view_unavailable");
            assert_eq!(ctx.job_cancel(1).unwrap_err(), "view_unavailable");
            Ok(json!("rejected"))
        },
        |host| {
            assert!(
                matches!(read_frame(host).unwrap(), ModuleFrame::Done {result:Ok(v)} if v=="rejected")
            )
        },
    );
}

#[test]
fn asynchronous_https_helpers_keep_credentials_as_named_connections() {
    session_with_permissions(
        vec![
            Permission::Network,
            Permission::Connections,
            Permission::Interactive,
        ],
        |ctx, _| {
            let _events =
                ctx.open_view("<!DOCTYPE html><html><head><!--CSP--></head><body></body></html>")?;
            assert_eq!(
                ctx.http_start("https://api.github.com/user", "GET", "", None)?,
                4
            );
            assert_eq!(ctx.job_poll(4)?["state"], "done");
            let id = ctx.connected_http_start(
                "https://api.github.com/user",
                "GET",
                "",
                json!({"Accept":"application/vnd.github+json"}),
                "github",
            )?;
            assert_eq!(id, 5);
            assert_eq!(ctx.job_poll(id)?["result"]["status"], 200);
            Ok(Value::Null)
        },
        |host| {
            for id in 1..=5 {
                let ModuleFrame::Call { id: seen, request } = read_frame(host).unwrap() else {
                    panic!("expected call");
                };
                assert_eq!(seen, id);
                let result = match request {
                    Request::OpenView { .. } if id == 1 => Value::Null,
                    Request::StartJob { request } if id == 2 => {
                        assert!(matches!(
                            *request,
                            Request::Http {
                                connection: None,
                                ..
                            }
                        ));
                        json!({"job":4})
                    }
                    Request::PollJob { job: 4 } if id == 3 => {
                        json!({"state":"done","result":{"status":200,"body":"{}"}})
                    }
                    Request::StartJob { request } if id == 4 => {
                        assert!(
                            matches!(*request, Request::ConnectedHttp { connection, headers, .. } if connection=="github" && headers["Accept"]=="application/vnd.github+json")
                        );
                        json!({"job":5})
                    }
                    Request::PollJob { job: 5 } if id == 5 => {
                        json!({"state":"done","result":{"status":200,"body":"{}"}})
                    }
                    _ => panic!("unexpected HTTPS job request"),
                };
                write_frame(
                    host.get_mut(),
                    &HostFrame::Reply {
                        id,
                        result: Ok(result),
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

#[test]
fn invalid_host_job_identifier_is_not_accepted() {
    session_with_permissions(
        vec![Permission::Git, Permission::Interactive],
        |ctx, _| {
            let _events =
                ctx.open_view("<!DOCTYPE html><html><head><!--CSP--></head><body></body></html>")?;
            assert_eq!(
                ctx.git_start("status", json!({})).unwrap_err(),
                "invalid_reply"
            );
            Ok(Value::Null)
        },
        |host| {
            assert!(matches!(
                read_frame(host).unwrap(),
                ModuleFrame::Call {
                    id: 1,
                    request: Request::OpenView { .. }
                }
            ));
            write_frame(
                host.get_mut(),
                &HostFrame::Reply {
                    id: 1,
                    result: Ok(Value::Null),
                },
            )
            .unwrap();
            assert!(matches!(
                read_frame(host).unwrap(),
                ModuleFrame::Call {
                    id: 2,
                    request: Request::StartJob { .. }
                }
            ));
            write_frame(
                host.get_mut(),
                &HostFrame::Reply {
                    id: 2,
                    result: Ok(json!({"job":0})),
                },
            )
            .unwrap();
            assert!(matches!(
                read_frame(host).unwrap(),
                ModuleFrame::Done {
                    result: Ok(Value::Null)
                }
            ));
        },
    );
}

#[test]
fn every_current_permission_including_git_negotiates_once() {
    session_with_permissions(
        vec![
            Permission::ReadProject,
            Permission::WriteProject,
            Permission::Network,
            Permission::RunProcess,
            Permission::Connections,
            Permission::InvokeModule,
            Permission::Interactive,
            Permission::Outbound,
            Permission::LoopbackListener,
            Permission::Git,
        ],
        |ctx, _| {
            assert!(ctx.allows(Permission::Git));
            Ok(Value::Null)
        },
        |host| {
            assert!(matches!(
                read_frame(host).unwrap(),
                ModuleFrame::Done {
                    result: Ok(Value::Null)
                }
            ))
        },
    );
}

#[test]
fn local_files_and_secret_helpers_use_separate_typed_requests() {
    session_with_permissions(
        vec![Permission::LocalFiles, Permission::Secrets],
        |ctx, _| {
            assert!(ctx.allows(Permission::LocalFiles) && ctx.allows(Permission::Secrets));
            assert_eq!(
                ctx.file_grants()?,
                json!([{"key":"local","path":"/selected.sqlite","kind":"sqlite_read"}])
            );
            assert_eq!(ctx.read_granted_file("tls")?, "synthetic certificate");
            assert_eq!(ctx.secret_get("connection.one")?, None);
            ctx.secret_store("connection.one", "synthetic secret")?;
            assert_eq!(
                ctx.secret_get("connection.one")?,
                Some("synthetic secret".into())
            );
            ctx.secret_delete("connection.one")?;
            Ok(Value::Null)
        },
        |host| {
            for id in 1..=6 {
                let ModuleFrame::Call {
                    id: actual,
                    request,
                } = read_frame(host).unwrap()
                else {
                    panic!("expected a typed call")
                };
                assert_eq!(actual, id);
                let value = match (id, request) {
                    (1, Request::ListFileGrants) => {
                        json!([{"key":"local","path":"/selected.sqlite","kind":"sqlite_read"}])
                    }
                    (2, Request::ReadGrantedFile { key }) => {
                        assert_eq!(key, "tls");
                        json!("synthetic certificate")
                    }
                    (3, Request::SecretGet { key }) => {
                        assert_eq!(key, "connection.one");
                        Value::Null
                    }
                    (4, Request::SecretStore { key, value }) => {
                        assert_eq!(key, "connection.one");
                        assert_eq!(value, "synthetic secret");
                        Value::Null
                    }
                    (5, Request::SecretGet { key }) => {
                        assert_eq!(key, "connection.one");
                        json!("synthetic secret")
                    }
                    (6, Request::SecretDelete { key }) => {
                        assert_eq!(key, "connection.one");
                        Value::Null
                    }
                    _ => panic!("unexpected call"),
                };
                write_frame(
                    host.get_mut(),
                    &HostFrame::Reply {
                        id,
                        result: Ok(value),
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
