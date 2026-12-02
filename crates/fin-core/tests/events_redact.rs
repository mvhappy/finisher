//! Redaction (plan D, Task D1; moved out of `events.rs` to keep it under the test file cap):
//! content paths come from each kind's schema, computed once per kind, the read-only
//! versions of [`LEGACY_KINDS`] included (#645).

use std::collections::BTreeSet;

use fin_core::events::*;
use serde_json::{Value, json};

use crate::events_samples;

use events_samples::*;

/// Every kind's content paths are computed once, a read-only version's too (#645): a stored
/// `log.commit` v2 line is redacted from the cache, never by rebuilding its schema.
#[test]
fn every_kind_and_legacy_kind_has_cached_paths() {
    for k in kinds().iter().chain(LEGACY_KINDS) {
        assert!(paths_cached(k), "{} v{}", k.name, k.version);
    }
    let v2 = kind("log.commit", 2).unwrap();
    assert_eq!(
        content_paths(v2),
        content_paths(kind("log.commit", 3).unwrap())
    );
}

#[test]
fn log_commit_intent_is_content() {
    let spec = kind("log.commit", 3).unwrap();
    let paths = content_paths(spec);
    assert_eq!(paths.len(), 1);
    assert_eq!(paths[0].path, [Seg::Key("intent".into())]);
    assert_eq!(paths[0].kind, Some(ContentKind::TxIntent));
    let mut v = serde_json::to_value(AnyPayload::from(log_commit())).unwrap();
    assert!(v["intent"][0]["ops"].is_array());
    redact(spec, &mut v, Purposes::DIAGNOSTICS);
    assert_eq!(
        v,
        json!({"record":"edit","outcome":"rebased","ops":{"item.trim":2},"baseRev":39,"rebasedOver":2,"micros":812})
    );
}

/// The values at a content path.
fn at<'a>(v: &'a Value, path: &[Seg]) -> Vec<&'a Value> {
    match path {
        [] => vec![v],
        [Seg::Key(k), rest @ ..] => v.get(k.as_str()).map(|x| at(x, rest)).unwrap_or_default(),
        [Seg::Items, rest @ ..] => v
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|x| at(x, rest))
            .collect(),
        [Seg::Values, rest @ ..] => v
            .as_object()
            .into_iter()
            .flat_map(|m| m.values())
            .flat_map(|x| at(x, rest))
            .collect(),
    }
}

#[test]
fn redact_removes_every_content_path() {
    let mut removed = 0;
    for p in samples() {
        let spec = p.kind();
        let full = serde_json::to_value(&p).unwrap();
        for purposes in [Purposes::DIAGNOSTICS, Purposes::NONE] {
            let mut v = full.clone();
            redact(spec, &mut v, purposes);
            for c in content_paths(spec) {
                removed += at(&full, &c.path).len();
                assert!(at(&v, &c.path).is_empty(), "{}: {c} survived", spec.name);
            }
            let back = decode_payload(spec, &v).unwrap_or_else(|e| panic!("{}: {e}", spec.name));
            assert_eq!(back.blobs().count(), 0, "{}", spec.name);
        }
    }
    assert_eq!(
        removed,
        2 * 12,
        "every sample content field was filled and removed"
    );
}

#[test]
fn redact_keeps_content_with_training() {
    for p in samples() {
        let full = serde_json::to_value(&p).unwrap();
        for purposes in [Purposes::TRAINING, Purposes::ALL] {
            let mut v = full.clone();
            redact(p.kind(), &mut v, purposes);
            assert_eq!(v, full, "{}", p.kind().name);
        }
    }
}

#[test]
fn training_only_kinds_keep_metadata_under_diagnostics() {
    // A reserved kind (`render.sample`) has an empty payload: nothing to keep yet.
    for p in samples()
        .into_iter()
        .filter(|p| p.kind().training_only && !p.kind().reserved)
    {
        let spec = p.kind();
        let full = serde_json::to_value(&p).unwrap();
        let mut v = full.clone();
        redact(spec, &mut v, Purposes::DIAGNOSTICS);
        let content: BTreeSet<String> = content_paths(spec).iter().map(|c| c.to_string()).collect();
        let kept: BTreeSet<String> = v.as_object().unwrap().keys().cloned().collect();
        let all: BTreeSet<String> = full.as_object().unwrap().keys().cloned().collect();
        assert_eq!(
            kept,
            all.difference(&content).cloned().collect(),
            "{}",
            spec.name
        );
        assert!(!kept.is_empty(), "{}", spec.name);
        decode_payload(spec, &v).unwrap();
    }
    let turn = samples()
        .into_iter()
        .find(|p| p.kind().name == "agent.turn")
        .unwrap();
    let mut v = serde_json::to_value(&turn).unwrap();
    redact(turn.kind(), &mut v, Purposes::DIAGNOSTICS);
    assert_eq!(v["inputTokens"], json!(1200));
    assert_eq!(v["latencyMs"], json!(2100));
    assert!(v.get("messagesDelta").is_none() && v.get("output").is_none());
}

#[test]
fn strip_content_matches_redact() {
    for p in samples() {
        let spec = p.kind();
        let mut want = serde_json::to_value(&p).unwrap();
        redact(spec, &mut want, Purposes::DIAGNOSTICS);
        let mut typed = p.clone();
        typed.strip_content();
        assert_eq!(serde_json::to_value(&typed).unwrap(), want, "{}", spec.name);
        assert_eq!(typed.blobs().count(), 0, "{}", spec.name);
    }
}
