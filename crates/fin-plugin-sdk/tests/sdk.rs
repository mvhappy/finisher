//! The SDK over in-memory pipes against a fake host (`support`): the envelope's plugin rules
//! (plan 8B Decision 21), cancel, the paged host calls and the error mapping.

mod support;

use std::thread::JoinHandle;
use std::time::Duration;

use fin_core::model::new_project;
use fin_core::{Item, ItemBody, Rational};
use fin_jobs::plugin_wire;
use fin_jobs::worker::Channel;
use fin_jobs::{HostMsg, JobError, KindVersion, Retry, Role, WorkerMsg};
use fin_plugin_api::features::TX_FLOOR;
use fin_plugin_sdk::command::{error_from_job, error_to_job};
use fin_plugin_sdk::prelude::*;
use fin_plugin_sdk::runtime::{self, warm_from_args};
use support::*;

#[derive(Default)]
struct TestPlugin {
    served: u32,
}

impl Plugin for TestPlugin {
    fn command(&mut self, host: &Host, call: CommandCall) -> Result<CommandOut, PluginError> {
        self.served += 1;
        let value = match call.name.as_str() {
            "echo" => json!({ "args": call.args, "served": self.served, "rev": call.rev }),
            "context" => json!({
                "locale": host.context().locale,
                "plugin": host.context().plugin.id.to_string(),
            }),
            "features" => json!({
                "log": host.has_feature("call:log"),
                "frames": host.has_feature("call:media.frames"),
            }),
            "snapshot" => {
                let p = host.snapshot()?.into_project()?;
                json!({ "name": p.name, "items": p.timelines[0].tracks[0].items.len() })
            }
            "view" => json!(host.view(Some(100))?),
            "fetch" => {
                let r = host.fetch(http_get("https://api.example.org/x"))?;
                json!({ "status": r.status, "len": r.body.len(), "type": r.header("content-type"), "text": r.text() })
            }
            "caught" => match host.view(None) {
                Ok(_) => json!("no error"),
                Err(e) => serde_json::to_value(e).unwrap(),
            },
            "wait-cancel" => {
                while !host.cancelled() {
                    std::thread::sleep(Duration::from_millis(2));
                }
                return Err(cancelled());
            }
            "cancel-then-call" => {
                while !host.cancelled() {
                    std::thread::sleep(Duration::from_millis(2));
                }
                host.view(None)?;
                json!("unreachable")
            }
            "fail" => {
                let mut e = PluginError::new("MY_CODE", "it broke").with("k", 1);
                e.fix = Some("try again".into());
                return Err(e);
            }
            "log" => {
                host.log(Level::Info, "hello");
                json!("logged")
            }
            "tx" => {
                let op: Op = serde_json::from_value(
                    json!({ "op": "item.delete", "item": "i1", "mode": "lift" }),
                )
                .unwrap();
                // Unstamped: the runtime stamps this build's model schema (PLUG-1).
                return Ok(CommandOut::Tx {
                    ops: vec![op],
                    schema_version: None,
                    min_schema_version: None,
                });
            }
            "panic" => panic!("boom"),
            "typed-args" => {
                #[derive(serde::Deserialize)]
                struct Need {
                    #[allow(dead_code)]
                    n: u32,
                }
                call.args::<Need>()?;
                json!("decoded")
            }
            "ignore-cancel" => {
                while !host.cancelled() {
                    std::thread::sleep(Duration::from_millis(2));
                }
                json!("done anyway")
            }
            "fetch-granted" => {
                let r = host.fetch_with(http_get("https://api.example.org/x"), Some("example"))?;
                json!(r.status)
            }
            "io-fail" => return Err(std::io::Error::other("disk full").into()),
            "failed" => return Err(PluginError::failed("the library broke")),
            "big-result" => json!("x".repeat(1 << 20)),
            "big-error" => {
                return Err(PluginError::new("MY_CODE", "m".repeat(2 << 20))
                    .with("blob", "b".repeat(2 << 20)));
            }
            _ => return Err(call.unknown()),
        };
        Ok(CommandOut::Data { value })
    }
}

/// A plugin with hook handlers (7F Task 9): `guard` and `audit` on `PreCommand`, `greet` on
/// `SessionStart`, dispatched by the manifest's handler name.
#[derive(Default)]
struct HookPlugin {
    seen: Vec<String>,
}

impl Plugin for HookPlugin {
    const HOOKS: bool = true;

    fn command(&mut self, _host: &Host, call: CommandCall) -> Result<CommandOut, PluginError> {
        match call.name.as_str() {
            "seen" => Ok(CommandOut::Data {
                value: json!(self.seen),
            }),
            _ => Err(call.unknown()),
        }
    }

