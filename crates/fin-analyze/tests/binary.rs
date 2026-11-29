//! The real `fin-analyze` binary (cargo's build of this package) as a cold plugin process
//! against the SDK's test fake host (plan 8C Task 26): `hello` names `plugin.analyze` v1, the
//! SDK's error contract for an analyzer it lacks and for a job without the runtime, and, on the
//! real models (`FIN_REQUIRE_MODELS`), a fixture clip transcribed through `media.pcm`, the start
//! model read under `pkg` and `out/` to the same bytes as the pipeline run in process.
// The host's side writes the job's in/ and reads its out/ (crates/fin-analyze/clippy-allow.json).
#![allow(clippy::disallowed_methods)]

#[path = "../../fin-plugin-sdk/tests/support/mod.rs"]
mod sdk;
mod support;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use fin_analyze::engines::OnnxEngines;
use fin_analyze::speech::{self, CORRECTOR_NAME, OUTPUT, Options};
use fin_jobs::{JobError, KindVersion, WorkerMsg};
use fin_plugin_api::protocol::handles::{Handle, root_env_name};
use fin_plugin_api::protocol::{AnalyzeResult, ModelPath};
use serde_json::{Value, json};

struct Proc {
    _root: tempfile::TempDir,
    input: PathBuf,
    output: PathBuf,
    host: sdk::FakeHost,
    child: Child,
}

