//! The SDK's analyzer entry (plan 8C Task 26) over in-memory pipes against the fake host
//! (`support`): `hello` names `plugin.analyze` v1, a cold job's `media.pcm` call and the read of
//! its `in/` file, progress from the job's thread and another, the artifact written to `out/`
//! with its declared size and BLAKE3, and the error contract (an unknown analyzer, the
//! analyzer's own error, a host refusal passed through, a bad output name).

mod support;

use std::path::Path;
use std::thread::JoinHandle;

use fin_jobs::worker::Channel;
use fin_jobs::{JobError, KindVersion, ProgressUnit, WorkerMsg};
use fin_plugin_api::protocol::calls_analysis::{MediaPcm, MsRange};
use fin_plugin_api::protocol::handles::{Handle, root_env_name};
use fin_plugin_sdk::prelude::*;
use fin_plugin_sdk::roots::Roots;
use fin_plugin_sdk::runtime;
use support::*;

const FP: &str = "fp-echo";

#[derive(Default)]
struct Analyzers;

impl Plugin for Analyzers {
    const ANALYZERS: bool = true;

    fn analyzer(&mut self, host: &Host, call: AnalyzerCall) -> Result<AnalyzeResult, PluginError> {
        match call.analyzer() {
            "echo" => {
                let req = MediaPcm {
                    fingerprint: Some(call.run.input.fingerprint.clone()),
                    asset: None,
                    range: Some(MsRange {
                        from_ms: 0,
                        to_ms: call.run.input.duration_ms,
                    }),
                    rate: 16_000,
                    channels: 1,
                };
                let reply = host.media_pcm(&req)?;
                let bytes = host.read_whole("in", &reply.file, reply.frames * 4)?;
                host.progress(1.0, Some(2.0), ProgressUnit::Items, Some("read"));
                let sink = host.progress_sink();
                std::thread::spawn(move || {
                    sink.send(2.0, Some(2.0), ProgressUnit::Items, Some("other"));
                })
                .join()
                .unwrap();
                let text = json!({ "frames": reply.frames, "bytes": bytes.len() }).to_string();
                let a = call.artifact(host, "artifact.json", text.as_bytes())?;
                Ok(AnalyzeResult { artifacts: vec![a] })
            }
            "fails" => {
                let mut e =
                    PluginError::new("ANALYSIS_FAILED", "the model broke").with("stage", "asr");
                e.fix = Some("try again".into());
                Err(e)
            }
            "pcm" => {
                let req = MediaPcm {
                    fingerprint: Some("other".into()),
                    asset: None,
                    range: None,
                    rate: 16_000,
                    channels: 1,
                };
                host.media_pcm(&req)?;
                Ok(AnalyzeResult { artifacts: vec![] })
            }
            "bad-pcm" => {
                let req = MediaPcm {
                    fingerprint: Some(FP.into()),
                    asset: Some("a1".into()),
                    range: None,
                    rate: 16_000,
                    channels: 1,
                };
                host.media_pcm(&req)?;
                Ok(AnalyzeResult { artifacts: vec![] })
            }
            "over-cap" => {
                let reply = host.media_pcm(&MediaPcm {
                    fingerprint: Some(FP.into()),
                    asset: None,
                    range: Some(MsRange {
                        from_ms: 0,
                        to_ms: 500,
                    }),
                    rate: 16_000,
                    channels: 1,
                })?;
                host.read_whole("in", &reply.file, reply.frames * 4 - 1)?;
                Ok(AnalyzeResult { artifacts: vec![] })
            }
            "bad-name" => {
                call.artifact(host, "../artifact.json", b"{}")?;
                Ok(AnalyzeResult { artifacts: vec![] })
            }
            _ => Err(call.unknown()),
        }
    }
}

#[derive(Default)]
struct CommandsOnly;

impl Plugin for CommandsOnly {}

struct Dirs {
    _root: tempfile::TempDir,
    input: std::path::PathBuf,
    output: std::path::PathBuf,
}