    fn hook(&mut self, host: &Host, call: HookCall) -> Result<HookReply, PluginError> {
        self.seen.push(call.handler.clone());
        // The exported `HookRequest` is the plugin's request, which has no project folder (#439).
        let req: &fin_plugin_sdk::fin_plugin_api::protocol::PluginHookRequest = &call.request;
        match call.handler.as_str() {
            "guard" => Ok(match req.payload["command"].as_str() {
                Some("history.delete") => HookReply::Block {
                    reason: format!("no deletes in {}", req.project.as_ref().unwrap().id),
                },
                _ => HookReply::Allow {},
            }),
            "audit" => Ok(HookReply::Context {
                text: format!("{:?} v{} by {}", req.event, req.v, host.context().plugin.id),
            }),
            "greet" => Ok(HookReply::Context {
                text: format!("hello {}", req.session.as_ref().unwrap().id),
            }),
            "view" => Ok(HookReply::Context {
                text: host.view(None)?,
            }),
            "where" => Ok(HookReply::Context {
                text: serde_json::to_string(&req.project).unwrap(),
            }),
            _ => Err(call.unknown()),
        }
    }
}

fn start_hooks(warm: bool) -> (FakeHost, JoinHandle<i32>) {
    let (in_r, in_w) = std::io::pipe().unwrap();
    let (out_r, out_w) = std::io::pipe().unwrap();
    let chan = Channel {
        input: Box::new(in_r),
        output: Box::new(out_w),
        hard_exit: false,
        self_sandbox: None,
        pid: 7,
    };
    let run = std::thread::spawn(move || runtime::run_on::<HookPlugin>(chan, warm));
    (FakeHost::new(Box::new(in_w), Box::new(out_r)), run)
}

fn request(event: &str, payload: Value) -> Value {
    json!({
        "event": event, "v": 1,
        "session": { "id": "s1", "role": "editor", "mode": "plan", "harness": "builtin" },
        "project": { "id": "p1" },
        "payload": payload
    })
}

fn start(warm: bool) -> (FakeHost, JoinHandle<i32>) {
    let (in_r, in_w) = std::io::pipe().unwrap();
    let (out_r, out_w) = std::io::pipe().unwrap();
    let chan = Channel {
        input: Box::new(in_r),
        output: Box::new(out_w),
        hard_exit: false,
        self_sandbox: None,
        pid: 7,
    };
    let run = std::thread::spawn(move || runtime::run_on::<TestPlugin>(chan, warm));
    (FakeHost::new(Box::new(in_w), Box::new(out_r)), run)
}

fn result(m: WorkerMsg) -> Value {
    match m {
        WorkerMsg::Result { value, .. } => value,
        m => panic!("a result, got {m:?}"),
    }
}

fn error(m: WorkerMsg) -> JobError {
    match m {
        WorkerMsg::Error { error, .. } => error,
        m => panic!("an error, got {m:?}"),
    }
}

/// Runs one cold command answering calls with `answer`.
fn run_one(
    name: &str,
    rev: u64,
    answer: impl FnMut(&Call) -> Result<Value, JobError>,
) -> (WorkerMsg, Vec<Call>) {
    let (mut host, run) = start(false);
    host.hello();
    host.send(&command("j1", name, json!({}), rev));
    let out = host.serve(answer);
    assert_eq!(
        run.join().unwrap(),
        0,
        "a cold plugin exits 0 after its job"
    );
    out
}

#[test]
fn sdk_speaks_the_envelope() {
    // Cold: hello, one job, its result, exit 0.
    let (mut host, run) = start(false);
    let h = host.hello();
    assert_eq!(
        (h.v, h.minor, h.role, h.pid),
        (1, plugin_wire::PLUGIN_WIRE_MINOR, Role::Worker, 7)
    );
    // The plugin protocol's own version (arch D46), not the envelope's minor: an envelope
    // bump leaves a rebuilt plugin at "1.0".
    assert_eq!(
        h.plugin.as_ref().map(|p| p.protocol.as_str()),
        Some(plugin_wire::PLUGIN_PROTOCOL)
    );
    assert_eq!(
        fin_plugin_sdk::PROTOCOL_MINOR,
        plugin_wire::PLUGIN_PROTOCOL_MINOR
    );
    assert_eq!(h.family, "plugin");
    assert_eq!(h.kinds, [KindVersion::new("plugin.command", 1)]);
    assert!(!h.warm);
    assert_eq!(h.envelope, None, "a plugin sends no envelope id");
    host.send(&command("j1", "echo", json!({ "x": 1 }), 5));
    let v = result(host.recv());
    assert_eq!(
        v,
        json!({ "kind": "data", "value": { "args": { "x": 1 }, "served": 1, "rev": 5 } })
    );
    assert_eq!(run.join().unwrap(), 0);

    // Warm: `ready` after each job, one plugin value across jobs, `shutdown` exits 0.
    let (mut host, run) = start(true);
    assert!(host.hello().warm);
    for id in ["j1", "j2"] {
        host.send(&command(id, "echo", json!({}), 1));
        assert!(matches!(host.recv(), WorkerMsg::Result { job, .. } if job == id));
        assert_eq!(host.recv(), WorkerMsg::Ready {});
    }
    host.send(&command("j3", "echo", json!({}), 1));
    assert_eq!(result(host.recv())["value"]["served"], 3);
    assert_eq!(host.recv(), WorkerMsg::Ready {});
    host.send(&HostMsg::Shutdown {});
    assert_eq!(run.join().unwrap(), 0);
}

