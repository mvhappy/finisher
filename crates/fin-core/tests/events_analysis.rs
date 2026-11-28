//! The analysis kinds (8C Task 21, Decision 26): `analysis.run` and `model.fetch`, their name
//! tables and the `analysis_payload` builder `fin-node`'s `recordAnalysis` calls.

use std::cell::Cell;

use fin_core::events::names::{
    ANALYZERS, BUNDLED_PLUGINS, LANGUAGES, MODELS, bundled_analyzer_name, bundled_model_name,
};
use fin_core::events::payloads::*;
use fin_core::events::*;
use serde_json::{Value, json};

fn key(data: &[u8]) -> [u8; 16] {
    let full = blake3::keyed_hash(&[9; 32], data);
    full.as_bytes()[..16].try_into().unwrap()
}

fn hash(s: &str) -> Option<Hashed> {
    Some(Hashed::from_bytes(&key(s.as_bytes())))
}

fn id_ref(s: &str) -> Option<IdRef> {
    IdRef::classify(s).ok()
}

fn keys() -> PluginKeys<'static> {
    PluginKeys {
        hash: &hash,
        id_ref: &id_ref,
        training: false,
    }
}

/// The kind's version now: `model.fetch` moved to 2 with its `cancelled` outcome (8C Task 29).
fn kv(kind: &str) -> u16 {
    if kind == "model.fetch" { 2 } else { 1 }
}

fn build(kind: &str, plugin: &str, raw: Value) -> Value {
    let p = analysis_payload(kind, kv(kind), plugin, raw, Some(&keys()))
        .unwrap()
        .expect("built");
    serde_json::to_value(&p).unwrap()
}

fn hashed_of(s: &str) -> String {
    hash(s).unwrap().as_str().to_string()
}

#[test]
fn bundled_names_include_speech() {
    assert!(BUNDLED_PLUGINS.entries().contains(&"finisher/speech"));
    for t in [&ANALYZERS, &MODELS, &LANGUAGES] {
        assert!(!t.entries().is_empty(), "{}", t.table);
        for e in t.entries() {
            assert!(is_valid_name(e), "{}: {e}", t.table);
        }
    }
    assert!(ANALYZERS.entries().contains(&"finisher/speech/speech"));
    assert_eq!(LANGUAGES.get_or_other("xx"), Name::OTHER);
    assert!(bundled_analyzer_name("@finisher/speech", "speech").is_some());
    assert!(bundled_analyzer_name("@acme/speech", "speech").is_none());
    assert!(bundled_model_name("@acme/speech", "silero-vad").is_none());
}

fn is_valid_name(s: &str) -> bool {
    let mut c = s.chars();
    s.len() <= 64
        && c.next().is_some_and(|f| f.is_ascii_lowercase())
        && c.all(|x| x.is_ascii_alphanumeric() || "_./-".contains(x))
}

#[test]
fn analysis_run_event_holds_no_free_text() {
    let raw = json!({
        "analyzer": "@acme/speech-x:transcribe",
        "models": ["silero-vad", "acme-secret-model"],
        "language": "en-US",
        "outcome": "succeeded",
        "inputSeconds": 600,
        "rtfMilli": 120,
        "provider": "cpu",
        "cacheHit": false,
        "attempts": 1,
        "artifact": "01JC0000000000000000000003",
        // Free text a sender might add: dropped.
        "transcript": "hello this is my secret transcript",
        "url": "https://huggingface.co/acme/model.onnx",
        "file": "/home/someone/interview.wav",
        "extra": { "text": "more text" },
    });
    let v = build("analysis.run", "@acme/speech-x", raw);
    let text = v.to_string();
    for bad in [
        "acme",
        "secret",
        "https",
        "interview",
        "silero",
        "transcript",
        "more text",
    ] {
        assert!(!text.contains(bad), "{bad} in {text}");
    }
    assert_eq!(
        v["analyzer"],
        json!({ "hashed": hashed_of("@acme/speech-x:transcribe") })
    );
    assert_eq!(
        v["models"],
        json!([
            { "hashed": hashed_of("@acme/speech-x:silero-vad") },
            { "hashed": hashed_of("@acme/speech-x:acme-secret-model") },
        ])
    );
    assert_eq!(v["language"], "en");
    assert_eq!(v["inputSecondsLog2"], 10);
    // A registry plugin claiming a bundled id and a bundled name is still hashed.
    let v = build(
        "analysis.run",
        "@acme/speech",
        json!({ "analyzer": "@acme/speech:speech", "models": ["silero-vad"], "language": "und",
            "outcome": "failed", "code": "ANALYSIS_FAILED", "provider": "cpu", "cacheHit": false,
            "attempts": 2 }),
    );
    assert!(v["models"][0].get("hashed").is_some() && v["analyzer"].get("hashed").is_some());
    // An unlisted language reads as `other`, and a failed run has no success-only fields.
    let v = build(
        "analysis.run",
        "@finisher/speech",
        json!({ "analyzer": "@finisher/speech:speech", "models": ["whisper-large-v3-turbo"],
            "language": "tlh", "outcome": "failed", "code": "ANALYSIS_FAILED",
            "inputSeconds": 5, "rtfMilli": 9, "artifact": "01JC0000000000000000000003",
            "provider": "cpu", "cacheHit": false, "attempts": 3 }),
    );
    assert_eq!(v["analyzer"], json!({ "name": "finisher/speech/speech" }));
    assert_eq!(v["models"], json!([{ "name": "whisper-large-v3-turbo" }]));
    assert_eq!(v["language"], "other");
    for absent in ["inputSecondsLog2", "rtfMilli", "artifact"] {
        assert!(v.get(absent).is_none(), "{absent}");
    }
    // A received payload with a hand-made name reads as `other`.
    let spec = kind("analysis.run", 1).unwrap();
    let p = decode_payload(
        spec,
        &json!({ "analyzer": { "name": "/home/x" }, "language": "klingon", "outcome": "succeeded",
            "provider": "cpu", "cacheHit": true, "attempts": 0 }),
    )
    .unwrap();
    let t = serde_json::to_string(&p).unwrap();
    assert!(!t.contains("klingon") && !t.contains("/home"), "{t}");
}