fn dirs() -> Dirs {
    let root = tempfile::tempdir().unwrap();
    let input = root.path().join("in");
    let output = root.path().join("out");
    std::fs::create_dir(&input).unwrap();
    std::fs::create_dir(&output).unwrap();
    Dirs {
        _root: root,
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
            d.input.clone().into_os_string(),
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

/// Answers `media.pcm` as the host does for the run's fingerprint: the range's frames of a
/// sine written to `in/pcm-<n>.f32`; any other fingerprint is a miss.
fn serve_pcm(input: &Path) -> impl FnMut(&Call) -> Result<Value, JobError> + '_ {
    let mut n = 0;
    move |call| {
        assert_eq!(call.method, "media.pcm");
        if call.params["fingerprint"] != FP {
            return Err(JobError::new("ARTIFACT_NOT_FOUND", "no such input")
                .with_details(json!({ "fingerprint": call.params["fingerprint"] })));
        }
        n += 1;
        let r = &call.params["range"];
        let from = r["fromMs"].as_u64().unwrap() * 16;
        let to = r["toMs"].as_u64().unwrap() * 16;
        let file = format!("pcm-{n}.f32");
        std::fs::write(input.join(&file), sine(from, to - from)).unwrap();
        Ok(
            json!({ "file": file, "rate": 16000, "channels": 1, "frames": to - from, "startSample": from }),
        )
    }
}

/// Runs one cold analyze job of `analyzer`; its end, calls and progress.
fn run_one(
    d: &Dirs,
    analyzer: &str,
) -> (
    WorkerMsg,
    Vec<Call>,
    Vec<(std::time::Instant, fin_jobs::Progress)>,
) {
    let (mut host, run) = start::<Analyzers>(d);
    let h = host.hello();
    assert_eq!(
        h.kinds,
        [
            KindVersion::new("plugin.command", 1),
            KindVersion::new("plugin.analyze", 1)
        ]
    );
    host.send_start(&analyze_start(
        "j1",
        analyze_run(analyzer, FP, 500),
        json!({}),
        json!({}),
    ));
    let out = host.serve_all(serve_pcm(&d.input));
    assert_eq!(run.join().unwrap(), 0, "a cold analyzer exits 0");
    out
}

fn error(m: WorkerMsg) -> JobError {
    match m {
        WorkerMsg::Error { error, .. } => error,
        m => panic!("an error, got {m:?}"),
    }
}

#[test]
fn sdk_analyzer_round_trip() {
    let d = dirs();
    let (end, calls, progress) = run_one(&d, "echo");
    let value = match end {
        WorkerMsg::Result { value, .. } => value,
        m => panic!("a result, got {m:?}"),
    };
    let result: AnalyzeResult = serde_json::from_value(value).unwrap();
    result.check().unwrap();
    let text = json!({ "frames": 8000, "bytes": 32000 }).to_string();
    let a = &result.artifacts[0];
    assert_eq!(result.artifacts.len(), 1);
    assert_eq!(a.kind.as_str(), "transcript", "the run's artifact kind");
    assert_eq!(
        (a.file.as_str(), a.bytes),
        ("artifact.json", text.len() as u64)
    );
    let written = std::fs::read(d.output.join("artifact.json")).unwrap();
    assert_eq!(written, text.as_bytes(), "written whole, the declared size");
    assert_eq!(a.content_blake3, blake3::hash(&written).to_hex().as_str());
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].params,
        json!({ "fingerprint": FP, "range": { "fromMs": 0, "toMs": 500 }, "rate": 16000, "channels": 1 })
    );
    let phases: Vec<_> = progress
        .iter()
        .map(|(_, p)| {
            (
                p.job.as_str(),
                p.phase.clone().unwrap(),
                p.done,
                p.total,
                p.unit,
            )
        })
        .collect();
    assert_eq!(
        phases,
        [
            ("j1", "read".into(), 1.0, Some(2.0), ProgressUnit::Items),
            ("j1", "other".into(), 2.0, Some(2.0), ProgressUnit::Items)
        ]
    );
}