#[test]
fn warm_is_a_trailing_argument() {
    let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert!(warm_from_args(args(&["--warm"])));
    assert!(warm_from_args(args(&["x", "--warm"])));
    assert!(!warm_from_args(args(&["--warm", "x"])));
    assert!(!warm_from_args(args(&[])));
}

#[test]
fn unknown_host_message_type_is_not_fatal() {
    let (mut host, run) = start(true);
    host.hello();
    host.send_type("future.notice", json!({}));
    host.send_type("future.request", json!({ "id": 3, "payload": [1, 2] }));
    host.send(&command("j1", "echo", json!({}), 1));
    assert!(matches!(host.recv(), WorkerMsg::Result { .. }));
    assert_eq!(host.recv(), WorkerMsg::Ready {});
    host.send_type("future.notice", json!({}));
    host.send(&command("j2", "echo", json!({}), 1));
    assert!(matches!(host.recv(), WorkerMsg::Result { job, .. } if job == "j2"));
    assert_eq!(host.recv(), WorkerMsg::Ready {});
    host.close();
    assert_eq!(run.join().unwrap(), fin_jobs::EXIT_HOST_GONE);
}

#[test]
fn cancel_reaches_command() {
    let (mut host, run) = start(true);
    host.hello();
    host.send(&command("j1", "wait-cancel", json!({}), 1));
    std::thread::sleep(Duration::from_millis(20));
    host.send(&HostMsg::Cancel {
        job: "j1".into(),
        reason: fin_jobs::CancelReason::Cancel,
    });
    assert_eq!(error(host.recv()).code, "JOB_CANCELLED");
    assert_eq!(host.recv(), WorkerMsg::Ready {});
    // A host call after the cancel never reaches the host.
    host.send(&command("j2", "cancel-then-call", json!({}), 1));
    host.send(&HostMsg::Cancel {
        job: "j2".into(),
        reason: fin_jobs::CancelReason::Cancel,
    });
    let (m, calls) = host.serve(unanswered);
    assert_eq!(error(m).code, "JOB_CANCELLED");
    assert!(calls.is_empty());
    host.close();
    run.join().unwrap();
}

/// `attach` is no plugin protocol 1.0 message: a plugin process ignores it, so one arriving
/// while a job runs leaves that job's cancel in place (it once took the cancel's slot).
#[test]
fn attach_is_ignored_and_keeps_the_running_jobs_cancel() {
    let (done, got) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let (mut host, run) = start(true);
        host.hello();
        host.send(&command("j1", "wait-cancel", json!({}), 1));
        std::thread::sleep(Duration::from_millis(20));
        host.send_type(
            "attach",
            json!({ "job": "j0", "dirs": { "job": "/j", "tmp": "/j/t" } }),
        );
        std::thread::sleep(Duration::from_millis(20));
        host.send(&HostMsg::Cancel {
            job: "j1".into(),
            reason: fin_jobs::CancelReason::Cancel,
        });
        let code = error(host.recv()).code;
        assert_eq!(host.recv(), WorkerMsg::Ready {});
        host.send(&HostMsg::Shutdown {});
        let _ = done.send((code, run.join().unwrap()));
    });
    let (code, exit) = got
        .recv_timeout(Duration::from_secs(20))
        .expect("the cancel never reached the job");
    assert_eq!((code.as_str(), exit), ("JOB_CANCELLED", 0));
}

fn project_bytes(items: usize) -> Vec<u8> {
    let mut p = new_project("p1".into(), "Talk".into(), Rational::from_int(25)).unwrap();
    for i in 0..items {
        let at = Rational::from_int(i as i64);
        p.timelines[0].tracks[0].items.push(Item::new(
            format!("i{i}"),
            at,
            Rational::from_int(1),
            ItemBody::Adjustment {},
        ));
    }
    serde_json::to_vec(&p).unwrap()
}

