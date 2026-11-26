//! The four models' sessions on the pinned runtime (plan 8C Task 11; Decision A1): shapes, frame
//! rates, bit-equal repeats on one machine, and the A1 fixture tolerances against the committed
//! reference (`tests/data/a1-reference.json`: our own output on Linux x64; identical text,
//! times within ±10 ms; Task 27 re-checks it on macOS and Windows).
//!
//! Every row needs `FIN_MODELS_DIR` and the runtime ([`support`]); the A1 rows also the fixture
//! clips. `FIN_A1_BLESS=1` rewrites the reference, on Linux x64 only.
//!
//! The decode glue of [`a1_outputs`] is test-only: Task 12 builds the analyzer's pipeline and
//! points this row at it, against the same reference.

// The committed reference by path (crates/fin-analyze/clippy-allow.json).
#![allow(clippy::disallowed_methods)]

mod support;

use std::collections::BTreeMap;

use fin_analyze::onnx_sessions::{Aligner, Parakeet, Vad, Whisper};
use fin_core::CoreError;
use fin_plugin_api::protocol::PluginError;
use fin_speech::features::{parakeet, whisper as wfeat};
use fin_speech::verbalise::Lang;
use fin_speech::{ctc, normalise, tdt, vad, whisper};
use serde::{Deserialize, Serialize};
use support::Env;

const SILERO: &str = "silero-vad";
const PARAKEET: &str = "parakeet-tdt-0.6b-v2";
const WHISPER: &str = "whisper-large-v3-turbo";
const WAV2VEC2: &str = "wav2vec2-base-960h";

fn tone(seconds: usize) -> Vec<f32> {
    (0..16_000 * seconds)
        .map(|i| 0.5 * (2.0 * std::f64::consts::PI * 440.0 * i as f64 / 16_000.0).sin() as f32)
        .collect()
}

fn core(e: PluginError) -> CoreError {
    CoreError::new("ANALYSIS_FAILED", format!("{}: {}", e.code, e.message))
}

#[test]
fn silero_probs_on_tone_and_silence() {
    let Some(env) = support::env() else { return };
    let mut v = Vad::open(&env.models(), env.model(SILERO)).unwrap();
    // 1.5 s: 47 windows, the last one zero-padded.
    let silence = vec![0f32; 24_000];
    let p = v.probs(&silence).unwrap();
    assert_eq!(p.len() as u64, vad::windows_for_samples(24_000));
    assert!(p.iter().all(|&x| x < 0.1), "silence: {p:?}");
    let t = v.probs(&tone(2)).unwrap();
    assert_eq!(t.len() as u64, vad::windows_for_samples(32_000));
    assert!(t.iter().all(|&x| (0.0..=1.0).contains(&x)), "tone: {t:?}");
    // Each call starts from a fresh state.
    assert_eq!(v.probs(&silence).unwrap(), p);
    // Speech, when the clips are here, is heard.
    if let Some(clips) = support::clips() {
        let s = v.probs(&clips[0].1).unwrap();
        assert!(s.iter().any(|&x| x > 0.9), "speech never above 0.9");
    }
}

#[test]
fn parakeet_encoder_shapes() {
    let Some(env) = support::env() else { return };
    let mut p = Parakeet::open(&env.models(), env.model(PARAKEET)).unwrap();
    let mel = parakeet::FrontEnd::new().log_mel(&tone(2));
    assert_eq!(mel.n_mels, 128);
    let enc = p.encode(&mel).unwrap();
    assert_eq!(enc.dim, Parakeet::DIM);
    // 8× subsampling: 80 ms frames (tdt::FRAME_MS).
    assert_eq!(
        enc.frames,
        mel.n_frames.div_ceil(8),
        "{} mel frames",
        mel.n_frames
    );
    assert_eq!(enc.data.len(), enc.frames * enc.dim);
    let vocab = tdt_vocab(env);
    let out = p
        .joint(
            &enc,
            0,
            vocab.blank(),
            &Parakeet::initial_state(),
            vocab.blank(),
            5,
        )
        .unwrap();
    assert_eq!(out.token_logits.len(), 1025);
    assert_eq!(out.duration_logits.len(), tdt::DURATIONS.len());
    assert_ne!(out.state, Parakeet::initial_state());
}

#[test]
fn whisper_encoder_decoder_shapes() {
    let Some(env) = support::env() else { return };
    let mut w = Whisper::open(&env.models(), env.model(WHISPER)).unwrap();
    let mel = wfeat::FrontEnd::new().log_mel_chunk(&tone(2));
    assert_eq!((mel.n_mels, mel.n_frames), (128, wfeat::N_FRAMES));
    w.encode(&mel).unwrap();
    let vocab = whisper_vocab(env);
    let prompt = vocab.prompt(Lang::En).unwrap();
    let first = w.logits(&prompt).unwrap();
    assert_eq!(first.len(), 51_866);
    assert_eq!(first.len(), vocab.len());
    // The cache: one more token fed alone equals the whole sequence fed again.
    let mut longer = prompt.clone();
    longer.push(400);
    let cached = w.logits(&longer).unwrap();
    w.encode(&mel).unwrap();
    let fresh = w.logits(&longer).unwrap();
    let diff = cached
        .iter()
        .zip(&fresh)
        .map(|(a, b)| (a - b).abs())
        .fold(0f32, f32::max);
    assert!(diff < 1e-3, "cached and fresh logits differ by {diff}");
}

