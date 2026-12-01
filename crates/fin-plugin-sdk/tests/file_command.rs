//! The SDK's file command entry (plan 8L Task 3) over in-memory pipes against the fake host
//! (`support`): `hello` names `plugin.file` v1, a handler reads its input from `in/<name>`,
//! writes its declared outputs to `out/`, and answers the `FileResult` of its run's direction,
//! which the SDK checks before it answers.

mod support;

use std::path::PathBuf;
use std::thread::JoinHandle;

use fin_core::Rational;
use fin_core::model::new_project;
use fin_jobs::worker::Channel;
use fin_jobs::{JobError, KindVersion, PluginStart, WorkerMsg};
use fin_plugin_api::protocol::handles::{Handle, root_env_name};
use fin_plugin_api::protocol::{FileReceipt, FileResult, FileTx};
use fin_plugin_sdk::prelude::*;
use fin_plugin_sdk::roots::Roots;
use fin_plugin_sdk::runtime;
use support::*;

const VTT: &str = "WEBVTT\n\n00:00.000 --> 00:01.000\nhello\n";

#[derive(Default)]
struct Files;

impl Plugin for Files {
    const FILE_COMMANDS: bool = true;

    fn file_commands(&mut self, host: &Host, call: FileCall) -> Result<FileResult, PluginError> {
        match call.command() {
            "import-vtt" => {
                let text = call.read_input(host)?;
                assert_eq!(text, VTT.as_bytes());
                Ok(FileResult::Import {
                    tx: FileTx {
                        ops: vec![],
                        schema_version: None,
                        min_schema_version: None,
                    },
                })
            }
            // A tx that names a floor: the SDK passes it on only to a host that reads one.
            "import-floor" => Ok(FileResult::Import {
                tx: FileTx {
                    ops: vec![],
                    schema_version: None,
                    min_schema_version: Some(1),
                },
            }),
            "export-edl" => {
                let a = call.write_output(host, "cut.edl", "text/x-edl", b"TITLE: cut\n")?;
                let b = call.write_output(host, "Cut-2.EDL", "text/x-edl", b"TITLE: two\n")?;
                Ok(FileResult::Export { files: vec![a, b] })
            }
            "publish-vtt" => {
                let text = call.read_input(host)?;
                Ok(FileResult::Publish {
                    receipt: FileReceipt {
                        message: Some(format!("{} bytes", text.len())),
                        ..Default::default()
                    },
                })
            }
            "wrong-direction" => Ok(FileResult::Publish {
                receipt: FileReceipt::default(),
            }),
            "bad-name" => {
                call.write_output(host, "../x.edl", "text/x-edl", b"x")?;
                unreachable!()
            }
            "bad-extension" => Ok(FileResult::Export {
                files: vec![call.write_output(host, "cut.png", "text/x-edl", b"x")?],
            }),
            "snapshot-rev" => {
                host.snapshot()?;
                Ok(FileResult::Export {
                    files: vec![call.write_output(host, "cut.edl", "text/x-edl", b"x")?],
                })
            }
            "empty-export" => Ok(FileResult::Export { files: vec![] }),
            _ => Err(call.unknown()),
        }
    }
}

#[derive(Default)]
struct CommandsOnly;

impl Plugin for CommandsOnly {}

struct Dirs {
    root: tempfile::TempDir,
    input: PathBuf,
    output: PathBuf,
}

fn dirs() -> Dirs {
    let root = tempfile::tempdir().unwrap();
    let input = root.path().join("in");
    let output = root.path().join("out");
    std::fs::create_dir(&input).unwrap();
    std::fs::create_dir(&output).unwrap();
    std::fs::create_dir(root.path().join("tmp")).unwrap();
    Dirs {
        root,
        input,
        output,
    }
}

fn start<P: Plugin + Send + 'static>(d: &Dirs) -> (FakeHost, JoinHandle<i32>) {
    let roots = Roots::from_env([
        (root_env_name(&Handle::In), d.input.clone().into_os_string()),
        (
            root_env_name(&Handle::Out),
            d.output.clone().into_os_string(),
        ),
        (
            root_env_name(&Handle::Tmp),
            d.root.path().join("tmp").into_os_string(),
        ),
    ]);
    let (in_r, in_w) = std::io::pipe().unwrap();
    let (out_r, out_w) = std::io::pipe().unwrap();
    let chan = Channel {
        input: Box::new(in_r),
        output: Box::new(out_w),
        hard_exit: false,
        self_sandbox: None,
        pid: 7,
    };
    let run = std::thread::spawn(move || runtime::run_on_with::<P>(chan, false, roots));
    (FakeHost::new(Box::new(in_w), Box::new(out_r)), run)
}

