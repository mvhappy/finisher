//! The SDK's surface entry (plan 8K Task 8, first-class spec §5.4) over in-memory pipes against
//! the fake host (`support`): a plugin with [`Plugin::SURFACES`] announces `plugin.ui` v1, a
//! `ui.render {surface, context}` job reaches [`Plugin::surface`] by the surface's id, its state
//! is the job's `{state}`, an unknown surface is `PLUGIN_PROTOCOL {reason: unknownSurface}`, and a
//! plugin without surfaces refuses the kind. `test/surface.test.ts` holds the TypeScript SDK to
//! the same `tests/fixtures/surface-contract.json`.

mod support;

use std::thread::JoinHandle;

use fin_jobs::worker::Channel;
use fin_jobs::{HostMsg, JobError, KindVersion, WorkerMsg};
use fin_plugin_sdk::prelude::*;
use fin_plugin_sdk::runtime;
use support::*;

/// The contract both SDKs answer.
fn contract() -> Value {
    serde_json::from_str(include_str!("fixtures/surface-contract.json")).unwrap()
}

#[derive(Default)]
struct Surfaces {
    renders: u32,
}

impl Plugin for Surfaces {
    const SURFACES: bool = true;

    fn surface(&mut self, _host: &Host, call: SurfaceCall) -> Result<Value, PluginError> {
        self.renders += 1;
        match call.surface.as_str() {
            "takes" => {
                let n = call
                    .context
                    .get("selection.count")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                Ok(
                    json!({ "rows": [{ "title": format!("{n} selected") }], "renders": self.renders }),
                )
            }
            "fails" => Err(PluginError::new("MY_CODE", "the surface broke")),
            _ => Err(call.unknown()),
        }
    }
}

#[derive(Default)]
struct NoSurfaces;

impl Plugin for NoSurfaces {}

fn start<P: Plugin + Send + 'static>(warm: bool) -> (FakeHost, JoinHandle<i32>) {
    let (in_r, in_w) = std::io::pipe().unwrap();
    let (out_r, out_w) = std::io::pipe().unwrap();
    let chan = Channel {
        input: Box::new(in_r),
        output: Box::new(out_w),
        hard_exit: false,
        self_sandbox: None,
        pid: 7,
    };
    let run = std::thread::spawn(move || runtime::run_on::<P>(chan, warm));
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

/// A `start` of `plugin.ui` v1 rendering `surface` with `context`.
fn render(id: &str, surface: &str, context: Value) -> HostMsg {
    command_with(id, "", json!({}), 0, |s| {
        s.job.kind = "plugin.ui".into();
        s.job.params =
            json!({ "surface": surface, "context": context, "project": "p1", "branch": "main" });
    })
}

#[test]
fn sdk_dispatches_surface_handler() {
    let c = contract();
    let (mut host, run) = start::<Surfaces>(true);
    let hello = host.hello();
    assert_eq!(
        hello.kinds,
        vec![
            KindVersion::new("plugin.command", 1),
            KindVersion::new("plugin.ui", 1)
        ]
    );

    // The handler is chosen by the surface's id; its value is the job's `{state}`.
    host.send(&render("j1", "takes", c["render"]["context"].clone()));
    assert_eq!(
        result(host.recv()),
        json!({ "state": c["render"]["state"].clone() })
    );
    assert_eq!(host.recv(), WorkerMsg::Ready {});
    host.send(&render("j2", "takes", json!({})));
    assert_eq!(
        result(host.recv()),
        json!({ "state": { "rows": [{ "title": "0 selected" }], "renders": 2 } })
    );
    assert_eq!(host.recv(), WorkerMsg::Ready {});

    // An unknown surface, and the handler's own error, are the job's error.
    host.send(&render("j3", "nope", json!({})));
    let e = error(host.recv());
    assert_eq!(e.code, c["unknown"]["code"].as_str().unwrap());
    assert_eq!(e.details["reason"], c["unknown"]["reason"]);
    assert_eq!(e.details["surface"], json!("nope"));
    assert_eq!(host.recv(), WorkerMsg::Ready {});
    host.send(&render("j4", "fails", json!({})));
    assert_eq!(error(host.recv()).code, "MY_CODE");
    assert_eq!(host.recv(), WorkerMsg::Ready {});
    host.close();
    run.join().unwrap();

    // A plugin without surfaces neither announces the kind nor serves it.
    let (mut host, run) = start::<NoSurfaces>(false);
    assert_eq!(
        host.hello().kinds,
        vec![KindVersion::new("plugin.command", 1)]
    );
    host.send(&render("j1", "takes", json!({})));
    let e = error(host.recv());
    assert_eq!(e.code, "PLUGIN_PROTOCOL");
    assert_eq!(e.details["reason"], json!("kind"));
    assert_eq!(run.join().unwrap(), 0);
}
