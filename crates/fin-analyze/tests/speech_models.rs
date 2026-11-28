//! The speech analyzer end to end on the real models (plan 8C Task 12, `FIN_REQUIRE_MODELS`):
//! the LibriSpeech fixture clips, joined by silence into one input, through `speech::run` with
//! the ONNX engines over a host side that serves the input, the model store and the package's
//! `pkg` folder (the start model) ([`support::StoreIo`]; `tests/binary.rs` runs the same input
//! through the real binary and the SDK's handles).

mod support;

use fin_analyze::engines::OnnxEngines;
use fin_analyze::speech::{self, CORRECTOR_NAME, NONE, OUTPUT, Options, PARAKEET, StartCorrector};
use fin_core::analysis::{Transcript, WordTiming};
use fin_plugin_api::protocol::{AnalyzeRun, ModelPath};
use serde_json::json;

/// The clips joined with 1.5 s of silence between them.
struct Input {
    samples: Vec<f32>,
    /// The reference words, in order.
    words: Vec<String>,
    /// Each clip's span, ms.
    spans: Vec<(u64, u64)>,
}

fn input() -> Option<Input> {
    let clips = support::clips()?;
    let texts = support::texts();
    let mut samples = vec![0f32; 8_000];
    let mut words = Vec::new();
    let mut spans = Vec::new();
    for (id, s) in clips {
        let at = samples.len() as u64 / 16;
        spans.push((at, at + (s.len() as u64).div_ceil(16)));
        samples.extend(s);
        samples.extend(vec![0f32; 24_000]);
        words.extend(texts[&id].split_whitespace().map(str::to_owned));
    }
    Some(Input {
        samples,
        words,
        spans,
    })
}

fn job(duration_ms: u64, language: Option<&str>, models: Vec<ModelPath>) -> AnalyzeRun {
    let mut input = json!({ "fingerprint": "fp-fixtures", "durationMs": duration_ms });
    if let Some(l) = language {
        input["language"] = json!(l);
    }
    let shas: Vec<&str> = models.iter().map(|m| m.sha256.as_str()).collect();
    serde_json::from_value(json!({
        "analyzer": "speech",
        "artifact": "ar:transcript:0123456789abcdef",
        "recipe": {
            "spec": { "analyzer": "speech", "analyzerVersion": format!("{}+s{}", fin_analyze::speech::ANALYZER_VERSION, fin_speech::SPEECH_VERSION), "models": shas, "params": {} },
            "input": {
                "fingerprint": "fp-fixtures",
                "stream": 0,
                "feed": { "recipe": "pcm16m", "recipeVersion": 1, "renderVersion": 3, "audioVersion": 2, "decoderClass": "fin-codecs" }
            },
            "runtime": { "ort": "1.31.0", "provider": "cpu" }
        },
        "input": input,
        "params": {},
        "models": models,
    }))
    .unwrap()
}

/// A display word as LibriSpeech writes it: upper case, letters and apostrophes only, a
/// hyphenated compound as its words (`flour-fattened` is `FLOUR FATTENED`).
fn norm(w: &str) -> Vec<String> {
    w.split('-')
        .map(|p| {
            p.chars()
                .filter(|c| c.is_alphanumeric() || *c == '\'')
                .flat_map(char::to_uppercase)
                .collect::<String>()
        })
        .filter(|p| !p.is_empty())
        .collect()
}

/// Word error rate of `hyp` against `reference` (Levenshtein over words).
fn wer(hyp: &[String], reference: &[String]) -> f64 {
    let mut prev: Vec<usize> = (0..=hyp.len()).collect();
    for (i, r) in reference.iter().enumerate() {
        let mut cur = vec![i + 1; hyp.len() + 1];
        for (j, h) in hyp.iter().enumerate() {
            let sub = prev[j] + usize::from(r != h);
            cur[j + 1] = sub.min(prev[j + 1] + 1).min(cur[j] + 1);
        }
        prev = cur;
    }
    prev[hyp.len()] as f64 / reference.len() as f64
}

