//! The SDK adapter ([`fin_analyze::host_io`]) over the SDK's in-memory runtime and its test fake
//! host (plan 8C Task 26): the speech pipeline with synthetic engines served as a real cold
//! `plugin.analyze` job, and the progress rule of Task 12 (the ticker's reports reach the host
//! while the job's thread is blocked in a model call).
// The host's side writes the job's in/ and reads its out/ (crates/fin-analyze/clippy-allow.json).
#![allow(clippy::disallowed_methods)]

mod fake;
#[path = "../../fin-plugin-sdk/tests/support/mod.rs"]
mod sdk;

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use fake::{Signal, Synthetic};
use fin_analyze::host_io::HostIo;
use fin_analyze::speech::{self, CORRECTOR_NAME, Engines, Options};
use fin_core::analysis::Transcript;
use fin_jobs::worker::Channel;
use fin_jobs::{HostMsg, ProgressUnit, WorkerMsg};
use fin_plugin_api::protocol::handles::{Handle, root_env_name};
use fin_plugin_sdk::prelude::*;
use fin_plugin_sdk::roots::Roots;
use fin_plugin_sdk::runtime;
use fin_speech::assemble::AsrWord;
use fin_speech::verbalise::Lang;

/// The one job's gate: its first `asr` call blocks until the test sends on it.
static GATE: Mutex<Option<Receiver<()>>> = Mutex::new(None);
/// The ticker's interval in these rows.
const TICK: Duration = Duration::from_millis(50);

/// The synthetic engines with the first `asr` call held at the gate.
struct Gated {
    inner: Synthetic,
    gate: Option<Receiver<()>>,
}

impl Engines for Gated {
    fn vad(&mut self, samples: &[f32], first: bool) -> Result<Vec<f32>, PluginError> {
        self.inner.vad(samples, first)
    }

    fn detect_language(&mut self, speech: &[f32]) -> Result<String, PluginError> {
        self.inner.detect_language(speech)
    }

    fn asr(
        &mut self,
        lang: Lang,
        samples: &[f32],
        offset_ms: u64,
    ) -> Result<Vec<AsrWord>, PluginError> {
        if let Some(gate) = self.gate.take() {
            // Bounded, so a broken design fails the host's side instead of hanging the run.
            gate.recv_timeout(Duration::from_secs(30)).map_err(|_| {
                PluginError::new("ANALYSIS_FAILED", "the test never opened the gate")
            })?;
        }
        self.inner.asr(lang, samples, offset_ms)
    }

    fn align(&mut self, samples: &[f32]) -> Result<(Vec<f32>, usize), PluginError> {
        self.inner.align(samples)
    }
}

#[derive(Default)]
struct Speech;

impl Plugin for Speech {
    const ANALYZERS: bool = true;

    fn analyzer(&mut self, host: &Host, call: AnalyzerCall) -> Result<AnalyzeResult, PluginError> {
        let gate = GATE.lock().unwrap().take();
        let mut engines = Gated {
            inner: Synthetic::default(),
            gate,
        };
        let opts = Options {
            tick: TICK,
            ..Options::default()
        };
        speech::run(&mut HostIo::new(host), &mut engines, &call.run, opts)
    }
}

struct Job {
    _root: tempfile::TempDir,
    input: PathBuf,
    output: PathBuf,
    host: sdk::FakeHost,
    run: std::thread::JoinHandle<i32>,
}

/// The package folder the host grants as `pkg` (read only): the start model's file.
fn package() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/plugins/bundled/speech")
}

/// The `pkg` grant of the job's context, as the host sends it with the root above.
fn pkg_grant() -> Value {
    json!({ "pkg": { "kind": "dir", "access": "read" } })
}