#[test]
fn snapshot_pages_join() {
    let bytes = project_bytes(20);
    let (m, calls) = run_one("snapshot", 9, |c| {
        assert_eq!(c.method, "project.snapshot");
        Ok(snapshot_page(&bytes, 100, asked_page(c), 9))
    });
    assert_eq!(result(m)["value"], json!({ "name": "Talk", "items": 20 }));
    let pages = bytes.len().div_ceil(100);
    assert!(pages > 3);
    assert_eq!(calls.len(), pages);
    assert_eq!(calls[0].params, json!({}), "page 0 is asked without `page`");
    for (i, c) in calls.iter().enumerate().skip(1) {
        assert_eq!(c.params, json!({ "page": i }));
    }

    // A page of another rev, or a first page not of the job's rev, is an error.
    for bad_page in [0, 2] {
        let (m, calls) = run_one("snapshot", 9, |c| {
            let page = asked_page(c);
            let rev = if page == bad_page { 10 } else { 9 };
            Ok(snapshot_page(&bytes, 100, page, rev))
        });
        let e = error(m);
        assert_eq!(e.code, "PLUGIN_PROTOCOL");
        assert_eq!(e.details["reason"], "snapshotRev");
        assert_eq!(e.details["page"], bad_page);
        assert_eq!(
            (e.details["expected"].clone(), e.details["got"].clone()),
            (json!(9), json!(10))
        );
        assert_eq!(
            calls.len(),
            bad_page as usize + 1,
            "no page is asked after it"
        );
    }

    // A page count that changes is an error.
    let (m, _) = run_one("snapshot", 9, |c| {
        let mut v = snapshot_page(&bytes, 100, asked_page(c), 9);
        if asked_page(c) == 1 {
            v["pages"] = json!(99);
        }
        Ok(v)
    });
    let e = error(m);
    assert_eq!(e.details["reason"], "snapshotPages");
    assert_eq!(
        (e.details["expected"].clone(), e.details["got"].clone()),
        (json!(pages), json!(99))
    );

    // A page that names another index.
    let (m, calls) = run_one("snapshot", 9, |c| {
        Ok(snapshot_page(&bytes, 100, asked_page(c).min(1) * 2, 9))
    });
    let e = error(m);
    assert_eq!(e.details["reason"], "snapshotPage");
    assert_eq!(
        (e.details["expected"].clone(), e.details["got"].clone()),
        (json!(1), json!(2))
    );
    assert_eq!(calls.len(), 2);

    // Joined bytes that are not a project.
    for bad in [&b"not json"[..], &b"{\"name\": 1}"[..]] {
        let (m, _) = run_one("snapshot", 9, |c| {
            Ok(snapshot_page(bad, 100, asked_page(c), 9))
        });
        let e = error(m);
        assert_eq!(
            (e.code.as_str(), e.details["reason"].clone()),
            ("PLUGIN_PROTOCOL", json!("snapshotJson"))
        );
    }

    // No pages at all.
    let (m, calls) = run_one("snapshot", 9, |_| {
        Ok(json!({ "bytesB64": "", "page": 0, "pages": 0, "rev": 9 }))
    });
    let e = error(m);
    assert_eq!(e.details["reason"], "snapshotPages");
    assert_eq!(e.details["got"], 0);
    assert_eq!(calls.len(), 1);
}

#[test]
fn fetch_reads_body_pages() {
    let body: Vec<u8> = (0..2500u32).map(|i| b'a' + (i % 26) as u8).collect();
    let small_pages = |s: &mut fin_jobs::Start| {
        s.job.extra.as_mut().unwrap()["limits"]["pageBytes"] = json!(1000);
    };
    let (mut host, run) = start(false);
    host.hello();
    host.send(&command_with("j1", "fetch", json!({}), 1, small_pages));
    let (m, calls) = host.serve(|c| match c.method.as_str() {
        "net.fetch" => Ok(fetch_head(200, body.len())),
        "net.read" => Ok(read_page(&body, &c.params)),
        m => panic!("{m}"),
    });
    run.join().unwrap();
    let v = result(m)["value"].clone();
    assert_eq!(
        (v["status"].clone(), v["len"].clone()),
        (json!(200), json!(2500))
    );
    assert_eq!(v["type"], "text/html");
    assert_eq!(v["text"], String::from_utf8(body.clone()).unwrap());
    assert_eq!(
        calls[0].params,
        json!({ "request": { "method": "GET", "url": "https://api.example.org/x" } })
    );
    let reads: Vec<_> = calls[1..]
        .iter()
        .map(|c| (c.params["offset"].clone(), c.params["length"].clone()))
        .collect();
    assert_eq!(
        reads,
        [
            (json!(0), json!(1000)),
            (json!(1000), json!(1000)),
            (json!(2000), json!(500))
        ]
    );
    assert!(calls[1..].iter().all(|c| c.params["handle"] == "h1"));

    // An empty body is not read.
    let (m, calls) = run_one("fetch", 1, |c| match c.method.as_str() {
        "net.fetch" => Ok(fetch_head(204, 0)),
        m => panic!("{m}"),
    });
    assert_eq!(result(m)["value"]["len"], 0);
    assert_eq!(calls.len(), 1);

    // A body that ends before its length is an error.
    let (m, _) = run_one("fetch", 1, |c| match c.method.as_str() {
        "net.fetch" => Ok(fetch_head(200, 10)),
        _ => Ok(read_page(b"short", &c.params)),
    });
    let e = error(m);
    assert_eq!(
        (e.code.as_str(), e.details["reason"].clone()),
        ("PLUGIN_PROTOCOL", json!("bodyLength"))
    );

    // An empty page before `eof`.
    let (m, calls) = run_one("fetch", 1, |c| match c.method.as_str() {
        "net.fetch" => Ok(fetch_head(200, 10)),
        _ => Ok(json!({ "bytesB64": "", "eof": false })),
    });
    assert_eq!(error(m).details["reason"], "bodyPage");
    assert_eq!(calls.len(), 2, "no read after it");

    // A page longer than asked.
    let small_pages = |s: &mut fin_jobs::Start| {
        s.job.extra.as_mut().unwrap()["limits"]["pageBytes"] = json!(4);
    };
    let (mut host, run) = start(false);
    host.hello();
    host.send(&command_with("j1", "fetch", json!({}), 1, small_pages));
    let (m, calls) = host.serve(|c| match c.method.as_str() {
        "net.fetch" => Ok(fetch_head(200, 10)),
        _ => Ok(read_page(
            b"0123456789",
            &json!({ "offset": 0, "length": 10 }),
        )),
    });
    run.join().unwrap();
    assert_eq!(error(m).details["reason"], "bodyPage");
    assert_eq!(calls[1].params["length"], 4);

    // The 64 MiB cap: exactly 64 MiB is read (here the first read fails, so the job stops
    // there), one byte more is refused before any read.
    let cap = fin_plugin_sdk::host::MAX_BODY_BYTES as usize;
    let (m, calls) = run_one("fetch", 1, |c| match c.method.as_str() {
        "net.fetch" => Ok(fetch_head(200, cap)),
        _ => Err(JobError::new("STOP", "enough")),
    });
    assert_eq!(error(m).code, "STOP");
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[1].params["length"],
        fin_plugin_api::protocol::PAGE_BYTES
    );
    let (m, calls) = run_one("fetch", 1, |c| match c.method.as_str() {
        "net.fetch" => Ok(fetch_head(200, cap + 1)),
        m => panic!("{m}"),
    });
    let e = error(m);
    assert_eq!(e.details["reason"], "bodyTooLarge");
    assert_eq!(calls.len(), 1);
}