/// A cold `plugin.file` v1 start of `run`: `in/` read and `out/` write.
fn file_start(run: Value, features: Value) -> PluginStart {
    serde_json::from_value(json!({
        "job": {
            "id": "j1", "kind": "plugin.file", "kindVersion": 1, "params": run,
            "attempt": 1, "extra": {
                "hostApi": "1.6.0",
                "plugin": { "id": "@example/files", "version": "0.1.0" },
                "grants": [],
                "handles": {
                    "in": { "kind": "dir", "access": "read" },
                    "out": { "kind": "dir", "access": "readWrite" },
                    "tmp": { "kind": "dir", "access": "readWrite" }
                },
                "locale": "en",
                "limits": { "timeoutS": 600, "messageBytes": 1_048_576, "pageBytes": 768_000 },
                "features": features
            }
        },
        "limits": serde_json::to_value(fin_jobs::Limits::default()).unwrap(),
        "files": [
            { "name": "in/", "handle": "in", "path": "", "mode": "read" },
            { "name": "out/", "handle": "out", "path": "", "mode": "write" }
        ]
    }))
    .unwrap()
}

fn input_of(text: &str) -> Value {
    json!({
        "name": "talk.vtt", "mediaType": "text/vtt", "bytes": text.len(),
        "blake3": blake3::hash(text.as_bytes()).to_hex().to_string()
    })
}

fn snapshot() -> Value {
    json!({ "project": "p1", "branch": "main", "rev": 3, "held": "h1" })
}

fn run_of(command: &str, direction: &str) -> Value {
    let mut run = json!({ "command": command, "direction": direction, "args": {} });
    match direction {
        "import" => {
            run["input"] = input_of(VTT);
            run["snapshot"] = snapshot();
        }
        "export" => run["snapshot"] = snapshot(),
        _ => run["input"] = input_of(VTT),
    }
    run
}

/// One cold file job: its end.
fn run_one(d: &Dirs, run: Value) -> WorkerMsg {
    run_with(d, run, json!([]), |c| {
        panic!("no host call expected, got {c:?}")
    })
    .0
}

/// [`run_one`] with the host's `features`, host calls answered by `answer`; the end and the calls.
fn run_with(
    d: &Dirs,
    run: Value,
    features: Value,
    answer: impl FnMut(&Call) -> Result<Value, JobError>,
) -> (WorkerMsg, Vec<Call>) {
    let (mut host, thread) = start::<Files>(d);
    let h = host.hello();
    assert_eq!(
        h.kinds,
        [
            KindVersion::new("plugin.command", 1),
            KindVersion::new("plugin.file", 1)
        ]
    );
    host.send_start(&file_start(run, features));
    let (end, calls) = host.serve(answer);
    assert_eq!(thread.join().unwrap(), 0, "a cold file job exits 0");
    (end, calls)
}