/// The binary started cold as the host starts it: the handles' roots and ONNX Runtime's
/// telemetry switch in its environment, nothing else.
fn spawn(roots: &[(String, PathBuf)]) -> Proc {
    let root = tempfile::tempdir().unwrap();
    let (input, output) = (root.path().join("in"), root.path().join("out"));
    std::fs::create_dir(&input).unwrap();
    std::fs::create_dir(&output).unwrap();
    let mut env: Vec<(OsString, OsString)> = vec![
        (root_env_name(&Handle::In).into(), input.clone().into()),
        (root_env_name(&Handle::Out).into(), output.clone().into()),
        (root_env_name(&Handle::Tmp).into(), root.path().into()),
        ("ORT_DISABLE_TELEMETRY".into(), "1".into()),
    ];
    for (h, p) in roots {
        let handle: Handle = h.parse().unwrap();
        env.push((root_env_name(&handle).into(), p.clone().into()));
    }
    let mut child = Command::new(env!("CARGO_BIN_EXE_fin-analyze"))
        .env_clear()
        .envs(env)
        .current_dir(root.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let host = sdk::FakeHost::new(
        Box::new(child.stdin.take().unwrap()),
        Box::new(child.stdout.take().unwrap()),
    );
    Proc {
        _root: root,
        input,
        output,
        host,
        child,
    }
}

fn error(m: WorkerMsg) -> JobError {
    match m {
        WorkerMsg::Error { error, .. } => error,
        m => panic!("an error, got {m:?}"),
    }
}

/// Serves `media.pcm` from `samples` into `in/` as the host does (a range that starts at or
/// past the end is `INVALID_REQUEST {reason: pastEnd}`).
fn pcm(samples: &[f32], input: &Path) -> impl FnMut(&sdk::Call) -> Result<Value, JobError> {
    let (samples, input) = (samples.to_vec(), input.to_path_buf());
    let mut n = 0;
    move |call| {
        assert_eq!(call.method, "media.pcm");
        let r = &call.params["range"];
        let len = samples.len() as u64;
        let from = r["fromMs"].as_u64().unwrap() * 16;
        if from >= len {
            return Err(
                JobError::new("INVALID_REQUEST", "the range starts past the end")
                    .with_details(json!({ "reason": "pastEnd" })),
            );
        }
        let to = (r["toMs"].as_u64().unwrap() * 16).min(len);
        n += 1;
        let file = format!("pcm-{n}.f32");
        let bytes: Vec<u8> = samples[from as usize..to as usize]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        std::fs::write(input.join(&file), bytes).unwrap();
        Ok(
            json!({ "file": file, "rate": 16000, "channels": 1, "frames": to - from, "startSample": from }),
        )
    }
}

#[test]
fn binary_serves_plugin_analyze() {
    // An analyzer the binary lacks: the SDK's contract.
    let mut p = spawn(&[]);
    let h = p.host.hello();
    assert_eq!(
        h.kinds,
        [
            KindVersion::new("plugin.command", 1),
            KindVersion::new("plugin.analyze", 1)
        ]
    );
    p.host.send_start(&sdk::analyze_start(
        "j1",
        sdk::analyze_run("scenes", "fp", 1_000),
        json!({}),
        json!({}),
    ));
    let (end, calls) = p.host.serve(sdk::unanswered);
    assert!(calls.is_empty());
    let e = error(end);
    assert_eq!(e.code, "PLUGIN_PROTOCOL");
    assert_eq!(
        e.details,
        json!({ "reason": "unknownAnalyzer", "analyzer": "scenes" })
    );
    assert!(p.child.wait().unwrap().success(), "a cold job exits 0");

    // `speech` with no ONNX Runtime handle: the SDK's runtime refusal, before any call.
    let mut p = spawn(&[]);
    p.host.hello();
    p.host.send_start(&sdk::analyze_start(
        "j2",
        sdk::analyze_run("speech", "fp", 1_000),
        json!({}),
        json!({}),
    ));
    let (end, calls) = p.host.serve(sdk::unanswered);
    assert!(calls.is_empty());
    let e = error(end);
    assert_eq!(e.code, "ANALYSIS_FAILED", "{e:?}");
    assert_eq!(e.details["stage"], "runtime", "{e:?}");
    assert!(p.child.wait().unwrap().success());
}

#[test]
fn binary_transcribes_a_fixture_clip_through_the_fake_host() {
    let Some(env) = support::env() else { return };
    let Some(clips) = support::clips() else {
        return;
    };
    let (_, samples) = clips.into_iter().next().unwrap();
    let duration_ms = (samples.len() as u64).div_ceil(16);
    let models: Vec<ModelPath> = env.models.values().cloned().collect();
    let shas: Vec<&str> = models.iter().map(|m| m.sha256.as_str()).collect();
    let mut run = sdk::analyze_run("speech", "fp-clip", duration_ms);
    run["input"]["language"] = json!("en");
    run["recipe"]["spec"]["models"] = json!(shas);
    run["models"] = serde_json::to_value(&models).unwrap();

    // The pipeline in process, over the same input and models.
    let mut io = support::StoreIo::new(env, samples.clone());
    let mut engines = OnnxEngines::new(env.models(), &models);
    engines.load_vocabularies(&mut io).unwrap();
    let job = serde_json::from_value(run.clone()).unwrap();
    speech::run(&mut io, &mut engines, &job, Options::default()).unwrap();
    let in_process = io.outputs[OUTPUT].clone();

    // The binary, cold, with the model and runtime handles a host with models grants.
    let mut p = spawn(&env.root_dirs);
    p.host.hello();
    let handles = serde_json::to_value(&env.handles).unwrap();
    let runtimes = json!({ "runtimes": { "onnxruntime": { "version": env.version } } });
    p.host
        .send_start(&sdk::analyze_start("j1", run, handles, runtimes));
    let (end, _, progress) = p.host.serve_all(pcm(&samples, &p.input));
    let value = match end {
        WorkerMsg::Result { value, .. } => value,
        m => panic!("a result, got {m:?}"),
    };
    assert!(p.child.wait().unwrap().success());
    let r: AnalyzeResult = serde_json::from_value(value).unwrap();
    r.check().unwrap();
    assert_eq!(r.artifacts.len(), 1);
    let a = &r.artifacts[0];
    let bytes = std::fs::read(p.output.join(&a.file)).unwrap();
    assert_eq!(a.file, OUTPUT);
    assert_eq!(a.bytes, bytes.len() as u64);
    assert_eq!(a.content_blake3, blake3::hash(&bytes).to_hex().as_str());
    assert_eq!(
        String::from_utf8_lossy(&bytes),
        String::from_utf8_lossy(&in_process),
        "the binary's transcript is the in-process pipeline's"
    );
    // The binary read the start model through the SDK's `pkg` handle (the package folder the
    // host grants), as a job does.
    let t: fin_core::analysis::Transcript = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(t.models.corrector, CORRECTOR_NAME);
    let phases: std::collections::BTreeSet<_> = progress
        .iter()
        .filter_map(|(_, p)| p.phase.clone())
        .collect();
    assert!(
        phases.contains("vad") && phases.contains("asr"),
        "{phases:?}"
    );
}