#[test]
fn wav2vec2_logits_shape_and_frame_rate() {
    let Some(env) = support::env() else { return };
    let mut a = Aligner::open(&env.models(), env.model(WAV2VEC2)).unwrap();
    for seconds in [1usize, 2, 3] {
        let n = 16_000 * seconds;
        let (logits, frames) = a.logits(&tone(seconds)).unwrap();
        // 20 ms frames, 50 a second, less the receptive field's one.
        assert_eq!(frames as u64, ctc::frames_for_samples(n as u64));
        assert_eq!(frames, 50 * seconds - 1);
        assert_eq!(logits.len(), frames * ctc::VOCAB_LEN);
    }
}

#[test]
fn a1_same_output_twice() {
    let Some(env) = support::env() else { return };
    let m = env.models();
    let input = tone(2);
    let mut v = Vad::open(&m, env.model(SILERO)).unwrap();
    assert_eq!(
        bits(&v.probs(&input).unwrap()),
        bits(&v.probs(&input).unwrap())
    );
    let mut a = Aligner::open(&m, env.model(WAV2VEC2)).unwrap();
    assert_eq!(
        bits(&a.logits(&input).unwrap().0),
        bits(&a.logits(&input).unwrap().0)
    );
    let mut p = Parakeet::open(&m, env.model(PARAKEET)).unwrap();
    let mel = parakeet::FrontEnd::new().log_mel(&input);
    assert_eq!(
        bits(&p.encode(&mel).unwrap().data),
        bits(&p.encode(&mel).unwrap().data)
    );
    let mut w = Whisper::open(&m, env.model(WHISPER)).unwrap();
    let vocab = whisper_vocab(env);
    let prompt = vocab.prompt(Lang::En).unwrap();
    let wmel = wfeat::FrontEnd::new().log_mel_chunk(&input);
    w.encode(&wmel).unwrap();
    let once = w.logits(&prompt).unwrap();
    w.encode(&wmel).unwrap();
    assert_eq!(bits(&once), bits(&w.logits(&prompt).unwrap()));
}

fn bits(v: &[f32]) -> Vec<u32> {
    v.iter().map(|x| x.to_bits()).collect()
}

fn tdt_vocab(env: &Env) -> tdt::Vocab {
    let text = String::from_utf8(env.read(PARAKEET, "tokenizer.vocab")).unwrap();
    let pieces: Vec<&str> = text
        .lines()
        .map(|l| l.split('\t').next().unwrap())
        .collect();
    tdt::Vocab::new(&pieces)
}

fn whisper_vocab(env: &Env) -> whisper::Vocab {
    let ids = |file: &str| -> Vec<String> {
        let map: BTreeMap<String, u32> = serde_json::from_slice(&env.read(WHISPER, file)).unwrap();
        let mut v: Vec<(u32, String)> = map.into_iter().map(|(k, i)| (i, k)).collect();
        v.sort();
        v.into_iter().map(|(_, k)| k).collect()
    };
    let normal = ids("vocab.json");
    let specials: Vec<String> = ids("added_tokens.json")
        .into_iter()
        .filter(|k| !normal.contains(k))
        .collect();
    whisper::Vocab::new(&normal, &specials).unwrap()
}

// --- A1 ---

/// One clip's outputs: what A1 compares across machines.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ClipOut {
    /// Silero's speech regions, ms.
    vad: Vec<[u64; 2]>,
    /// Parakeet's text and its words' own times.
    parakeet_text: String,
    parakeet_times: Vec<[u64; 2]>,
    /// Whisper's text, English forced.
    whisper_text: String,
    /// wav2vec2's CTC times of Parakeet's words (`null`: not aligned).
    aligned: Vec<Option<[u64; 2]>>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Reference {
    note: String,
    clips: BTreeMap<String, ClipOut>,
}