#[test]
fn fetch_takes_an_optional_grant() {
    let (m, calls) = run_one("fetch-granted", 1, |c| match c.method.as_str() {
        "net.fetch" => Ok(fetch_head(204, 0)),
        m => panic!("{m}"),
    });
    assert_eq!(result(m)["value"], 204);
    assert_eq!(calls[0].params["grant"], "example");
}

#[test]
fn host_call_errors_reach_the_command() {
    let (m, _) = run_one("caught", 1, |_| {
        Err(JobError::new("PLUGIN_PERMISSION_DENIED", "no project:read")
            .with_details(json!({ "perm": "project:read", "fix": "grant it" })))
    });
    assert_eq!(
        result(m)["value"],
        json!({
            "code": "PLUGIN_PERMISSION_DENIED",
            "message": "no project:read",
            "details": { "perm": "project:read" },
            "fix": "grant it"
        })
    );
    // Propagated with `?`, it is the job's error as the host sent it.
    let (m, _) = run_one("view", 1, |_| {
        Err(JobError::new("EGRESS_DENIED", "no").with_details(json!({ "origin": "x" })))
    });
    let e = error(m);
    assert_eq!(
        (e.code.as_str(), e.details.clone()),
        ("EGRESS_DENIED", json!({ "origin": "x" }))
    );
}

#[test]
fn command_errors_map_to_job_errors() {
    let (m, _) = run_one("fail", 1, unanswered);
    let e = error(m);
    assert_eq!(e.code, "MY_CODE");
    assert_eq!(e.message, "it broke");
    assert_eq!(e.details, json!({ "k": 1, "fix": "try again" }));
    assert_eq!(e.retry, Retry::Never, "a command is never retried");

    let (m, _) = run_one("no-such", 1, unanswered);
    let e = error(m);
    assert_eq!(e.code, "PLUGIN_PROTOCOL");
    assert_eq!(
        e.details,
        json!({ "reason": "unknownCommand", "command": "no-such" })
    );

    // Arguments the plugin's own type cannot decode.
    let (m, _) = run_one("typed-args", 1, unanswered);
    let e = error(m);
    assert_eq!(e.code, "PLUGIN_PROTOCOL");
    assert_eq!(e.details["reason"], "args");
    assert!(e.details["message"].as_str().unwrap().contains("`n`"));

    // A non-plugin failure: `PLUGIN_COMMAND_FAILED`, an I/O error's with `reason: io`.
    let (m, _) = run_one("io-fail", 1, unanswered);
    let e = error(m);
    assert_eq!(
        (e.code.as_str(), e.details.clone()),
        ("PLUGIN_COMMAND_FAILED", json!({ "reason": "io" }))
    );
    assert_eq!(e.message, "disk full");
    let (m, _) = run_one("failed", 1, unanswered);
    let e = error(m);
    assert_eq!(
        (e.code.as_str(), e.message.as_str(), e.details.clone()),
        ("PLUGIN_COMMAND_FAILED", "the library broke", json!({}))
    );

    // Both directions round-trip.
    let mut p = PluginError::new("X", "m").with("a", json!([1]));
    p.fix = Some("f".into());
    assert_eq!(error_from_job(error_to_job(p.clone())), p);
    let odd = error_from_job(JobError::new("X", "m").with_details(json!("text")));
    assert_eq!(odd.details["value"], "text");
    // A `fix` that is not a string stays in `details`.
    let odd = error_from_job(JobError::new("X", "m").with_details(json!({ "fix": 5 })));
    assert_eq!((odd.fix, odd.details["fix"].clone()), (None, json!(5)));
}