fn value(m: WorkerMsg) -> Value {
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

#[test]
fn file_handler_reads_in_and_writes_declared_out() {
    // A publish reads its input from `in/<name>`.
    let d = dirs();
    std::fs::write(d.input.join("talk.vtt"), VTT).unwrap();
    let v = value(run_one(&d, run_of("publish-vtt", "publish")));
    assert_eq!(
        v,
        json!({ "direction": "publish", "receipt": { "message": format!("{} bytes", VTT.len()) } })
    );

    // An export writes its declared outputs to `out/`, each with the size it declares.
    let d = dirs();
    let v = value(run_one(&d, run_of("export-edl", "export")));
    assert_eq!(
        v,
        json!({ "direction": "export", "files": [
            { "name": "cut.edl", "mediaType": "text/x-edl", "bytes": 11 },
            { "name": "Cut-2.EDL", "mediaType": "text/x-edl", "bytes": 11 },
        ] })
    );
    assert_eq!(
        std::fs::read(d.output.join("cut.edl")).unwrap(),
        b"TITLE: cut\n"
    );
    assert_eq!(
        std::fs::read(d.output.join("Cut-2.EDL")).unwrap(),
        b"TITLE: two\n"
    );
}

#[test]
fn import_handler_returns_tx() {
    let d = dirs();
    std::fs::write(d.input.join("talk.vtt"), VTT).unwrap();
    let v = value(run_one(&d, run_of("import-vtt", "import")));
    let r: FileResult = serde_json::from_value(v).unwrap();
    // As a command's tx is, it is stamped with this build's model schema.
    let FileResult::Import { tx } = r else {
        panic!("an import result")
    };
    assert!(tx.ops.is_empty());
    assert_eq!(tx.schema_version, Some(fin_core::model::SCHEMA_VERSION));
}

#[test]
fn input_is_checked_against_its_run() {
    let d = dirs();
    std::fs::write(d.input.join("talk.vtt"), format!("{VTT}more")).unwrap();
    let e = error(run_one(&d, run_of("import-vtt", "import")));
    assert_eq!(e.code, "PLUGIN_PROTOCOL");
    assert_eq!(e.details["reason"], "size");

    // A file short of its declared size is refused too (the read's own cap only stops a larger one).
    let d = dirs();
    std::fs::write(d.input.join("talk.vtt"), &VTT[..VTT.len() - 1]).unwrap();
    let e = error(run_one(&d, run_of("import-vtt", "import")));
    assert_eq!(e.code, "PLUGIN_PROTOCOL");
    assert_eq!(e.details["reason"], "size");

    // A run of the wrong direction carries no input to read.
    let d = dirs();
    let mut run = run_of("import-vtt", "import");
    run.as_object_mut().unwrap().remove("input");
    let e = error(run_one(&d, run));
    assert_eq!(e.code, "PLUGIN_PROTOCOL");
    assert_eq!(e.details["reason"], "params");
}

#[test]
fn results_and_outputs_are_checked_before_the_answer() {
    let d = dirs();
    let e = error(run_one(&d, run_of("wrong-direction", "export")));
    assert_eq!(e.code, "PLUGIN_OUTPUT_INVALID");
    assert_eq!(e.details["rule"], "direction");

    let e = error(run_one(&d, run_of("empty-export", "export")));
    assert_eq!(e.code, "PLUGIN_OUTPUT_INVALID");
    assert_eq!(e.details["rule"], "files");

    let e = error(run_one(&d, run_of("bad-name", "export")));
    assert_eq!(e.code, "PLUGIN_OUTPUT_INVALID");
    assert_eq!(e.details["reason"], "name");
    // `../x.edl` would land in the job's root, beside `in/` and `out/`: nothing was written.
    assert!(!d.root.path().join("x.edl").exists());
    assert_eq!(
        std::fs::read_dir(&d.output).unwrap().count(),
        0,
        "out/ is empty"
    );

    let e = error(run_one(&d, run_of("bad-extension", "export")));
    assert_eq!(e.code, "FILE_OUTPUT_INVALID");
    assert_eq!(e.details["reason"], "extension");
}

#[test]
fn unknown_command_is_plugin_error() {
    let d = dirs();
    let e = error(run_one(&d, run_of("missing", "export")));
    assert_eq!(e.code, "PLUGIN_PROTOCOL");
    assert_eq!(
        e.details,
        json!({ "reason": "unknownFileCommand", "command": "missing" })
    );
}

#[test]
fn a_plugin_without_file_commands_refuses_the_kind() {
    let d = dirs();
    let (mut host, thread) = start::<CommandsOnly>(&d);
    let h = host.hello();
    assert_eq!(h.kinds, [KindVersion::new("plugin.command", 1)]);
    host.send_start(&file_start(run_of("export-edl", "export"), json!([])));
    let (end, _) = host.serve(|c| panic!("no host call expected, got {c:?}"));
    let e = error(end);
    assert_eq!(e.code, "PLUGIN_PROTOCOL");
    assert_eq!(e.details["reason"], "kind");
    thread.join().unwrap();
}

#[test]
fn an_imports_tx_floor_goes_only_to_a_host_that_reads_it() {
    let tx_of = |command: &str, features: Value| {
        let d = dirs();
        std::fs::write(d.input.join("talk.vtt"), VTT).unwrap();
        let (end, _) = run_with(&d, run_of(command, "import"), features, |c| {
            panic!("no host call expected, got {c:?}")
        });
        let FileResult::Import { tx } = serde_json::from_value(value(end)).unwrap() else {
            panic!("an import result")
        };
        tx
    };
    let schema = fin_core::model::SCHEMA_VERSION;
    let reads_floor = json!(["wire:tx.minSchemaVersion"]);
    let with = tx_of("import-vtt", reads_floor.clone());
    assert_eq!(with.schema_version, Some(schema));
    assert_eq!(
        with.min_schema_version,
        fin_core::upgrade::floor_for(schema)
    );
    let without = tx_of("import-vtt", json!([]));
    assert_eq!(without.schema_version, Some(schema));
    assert_eq!(without.min_schema_version, None);

    // A floor the handler names is kept for a host that reads it and dropped for one that
    // does not (the floor of this build's schema is none yet, so the default above cannot tell).
    assert_eq!(
        tx_of("import-floor", reads_floor).min_schema_version,
        Some(1)
    );
    assert_eq!(tx_of("import-floor", json!([])).min_schema_version, None);
}

#[test]
fn snapshot_pages_are_pinned_to_the_runs_rev() {
    let project = serde_json::to_vec(
        &new_project("p1".into(), "Talk".into(), Rational::from_int(25)).unwrap(),
    )
    .unwrap();
    let pages = |rev: u64| {
        let project = project.clone();
        move |c: &Call| {
            assert_eq!(c.method, "project.snapshot");
            Ok(snapshot_page(&project, 100_000, asked_page(c), rev))
        }
    };
    let d = dirs();
    let (end, calls) = run_with(&d, run_of("snapshot-rev", "export"), json!([]), pages(3));
    assert_eq!(value(end)["direction"], "export");
    assert_eq!(calls.len(), 1);

    // The run's snapshot is rev 3: a page of another rev is refused.
    let d = dirs();
    let (end, _) = run_with(&d, run_of("snapshot-rev", "export"), json!([]), pages(4));
    let e = error(end);
    assert_eq!(e.code, "PLUGIN_PROTOCOL");
    assert_eq!(e.details["reason"], "snapshotRev");
    assert_eq!(
        (e.details["expected"].clone(), e.details["got"].clone()),
        (json!(3), json!(4))
    );
}