fn a1_outputs(env: &Env, samples: &[f32]) -> ClipOut {
    let m = env.models();
    let n = samples.len() as u64;
    // VAD.
    let probs = Vad::open(&m, env.model(SILERO))
        .unwrap()
        .probs(samples)
        .unwrap();
    let regions = vad::regions(&probs, n, &vad::VadParams::default()).unwrap();
    // Parakeet: the whole clip (each fixture is under 30 s, one chunk).
    let mut p = Parakeet::open(&m, env.model(PARAKEET)).unwrap();
    let enc = p
        .encode(&parakeet::FrontEnd::new().log_mel(samples))
        .unwrap();
    let vocab = tdt_vocab(env);
    let blank = vocab.blank();
    let config = tdt::TdtConfig {
        blank,
        durations: &tdt::DURATIONS,
        max_symbols: tdt::MAX_SYMBOLS,
    };
    let mut joint = |frame: usize, last: u32, state: &_| {
        p.joint(&enc, frame, last, state, blank, tdt::DURATIONS.len())
            .map_err(core)
    };
    let tokens = tdt::greedy(enc.frames, Parakeet::initial_state(), &config, &mut joint).unwrap();
    let words = tdt::words(&tokens, &vocab, 0).unwrap();
    let parakeet_text = words
        .iter()
        .map(|w| w.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let parakeet_times = words
        .iter()
        .map(|w| w.time.map(|t| [t.start_ms, t.end_ms]).unwrap())
        .collect();
    // Whisper over the first 30 s, English forced.
    let mut w = Whisper::open(&m, env.model(WHISPER)).unwrap();
    w.encode(&wfeat::FrontEnd::new().log_mel_chunk(samples))
        .unwrap();
    let wv = whisper_vocab(env);
    let prompt = wv.prompt(Lang::En).unwrap();
    let mut decoder = |seq: &[u32]| w.logits(seq).map_err(core);
    let decoded = whisper::greedy(&wv, &prompt, &mut decoder).unwrap();
    let whisper_text = whisper::words(&wv, &decoded)
        .iter()
        .map(|w| w.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    // wav2vec2 over the clip as one chunk.
    let texts: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
    let spoken = normalise::align_words(Lang::En, &texts);
    let chunk = ctc::Chunk {
        start_ms: 0,
        end_ms: vad::duration_ms(n),
    };
    let window = ctc::windows(&[chunk], n).unwrap()[0];
    let feed = &samples[window.start_sample() as usize..window.end_sample() as usize];
    let (logits, frames) = Aligner::open(&m, env.model(WAV2VEC2))
        .unwrap()
        .logits(feed)
        .unwrap();
    let lp = ctc::LogProbs::from_logits(&logits, frames).unwrap();
    let letters: Vec<&str> = spoken.iter().map(|w| w.text.as_str()).collect();
    let aligned = ctc::align_chunk(&window, &lp, &letters).unwrap();
    ClipOut {
        vad: regions.iter().map(|r| [r.start_ms, r.end_ms]).collect(),
        parakeet_text,
        parakeet_times,
        whisper_text,
        aligned: aligned
            .times
            .iter()
            .map(|t| t.map(|t| [t.start_ms, t.end_ms]))
            .collect(),
    }
}

const TOLERANCE_MS: u64 = 10;

fn close(what: &str, got: &[[u64; 2]], want: &[[u64; 2]]) {
    assert_eq!(got.len(), want.len(), "{what}: {got:?} against {want:?}");
    for (g, w) in got.iter().zip(want) {
        for k in 0..2 {
            assert!(
                g[k].abs_diff(w[k]) <= TOLERANCE_MS,
                "{what}: {g:?} against {w:?}"
            );
        }
    }
}

#[test]
fn a1_fixture_tolerances() {
    let Some(env) = support::env() else { return };
    let Some(clips) = support::clips() else {
        return;
    };
    let path = support::repo().join("crates/fin-analyze/tests/data/a1-reference.json");
    let got: BTreeMap<String, ClipOut> = clips
        .iter()
        .map(|(id, s)| (id.clone(), a1_outputs(env, s)))
        .collect();
    if std::env::var_os("FIN_A1_BLESS").is_some_and(|v| v == "1") {
        assert!(
            cfg!(all(target_os = "linux", target_arch = "x86_64")),
            "the A1 reference is Linux x64 output: bless it there"
        );
        let r = Reference {
            note: "8C Task 11, Decision A1: the four models' outputs on the speech fixture clips (testdata/speech-fixtures.json), made on Linux x64 with the pinned ONNX Runtime and models; other OSes must give the same text and times within 10 ms. Rewritten with FIN_A1_BLESS=1 on Linux x64 only.".into(),
            clips: got,
        };
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, serde_json::to_string_pretty(&r).unwrap() + "\n").unwrap();
        return;
    }
    let want: Reference = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(
        got.keys().collect::<Vec<_>>(),
        want.clips.keys().collect::<Vec<_>>()
    );
    for (id, g) in &got {
        let w = &want.clips[id];
        assert_eq!(g.parakeet_text, w.parakeet_text, "{id}");
        assert_eq!(g.whisper_text, w.whisper_text, "{id}");
        close(&format!("{id} vad"), &g.vad, &w.vad);
        close(
            &format!("{id} parakeet"),
            &g.parakeet_times,
            &w.parakeet_times,
        );
        assert_eq!(
            g.aligned.iter().map(Option::is_some).collect::<Vec<_>>(),
            w.aligned.iter().map(Option::is_some).collect::<Vec<_>>(),
            "{id}: aligned words"
        );
        let pick = |v: &[Option<[u64; 2]>]| v.iter().flatten().copied().collect::<Vec<_>>();
        close(
            &format!("{id} aligned"),
            &pick(&g.aligned),
            &pick(&w.aligned),
        );
    }
}