type Edit = dyn FnOnce(&mut fin_jobs::Start);

#[test]
fn bad_jobs_are_protocol_errors() {
    let (mut host, run) = start(true);
    host.hello();
    let cases: [(&str, Box<Edit>); 3] = [
        ("kind", Box::new(|s| s.job.kind = "plugin.hook".into())),
        (
            "params",
            Box::new(|s| s.job.params = json!({ "command": 1 })),
        ),
        ("context", Box::new(|s| s.job.extra = None)),
    ];
    for (i, (reason, f)) in cases.into_iter().enumerate() {
        host.send(&command_with(&format!("j{i}"), "echo", json!({}), 1, f));
        let e = error(host.recv());
        assert_eq!(
            (e.code.as_str(), e.details["reason"].clone()),
            ("PLUGIN_PROTOCOL", json!(reason))
        );
        assert_eq!(host.recv(), WorkerMsg::Ready {});
    }
    host.close();
    run.join().unwrap();
}

#[test]
fn results_context_and_log() {
    let (m, _) = run_one("tx", 1, unanswered);
    // Stamped with this build's schema (PLUG-1), and with no floor for a host that does not
    // announce it reads one (#720): byte for byte the form a host built before the key reads,
    // which refuses any other key (`deny_unknown_fields`).
    let v = fin_core::model::SCHEMA_VERSION;
    let old_host = result(m);
    assert_eq!(
        serde_json::to_string(&old_host).unwrap(),
        format!(
            r#"{{"kind":"tx","ops":[{{"item":"i1","mode":"lift","op":"item.delete"}}],"schemaVersion":{v}}}"#
        )
    );
    #[derive(serde::Deserialize)]
    #[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
    enum PreFloorOut {
        Tx {
            #[allow(dead_code)]
            ops: Vec<Value>,
            #[serde(rename = "schemaVersion")]
            #[allow(dead_code)]
            schema_version: Option<u32>,
        },
    }
    assert!(serde_json::from_value::<PreFloorOut>(old_host).is_ok());
    // A host announcing `wire:tx.minSchemaVersion` gets the floor beside the version.
    let announce = |s: &mut fin_jobs::Start| {
        s.job.extra.as_mut().unwrap()["features"] = json!([TX_FLOOR.id()]);
    };
    let (mut host, run) = start(false);
    host.hello();
    host.send(&command_with("j1", "tx", json!({}), 1, announce));
    let mut want = json!({
        "kind": "tx",
        "ops": [{ "op": "item.delete", "item": "i1", "mode": "lift" }],
        "schemaVersion": v,
    });
    // None after a breaking last step (schema 11, #724): the plain form.
    if let Some(floor) = fin_core::upgrade::floor_for(v) {
        want["minSchemaVersion"] = json!(floor);
    }
    assert_eq!(result(host.serve(unanswered).0), want);
    run.join().unwrap();
    let (m, _) = run_one("context", 1, unanswered);
    assert_eq!(
        result(m)["value"],
        json!({ "locale": "en", "plugin": "@example/rust-tools" })
    );
    // `log` is fire-and-forget: sent, never waited for (the host's reply, a refusal included,
    // is dropped whenever it comes).
    let (mut host, run) = start(true);
    host.hello();
    host.send(&command("j1", "log", json!({}), 1));
    let WorkerMsg::Call { id, method, params } = host.recv() else {
        panic!("the log call")
    };
    assert_eq!(method, "log");
    assert_eq!(params, json!({ "level": "info", "msg": "hello" }));
    assert_eq!(result(host.recv())["value"], "logged");
    assert_eq!(host.recv(), WorkerMsg::Ready {});
    host.send(&HostMsg::Reply {
        id,
        value: None,
        error: Some(JobError::new("RATE_LIMITED", "slow down")),
    });
    host.send(&command("j2", "echo", json!({}), 1));
    assert!(matches!(host.recv(), WorkerMsg::Result { job, .. } if job == "j2"));
    host.close();
    run.join().unwrap();
}

#[test]
fn a_panic_is_a_crash() {
    let (mut host, run) = start(true);
    host.hello();
    host.send(&command("j1", "panic", json!({}), 1));
    assert_eq!(error(host.recv()).code, "WORKER_CRASHED");
    assert_eq!(run.join().unwrap(), fin_jobs::worker::EXIT_PANIC);
}