fn start() -> Job {
    let root = tempfile::tempdir().unwrap();
    let (input, output) = (root.path().join("in"), root.path().join("out"));
    std::fs::create_dir(&input).unwrap();
    std::fs::create_dir(&output).unwrap();
    let roots = Roots::from_env([
        (root_env_name(&Handle::In), input.clone().into_os_string()),
        (root_env_name(&Handle::Out), output.clone().into_os_string()),
        (
            root_env_name(&Handle::Tmp),
            root.path().as_os_str().to_owned(),
        ),
        (root_env_name(&Handle::Pkg), package().into_os_string()),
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
    let run = std::thread::spawn(move || runtime::run_on_with::<Speech>(chan, false, roots));
    Job {
        _root: root,
        input,
        output,
        host: sdk::FakeHost::new(Box::new(in_w), Box::new(out_r)),
        run,
    }
}

/// `media.pcm` of `signal` into `in/`, as the host answers it.
fn pcm_reply(signal: &Signal, input: &Path, n: usize, params: &Value) -> Value {
    let r = &params["range"];
    let from = (r["fromMs"].as_u64().unwrap() * 16).min(signal.samples);
    let to = (r["toMs"].as_u64().unwrap() * 16).min(signal.samples);
    let bytes: Vec<u8> = (from..to)
        .flat_map(|i| signal.sample(i).to_le_bytes())
        .collect();
    let file = format!("pcm-{n}.f32");
    std::fs::write(input.join(&file), bytes).unwrap();
    json!({ "file": file, "rate": 16000, "channels": 1, "frames": to - from, "startSample": from })
}

#[test]
fn progress_reaches_the_host_while_the_job_thread_is_blocked() {
    let (open, gate) = mpsc::channel();
    *GATE.lock().unwrap() = Some(gate);
    let signal = Signal::new(3_000, &[(500, 2_500)]);
    let mut job = start();
    let h = job.host.hello();
    assert!(
        h.kinds
            .contains(&fin_jobs::KindVersion::new("plugin.analyze", 1))
    );
    let run = serde_json::to_value(fake::job(3_000, Some("en"), json!({}))).unwrap();
    job.host
        .send_start(&sdk::analyze_start("j1", run, pkg_grant(), json!({})));
    let mut calls = 0;
    // Reports of the `asr` phase while the first `asr` call is held, with when they came.
    let mut held: Vec<Instant> = Vec::new();
    let mut opened = false;
    let mut units = Vec::new();
    let result = loop {
        // A sink that queued reports for the job's thread sends nothing while it is held: this
        // wait fails instead of hanging.
        let m = job.host.recv_within(Duration::from_secs(10)).expect(
            "a message within 10 s: reports must reach the host while the job thread is blocked",
        );
        match m {
            WorkerMsg::Call { id, method, params } => {
                assert_eq!(method, "media.pcm");
                calls += 1;
                let value = pcm_reply(&signal, &job.input, calls, &params);
                job.host.send(&HostMsg::Reply {
                    id,
                    value: Some(value),
                    error: None,
                });
            }
            WorkerMsg::Progress(p) => {
                units.push((p.phase.clone().unwrap(), p.unit));
                if p.phase.as_deref() == Some("asr") && !opened {
                    held.push(Instant::now());
                    if held.len() == 6 {
                        open.send(()).unwrap();
                        opened = true;
                    }
                }
            }
            WorkerMsg::Result { value, .. } => break value,
            m => panic!("unexpected {m:?}"),
        }
    };
    assert!(opened, "the gate was opened by the reports");
    // The first is the stage's own report; the rest are the ticker's, at its cadence.
    for w in held.windows(2).skip(1) {
        assert!(
            w[1] - w[0] < TICK * 10,
            "a gap of {:?} between reports",
            w[1] - w[0]
        );
    }
    assert!(units.contains(&("vad".into(), ProgressUnit::Seconds)));
    assert!(units.contains(&("asr".into(), ProgressUnit::Items)));
    assert_eq!(job.run.join().unwrap(), 0);
    let r: AnalyzeResult = serde_json::from_value(result).unwrap();
    let a = &r.artifacts[0];
    let bytes = std::fs::read(job.output.join(&a.file)).unwrap();
    assert_eq!(
        (a.bytes, a.content_blake3.as_str()),
        (bytes.len() as u64, blake3::hash(&bytes).to_hex().as_str())
    );
    let t: Transcript = serde_json::from_slice(&bytes).unwrap();
    t.validate(3_000).unwrap();
    assert!(!t.words.is_empty());
    // The start model came from the package through the SDK's `pkg` handle.
    assert_eq!(t.models.corrector, CORRECTOR_NAME);

    // A job whose context grants no `pkg` cannot read the start model: it fails before any
    // `media.pcm` call, `ANALYSIS_FAILED {stage: boundary, reason: corrector}`. (In this test,
    // not its own: the engines' gate is one static.)
    let mut job = start();
    job.host.hello();
    let run = serde_json::to_value(fake::job(3_000, Some("en"), json!({}))).unwrap();
    job.host
        .send_start(&sdk::analyze_start("j2", run, json!({}), json!({})));
    let error = loop {
        match job.host.recv() {
            WorkerMsg::Error { error, .. } => break error,
            WorkerMsg::Call { method, .. } => panic!("no call expected, got {method}"),
            WorkerMsg::Progress(_) => {}
            m => panic!("unexpected {m:?}"),
        }
    };
    assert_eq!(error.code, "ANALYSIS_FAILED", "{error:?}");
    assert_eq!(
        (
            error.details["stage"].as_str(),
            error.details["reason"].as_str()
        ),
        (Some("boundary"), Some("corrector")),
        "{error:?}"
    );
    assert_eq!(job.run.join().unwrap(), 0);
}