#[test]
fn speech_end_to_end_on_fixture_clip() {
    let Some(env) = support::env() else { return };
    let Some(Input {
        samples,
        words: reference,
        spans,
    }) = input()
    else {
        return;
    };
    let duration_ms = (samples.len() as u64).div_ceil(16);
    let models: Vec<ModelPath> = env.models.values().cloned().collect();
    for language in [Some("en"), None] {
        let mut io = support::StoreIo::new(env, samples.clone());
        let mut engines = OnnxEngines::new(env.models(), &models);
        engines.load_vocabularies(&mut io).unwrap();
        let r = speech::run(
            &mut io,
            &mut engines,
            &job(duration_ms, language, models.clone()),
            Options::default(),
        )
        .unwrap();
        let bytes = &io.outputs[OUTPUT];
        assert_eq!(r.artifacts[0].bytes, bytes.len() as u64);
        let t: Transcript = serde_json::from_slice(bytes).unwrap();
        t.validate(duration_ms).unwrap();
        // Detected as English when the request names no language.
        assert_eq!(
            (t.language.as_str(), t.models.asr.as_str()),
            ("en", PARAKEET)
        );
        let hyp: Vec<String> = t.words.iter().flat_map(|w| norm(&w.text)).collect();
        let e = wer(&hyp, &reference);
        eprintln!(
            "{language:?}: {} words, WER {:.2} %",
            t.words.len(),
            e * 100.0
        );
        assert!(e <= 0.05, "WER {:.2} %: {hyp:?}", e * 100.0);
        // Every word timed by the aligner, inside one clip (never in the silence between).
        let aligned = t
            .words
            .iter()
            .filter(|w| w.timing == WordTiming::Aligned)
            .count();
        assert_eq!(
            aligned,
            t.words.len(),
            "{} of {} words aligned",
            aligned,
            t.words.len()
        );
        assert!(t.words.iter().all(|w| w.start_ms < w.end_ms));
        for w in &t.words {
            assert!(
                spans.iter().any(|&(a, b)| a <= w.start_ms && w.end_ms <= b),
                "{} at {}..{} ms is outside every clip {spans:?}",
                w.text,
                w.start_ms,
                w.end_ms
            );
        }
        assert!(!t.segments.is_empty());
        // Starts took the package's start model, read under `pkg`.
        assert_eq!(t.models.corrector, CORRECTOR_NAME);
    }

    // The same input with raw CTC starts: the same words and ends, the starts moved.
    let run_with = |corrector: StartCorrector| -> Transcript {
        let mut io = support::StoreIo::new(env, samples.clone());
        let mut engines = OnnxEngines::new(env.models(), &models);
        engines.load_vocabularies(&mut io).unwrap();
        let o = Options {
            corrector,
            ..Options::default()
        };
        speech::run(
            &mut io,
            &mut engines,
            &job(duration_ms, Some("en"), models.clone()),
            o,
        )
        .unwrap();
        serde_json::from_slice(&io.outputs[OUTPUT]).unwrap()
    };
    let raw = run_with(StartCorrector::Identity);
    let corrected = run_with(Options::default().corrector);
    assert_eq!(raw.models.corrector, NONE);
    assert_eq!(raw.words.len(), corrected.words.len());
    let moved = raw
        .words
        .iter()
        .zip(&corrected.words)
        .filter(|(r, c)| r.start_ms != c.start_ms)
        .count();
    eprintln!(
        "{moved} of {} starts moved by the start model",
        raw.words.len()
    );
    assert!(moved > 0);
    for (r, c) in raw.words.iter().zip(&corrected.words) {
        assert_eq!((r.text.as_str(), r.end_ms), (c.text.as_str(), c.end_ms));
        assert!(c.start_ms < c.end_ms);
    }
}