#[test]
fn cancel_ends_the_job_cancelled() {
    // A host call in flight fails at once: the host holds its reply and cancels.
    let (mut host, run) = start(true);
    host.hello();
    host.send(&command("j1", "view", json!({}), 1));
    let WorkerMsg::Call { id, .. } = host.recv() else {
        panic!("a call")
    };
    let sent = std::time::Instant::now();
    host.send(&HostMsg::Cancel {
        job: "j1".into(),
        reason: fin_jobs::CancelReason::Cancel,
    });
    assert_eq!(error(host.recv()).code, "JOB_CANCELLED");
    assert!(sent.elapsed() < Duration::from_secs(2), "promptly");
    assert_eq!(host.recv(), WorkerMsg::Ready {});
    // Its late reply is dropped.
    host.send(&HostMsg::Reply {
        id,
        value: Some(json!({ "text": "late" })),
        error: None,
    });

    // A command that returns Ok after the cancel still ends cancelled.
    host.send(&command("j2", "ignore-cancel", json!({}), 1));
    std::thread::sleep(Duration::from_millis(20));
    host.send(&HostMsg::Cancel {
        job: "j2".into(),
        reason: fin_jobs::CancelReason::Cancel,
    });
    assert_eq!(error(host.recv()).code, "JOB_CANCELLED");
    assert_eq!(host.recv(), WorkerMsg::Ready {});
    host.close();
    run.join().unwrap();
}

#[test]
fn has_feature_reads_the_context() {
    // Arch D39 (#300): the host announces its feature ids in the context; an older host's
    // context has none, so every id reads as missing.
    let announce = |s: &mut fin_jobs::Start| {
        s.job.extra.as_mut().unwrap()["features"] = json!(["call:log", "kind:commands"]);
    };
    let (mut host, run) = start(false);
    host.hello();
    host.send(&command_with("j1", "features", json!({}), 1, announce));
    assert_eq!(
        result(host.recv())["value"],
        json!({ "log": true, "frames": false })
    );
    run.join().unwrap();
    let (mut host, run) = start(false);
    host.hello();
    host.send(&command("j1", "features", json!({}), 1));
    assert_eq!(
        result(host.recv())["value"],
        json!({ "log": false, "frames": false })
    );
    run.join().unwrap();
}

#[test]
fn newer_host_fields_are_ignored() {
    // A context, and replies, with a field this SDK does not know.
    let future = |s: &mut fin_jobs::Start| {
        let extra = s.job.extra.as_mut().unwrap();
        extra["future"] = json!(1);
        extra["limits"]["future"] = json!(1);
        extra["handles"]["pkg"]["future"] = json!(1);
        extra["plugin"]["future"] = json!(1);
        s.job.params["future"] = json!(1);
    };
    let (mut host, run) = start(false);
    host.hello();
    host.send(&command_with("j1", "context", json!({}), 1, future));
    assert_eq!(
        result(host.recv())["value"],
        json!({ "locale": "en", "plugin": "@example/rust-tools" })
    );
    run.join().unwrap();

    let (m, _) = run_one("view", 1, |_| {
        Ok(json!({ "text": "timeline", "future": 1 }))
    });
    assert_eq!(result(m)["value"], "timeline");
    let bytes = project_bytes(2);
    let (m, _) = run_one("snapshot", 9, |c| {
        let mut v = snapshot_page(&bytes, 1 << 20, asked_page(c), 9);
        v["future"] = json!(1);
        Ok(v)
    });
    assert_eq!(result(m)["value"]["items"], 2);
    let (m, _) = run_one("fetch", 1, |c| {
        let mut v = match c.method.as_str() {
            "net.fetch" => fetch_head(200, 3),
            _ => read_page(b"abc", &c.params),
        };
        v["future"] = json!(1);
        Ok(v)
    });
    assert_eq!(result(m)["value"]["text"], "abc");
}

#[test]
fn oversized_results_and_errors() {
    // A result over 1 MiB is answered `tooLarge` with its size.
    let (m, _) = run_one("big-result", 1, unanswered);
    let e = error(m);
    assert_eq!(e.code, "PLUGIN_PROTOCOL");
    assert_eq!(e.details["reason"], "tooLarge");
    assert!(e.details["bytes"].as_u64().unwrap() > 1 << 20);
    // An oversized error keeps its code, its message cut to 1 KiB and its details dropped.
    let (m, _) = run_one("big-error", 1, unanswered);
    let e = error(m);
    assert_eq!(e.code, "MY_CODE");
    assert!(e.message.len() <= 1024 && e.message.starts_with("mmm"));
    assert_eq!(e.details, json!({}));
}

#[test]
fn page_size_is_capped() {
    // A context asking for pages above `PAGE_BYTES` gets `PAGE_BYTES`.
    let big_pages = |s: &mut fin_jobs::Start| {
        s.job.extra.as_mut().unwrap()["limits"]["pageBytes"] = json!(1 << 20);
    };
    let (mut host, run) = start(false);
    host.hello();
    host.send(&command_with("j1", "fetch", json!({}), 1, big_pages));
    let body = vec![b'a'; 800_000];
    let (m, calls) = host.serve(|c| match c.method.as_str() {
        "net.fetch" => Ok(fetch_head(200, body.len())),
        _ => Ok(read_page(&body, &c.params)),
    });
    run.join().unwrap();
    assert_eq!(result(m)["value"]["len"], 800_000);
    assert_eq!(calls[1].params["length"], 774_144);
}