#[test]
fn model_fetch_event_shape() {
    let v = build(
        "model.fetch",
        "@finisher/speech",
        json!({ "model": "silero-vad", "bytes": 2_000_000, "outcome": "ok", "resumed": false,
            "micros": 1500, "url": "https://x.example/a.onnx" }),
    );
    assert_eq!(
        v,
        json!({ "model": { "name": "silero-vad" }, "bytesLog2": 21, "outcome": "ok",
            "resumed": false, "micros": 1500 })
    );
    let v = build(
        "model.fetch",
        "@acme/x",
        json!({ "model": "silero-vad", "bytes": 3, "outcome": "failed",
            "code": "MODEL_DOWNLOAD_FAILED", "resumed": true, "micros": 7 }),
    );
    assert_eq!(
        v,
        json!({ "model": { "hashed": hashed_of("@acme/x:silero-vad") }, "bytesLog2": 2,
            "outcome": "failed", "code": "MODEL_DOWNLOAD_FAILED", "resumed": true, "micros": 7 })
    );
    // A download stopped by a person's unchoice is `cancelled`, not a failure (8C Task 29
    // re-check O3): kv 2.
    let v = build(
        "model.fetch",
        "@acme/x",
        json!({ "model": "silero-vad", "bytes": 3, "outcome": "cancelled",
            "code": "MODEL_DOWNLOAD_FAILED", "resumed": false, "micros": 7 }),
    );
    assert_eq!(v["outcome"], json!("cancelled"));
    assert!(
        kind("model.fetch", 1).is_none(),
        "v1 is not read once the kind moved on"
    );
    let spec = kind("model.fetch", 2).unwrap();
    assert_eq!(spec.sources, &[Source::FinNode]);
    assert_eq!(
        kind("analysis.run", 1).unwrap().sources,
        &[Source::Finisherd]
    );
}

#[test]
fn events_off_means_nothing_built() {
    let calls = Cell::new(0u32);
    let counting = |_: &str| {
        calls.set(calls.get() + 1);
        None
    };
    let no_id = |_: &str| {
        calls.set(calls.get() + 1);
        None
    };
    let raws = [
        (
            "analysis.run",
            json!({ "analyzer": "@acme/x:a", "models": ["m"], "language": "en",
            "outcome": "succeeded", "provider": "cpu", "cacheHit": false, "attempts": 1,
            "artifact": "01JC0000000000000000000003" }),
        ),
        (
            "model.fetch",
            json!({ "model": "m", "bytes": 1, "outcome": "ok", "resumed": false,
            "micros": 1 }),
        ),
    ];
    for (kind, raw) in raws {
        // Off: no keys at all.
        assert!(
            analysis_payload(kind, kv(kind), "@acme/x", raw.clone(), None)
                .unwrap()
                .is_none()
        );
        // Keys that cannot hash or reference (the journal went off meanwhile).
        let k = PluginKeys {
            hash: &counting,
            id_ref: &no_id,
            training: false,
        };
        assert!(
            analysis_payload(kind, kv(kind), "@acme/x", raw, Some(&k))
                .unwrap()
                .is_none()
        );
    }
    // Only the second form asked its hash (and stopped at the first refusal).
    assert_eq!(calls.get(), 2);
    assert!(analysis_payload("analysis.run", 2, "@a/b", json!({}), None).is_err());
}
