//! The SDK's analyzer entry (plan 8C Task 26) over in-memory pipes against the fake host
//! (`support`): `hello` names `plugin.analyze` v1, a cold job's `media.pcm` call and the read of
//! its `in/` file, progress from the job's thread and another, the artifact written to `out/`
//! with its declared size and BLAKE3, and the error contract (an unknown analyzer, the
//! analyzer's own error, a host refusal passed through, a bad output name). The expectations
//! are `tests/fixtures/analyzer-contract.json`'s, which the TypeScript SDK's
//! `test/analyzer.test.ts` answers too: both SDKs, one contract.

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

/// The contract both SDKs answer.
fn contract() -> Value {
    serde_json::from_str(include_str!("fixtures/analyzer-contract.json")).unwrap()
}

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
                let text = json!({ "bytes": bytes.len(), "frames": reply.frames }).to_string();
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
    run_patched(d, analyzer, &json!({}))
}

/// [`run_one`] with `patch`'s fields set on the run.
fn run_patched(
    d: &Dirs,
    analyzer: &str,
    patch: &Value,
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
    let mut job = analyze_run(analyzer, FP, 500);
    if let (Value::Object(r), Value::Object(p)) = (&mut job, patch) {
        r.extend(p.clone());
    }
    host.send_start(&analyze_start("j1", job, json!({}), json!({})));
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
    let c = contract();
    let rt = &c["roundTrip"];
    assert_eq!(
        (c["fingerprint"].as_str(), c["durationMs"].as_u64()),
        (Some(FP), Some(500))
    );
    let d = dirs();
    let (end, calls, progress) = run_one(&d, rt["analyzer"].as_str().unwrap());
    let value = match end {
        WorkerMsg::Result { value, .. } => value,
        m => panic!("a result, got {m:?}"),
    };
    let result: AnalyzeResult = serde_json::from_value(value).unwrap();
    result.check().unwrap();
    let want = &rt["artifact"];
    let text = want["text"].as_str().unwrap();
    let [a] = result.artifacts.as_slice() else {
        panic!("one artifact: {result:?}")
    };
    assert_eq!(
        a.kind.as_str(),
        want["kind"].as_str().unwrap(),
        "the run's artifact kind"
    );
    assert_eq!(
        (a.file.as_str(), a.bytes),
        (want["file"].as_str().unwrap(), text.len() as u64)
    );
    let written = std::fs::read(d.output.join(&a.file)).unwrap();
    assert_eq!(written, text.as_bytes(), "written whole, the declared size");
    assert_eq!(a.content_blake3, blake3::hash(&written).to_hex().as_str());
    assert_eq!(a.content_blake3, want["contentBlake3"].as_str().unwrap());
    let calls: Vec<_> = calls
        .iter()
        .map(|c| json!({ "method": c.method, "params": c.params }))
        .collect();
    assert_eq!(Value::Array(calls), rt["calls"]);
    // Numbers as `f64`, as the wire's `progress` holds them.
    let phases: Vec<_> = progress
        .iter()
        .map(|(_, p)| {
            assert_eq!(p.job, "j1");
            let unit = serde_json::to_value(p.unit).unwrap();
            (p.phase.clone().unwrap(), p.done, p.total, unit)
        })
        .collect();
    let want: Vec<_> = rt["progress"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            let phase = p["phase"].as_str().unwrap().to_owned();
            (
                phase,
                p["done"].as_f64().unwrap(),
                p["total"].as_f64(),
                p["unit"].clone(),
            )
        })
        .collect();
    assert_eq!(phases, want);
}

#[test]
fn analyzer_errors_keep_one_contract() {
    let d = dirs();
    for case in contract()["errors"].as_array().unwrap() {
        let analyzer = case["analyzer"].as_str().unwrap();
        let (end, calls, _) = run_patched(&d, analyzer, &case["run"]);
        let e = error(end);
        let want = &case["error"];
        let at = format!("{analyzer} {}", case["run"]);
        assert_eq!(calls.len() as u64, case["calls"].as_u64().unwrap(), "{at}");
        assert_eq!(e.code, want["code"], "{at}");
        assert_eq!(e.details, want["details"], "{at}");
        if let Some(m) = want["message"].as_str() {
            assert_eq!(e.message, m, "{at}");
        }
    }
    // The unknown analyzer's answer is the SDK's `unknown_analyzer`, the unknown command's and
    // hook's shape.
    assert_eq!(
        fin_plugin_sdk::analyzer::unknown_analyzer("missing"),
        PluginError::new(
            "PLUGIN_PROTOCOL",
            "the plugin does not implement the analyzer \"missing\""
        )
        .with("reason", "unknownAnalyzer")
        .with("analyzer", "missing")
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
    let text = contract()["roundTrip"]["artifact"]["text"].clone();
    assert_eq!(
        std::fs::read(d.output.join("artifact.json")).unwrap(),
        text.as_str().unwrap().as_bytes()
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