#[test]
fn hello_announces_hook_kind_only_with_hooks() {
    let (mut host, run) = start(true);
    assert_eq!(host.hello().kinds, [KindVersion::new("plugin.command", 1)]);
    host.close();
    run.join().unwrap();
    let (mut host, run) = start_hooks(true);
    assert_eq!(
        host.hello().kinds,
        [
            KindVersion::new("plugin.command", 1),
            KindVersion::new("plugin.hook", 1)
        ]
    );
    // Its commands still run.
    host.send(&command("j1", "seen", json!({}), 1));
    assert_eq!(result(host.recv())["value"], json!([]));
    host.close();
    run.join().unwrap();
}

#[test]
fn hook_handler_round_trip() {
    // Cold: one hook job, its reply as the result (a `HookOut`), exit 0.
    let (mut host, run) = start_hooks(false);
    host.hello();
    let req = request("PreCommand", json!({ "command": "history.delete" }));
    host.send(&hook("j1", "guard", req));
    let v = result(host.recv());
    assert_eq!(v, json!({ "reply": "block", "reason": "no deletes in p1" }));
    let reply: HookReply = serde_json::from_value(v).unwrap();
    assert!(matches!(reply, HookReply::Block { .. }));
    assert_eq!(run.join().unwrap(), 0);

    // Warm: allow, then context; host calls work inside a hook (no pinned rev).
    let (mut host, run) = start_hooks(true);
    host.hello();
    let req = request("PreCommand", json!({ "command": "history.list" }));
    host.send(&hook("j1", "guard", req));
    assert_eq!(result(host.recv()), json!({ "reply": "allow" }));
    assert_eq!(host.recv(), WorkerMsg::Ready {});
    host.send(&hook("j2", "view", request("PreCommand", json!({}))));
    let (m, calls) = host.serve(|_| Ok(json!({ "text": "timeline: 2 items" })));
    assert_eq!(calls[0].method, "project.view");
    assert_eq!(
        result(m),
        json!({ "reply": "context", "text": "timeline: 2 items" })
    );
    assert_eq!(host.recv(), WorkerMsg::Ready {});
    // The handler reads the project without a folder (#439); an older host's `dir` is ignored.
    host.send(&hook("j2a", "where", request("PreCommand", json!({}))));
    assert_eq!(
        result(host.recv()),
        json!({ "reply": "context", "text": r#"{"id":"p1"}"# })
    );
    assert_eq!(host.recv(), WorkerMsg::Ready {});
    let mut old = request("PreCommand", json!({}));
    old["project"]["dir"] = json!("/projects/p1");
    host.send(&hook("j2b", "where", old));
    assert_eq!(
        result(host.recv()),
        json!({ "reply": "context", "text": r#"{"id":"p1"}"# })
    );
    assert_eq!(host.recv(), WorkerMsg::Ready {});
    // A request without session or project (a server-scoped event) decodes.
    let bare = json!({ "event": "JobDone", "v": 1, "payload": { "jobId": "j9" } });
    host.send(&hook("j3", "audit", bare));
    assert_eq!(
        result(host.recv()),
        json!({ "reply": "context", "text": "JobDone v1 by @example/rust-tools" })
    );
    assert_eq!(host.recv(), WorkerMsg::Ready {});
    // A hook job whose params are no `HookRun` is a protocol error.
    host.send(&hook(
        "j4",
        "guard",
        json!({ "event": "PreOp", "v": 1, "payload": {} }),
    ));
    let e = error(host.recv());
    assert_eq!(
        (e.code.as_str(), e.details["reason"].clone()),
        ("PLUGIN_PROTOCOL", json!("params"))
    );
    assert_eq!(host.recv(), WorkerMsg::Ready {});
    host.close();
    run.join().unwrap();
}

#[test]
fn two_handlers_on_one_event_dispatch_by_name() {
    let (mut host, run) = start_hooks(true);
    host.hello();
    for (id, handler) in [("j1", "audit"), ("j2", "guard"), ("j3", "greet")] {
        let event = if handler == "greet" {
            "SessionStart"
        } else {
            "PreCommand"
        };
        let req = request(event, json!({ "command": "history.delete" }));
        host.send(&hook(id, handler, req));
        let v = result(host.recv());
        let want = match handler {
            "audit" => {
                json!({ "reply": "context", "text": "PreCommand v1 by @example/rust-tools" })
            }
            "guard" => json!({ "reply": "block", "reason": "no deletes in p1" }),
            _ => json!({ "reply": "context", "text": "hello s1" }),
        };
        assert_eq!(v, want, "{handler}");
        assert_eq!(host.recv(), WorkerMsg::Ready {});
    }
    // An unknown handler is the plugin's error, named.
    host.send(&hook("j4", "nobody", request("PreCommand", json!({}))));
    let e = error(host.recv());
    assert_eq!(e.code, "PLUGIN_PROTOCOL");
    assert_eq!(e.details["reason"], json!("unknownHook"));
    assert_eq!(e.details["handler"], json!("nobody"));
    assert_eq!(host.recv(), WorkerMsg::Ready {});
    // One plugin value across command and hook jobs.
    host.send(&command("j5", "seen", json!({}), 1));
    assert_eq!(
        result(host.recv())["value"],
        json!(["audit", "guard", "greet", "nobody"])
    );
    host.close();
    run.join().unwrap();
}