#[test]
fn analyzer_errors_keep_one_contract() {
    // An analyzer the code lacks: the unknown command's and hook's shape.
    let d = dirs();
    let e = error(run_one(&d, "missing").0);
    assert_eq!(e.code, "PLUGIN_PROTOCOL");
    assert_eq!(
        e.details,
        json!({ "reason": "unknownAnalyzer", "analyzer": "missing" })
    );
    assert_eq!(
        fin_plugin_sdk::analyzer::unknown_analyzer("missing"),
        PluginError::new("PLUGIN_PROTOCOL", e.message.clone())
            .with("reason", "unknownAnalyzer")
            .with("analyzer", "missing")
    );
    // The analyzer's own error: code, message, details and fix as `details.fix`.
    let e = error(run_one(&d, "fails").0);
    assert_eq!(
        (e.code.as_str(), e.message.as_str()),
        ("ANALYSIS_FAILED", "the model broke")
    );
    assert_eq!(e.details, json!({ "stage": "asr", "fix": "try again" }));
    // A host refusal of `media.pcm` arrives as the host sent it.
    let e = error(run_one(&d, "pcm").0);
    assert_eq!(e.code, "ARTIFACT_NOT_FOUND");
    assert_eq!(e.details, json!({ "fingerprint": "other" }));
    // A malformed request is refused before anything is sent.
    let (end, calls, _) = run_one(&d, "bad-pcm");
    let e = error(end);
    assert!(calls.is_empty());
    assert_eq!(e.code, "PLUGIN_PROTOCOL");
    assert_eq!(
        e.details,
        json!({ "reason": "params", "method": "media.pcm" })
    );
    // A file over the read's cap.
    let e = error(run_one(&d, "over-cap").0);
    assert_eq!(e.code, "PLUGIN_PROTOCOL");
    assert_eq!(
        e.details,
        json!({ "reason": "size", "handle": "in", "path": "pcm-1.f32", "cap": 31_999 })
    );
    // An output that is not a plain name.
    let e = error(run_one(&d, "bad-name").0);
    assert_eq!(e.code, "PLUGIN_OUTPUT_INVALID");
    assert_eq!(
        e.details,
        json!({ "reason": "name", "file": "../artifact.json" })
    );
}

#[test]
fn an_earlier_output_or_a_link_is_replaced_never_followed() {
    let d = dirs();
    std::fs::write(
        d.output.join("artifact.json"),
        b"an earlier attempt's, longer",
    )
    .unwrap();
    let (end, _, _) = run_one(&d, "echo");
    assert!(matches!(end, WorkerMsg::Result { .. }), "{end:?}");
    let text = json!({ "frames": 8000, "bytes": 32000 }).to_string();
    assert_eq!(
        std::fs::read(d.output.join("artifact.json")).unwrap(),
        text.as_bytes()
    );
    #[cfg(unix)]
    {
        let d = dirs();
        let away = d.input.join("away.json");
        std::fs::write(&away, b"not the plugin's").unwrap();
        std::os::unix::fs::symlink(&away, d.output.join("artifact.json")).unwrap();
        // The link itself is replaced; what it pointed to is untouched.
        let (end, _, _) = run_one(&d, "echo");
        assert!(matches!(end, WorkerMsg::Result { .. }), "{end:?}");
        assert_eq!(std::fs::read(&away).unwrap(), b"not the plugin's");
        let meta = std::fs::symlink_metadata(d.output.join("artifact.json")).unwrap();
        assert!(meta.is_file(), "a regular file in the link's place");
    }
}

#[test]
fn a_plugin_without_analyzers_refuses_the_kind() {
    let d = dirs();
    let (mut host, run) = start::<CommandsOnly>(&d);
    assert_eq!(host.hello().kinds, [KindVersion::new("plugin.command", 1)]);
    host.send_start(&analyze_start(
        "j1",
        analyze_run("echo", FP, 500),
        json!({}),
        json!({}),
    ));
    let (end, calls) = host.serve(unanswered);
    assert!(calls.is_empty());
    let e = error(end);
    assert_eq!(e.code, "PLUGIN_PROTOCOL");
    assert_eq!(
        e.details,
        json!({ "reason": "kind", "kind": "plugin.analyze" })
    );
    run.join().unwrap();
    assert_eq!(
        runtime::kinds_of(true, true),
        [
            KindVersion::new("plugin.command", 1),
            KindVersion::new("plugin.hook", 1),
            KindVersion::new("plugin.analyze", 1)
        ]
    );
}
