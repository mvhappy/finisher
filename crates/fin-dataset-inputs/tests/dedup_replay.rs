//! The builder's duplicate rule and replay (plan 7A Task 10 review M1): redelivered synthetic
//! results and repeated session phases read once; deltas rebuild the exact bodies, checked
//! against `bodyBlake3`, chained only through the turn replayed just before.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use fin_core::events::names::{AGENT_MODELS, AGENT_PROVIDERS, AGENT_ROLES};
use fin_core::events::payloads::*;
use fin_core::events::{AnyPayload, Basis, Code, Content, IdRef, Purposes, Source};
use fin_dataset_inputs::{Disk, ReplayTurn, Store, dedup, entries, hash_of, replay};
use fin_journal::{Consent, Journal, JournalOptions};
use serde_json::{Value, json};

const SESSION: &str = "01JS0000000000000000000001";

fn id(s: &str) -> IdRef {
    IdRef::classify(s).unwrap()
}

fn phase(p: SessionPhase, reason: Option<&str>) -> AnyPayload {
    AgentSession {
        session_id: id(SESSION),
        phase: p,
        harness: Harness::ClaudeCode.into(),
        provider: AGENT_PROVIDERS.get("anthropic").unwrap(),
        model: AGENT_MODELS.get("claude-opus-5-5").unwrap(),
        model_hash: None,
        weights: Weights::Closed.into(),
        sign_in: None,
        role: AGENT_ROLES.get("editor").unwrap(),
        mode: AgentMode::Auto,
        parent: None,
        trigger: SessionTrigger::User.into(),
        reason: reason.map(|r| Code::parse(r).unwrap()),
        totals: None,
    }
    .into()
}

fn synthetic(call: &str, text: &str) -> AnyPayload {
    AgentToolResult {
        call_id: id(call),
        ok: false,
        code: Some(Code::parse("SESSION_INTERRUPTED").unwrap()),
        exit: None,
        micros: 0,
        tx_ids: vec![],
        attribution: Attribution::None,
        provenance: None,
        truncated: false,
        output: Some(Content(Body::Inline(json!({ "text": text })))),
    }
    .into()
}

#[test]
fn redelivered_synthetic_results_and_phases_read_once() {
    let dir = tempfile::tempdir().unwrap();
    let on = Consent {
        purposes: Purposes::ALL,
        rev: 1,
        basis: Basis::User,
    };
    let traces = Journal::open(
        &dir.path().join("agent-traces"),
        on,
        JournalOptions::agent_traces(),
    );
    let c1 = "01JC0000000000000000000001";
    let c2 = "01JC0000000000000000000002";
    // The outbox redelivers after a crash: `interrupted` and each synthetic result twice.
    for p in [
        phase(SessionPhase::Started, None),
        phase(SessionPhase::Interrupted, Some("SERVER_RESTART")),
        synthetic(c1, "first"),
        phase(SessionPhase::Interrupted, Some("SERVER_RESTART")),
        synthetic(c1, "again"),
        synthetic(c2, "first"),
        synthetic(c2, "again"),
        phase(SessionPhase::Resumed, None),
        phase(SessionPhase::Interrupted, Some("SERVER_RESTART")),
    ] {
        traces.record(Source::Agent, None, p);
    }
    traces.close();
    let all = entries(&Disk, dir.path(), Store::AgentTraces).unwrap();
    assert_eq!(all.len(), 9);
    let kept = dedup(all);
    let seen: Vec<(String, Value)> = kept
        .iter()
        .map(|e| {
            let p = &e.payload;
            let what = p.get("phase").or_else(|| p.get("output")).cloned().unwrap();
            (e.kind.as_str().to_owned(), what)
        })
        .collect();
    assert_eq!(
        seen,
        [
            ("agent.session".into(), json!("started")),
            ("agent.session".into(), json!("interrupted")),
            (
                "agent.toolResult".into(),
                json!({ "inline": { "text": "first" } })
            ),
            (
                "agent.toolResult".into(),
                json!({ "inline": { "text": "first" } })
            ),
            ("agent.session".into(), json!("resumed")),
            // A later interruption is a new phase, not a repeat.
            ("agent.session".into(), json!("interrupted")),
        ]
    );
}

// The replay ---------------------------------------------------------------------------------

const SYSTEM: &str = r#"{"role":"system","content":"S"}"#;
const TOOLS: &str = r#"[{"name":"fin","parameters":{"type":"object"}}]"#;
const M1: &str = r#"{"role":"user","content":"a"}"#;
const M2: &str = r#"{"role":"assistant","z":1,"content":"b"}"#;
const M3: &str = r#"{"role":"user","content":"c"}"#;

/// A body as the client sends it: `model`, `messages` (system first), `tools`, `stream`.
fn body(messages: &[&str]) -> String {
    format!(
        r#"{{"model":"m","messages":[{SYSTEM},{}],"tools":{TOOLS},"stream":true}}"#,
        messages.join(",")
    )
}

fn delta(from: u64, base: Option<&str>, messages: &[&str]) -> Value {
    let mut d = json!({
        "v": 1, "from": from, "messages": format!("[{}]", messages.join(",")),
        "keys": ["model", "messages", "tools", "stream"], "rest": r#"{"model":"m","stream":true}"#,
    });
    if let Some(b) = base {
        d["baseTurnId"] = json!(b);
    }
    d
}

fn turn<'a>(turn_id: &'a str, delta: &'a Value, hash: Option<&'a str>) -> ReplayTurn<'a> {
    ReplayTurn {
        turn_id,
        delta,
        system: SYSTEM,
        tools: TOOLS,
        body_blake3: hash,
        images: &[],
    }
}

#[test]
fn replay_rebuilds_exact_bodies_and_drops_what_does_not_check() {
    let b1 = body(&[M1]);
    let b2 = body(&[M1, M2, M3]);
    let (h1, h2) = (hash_of(&b1), hash_of(&b2));
    let d1 = delta(0, None, &[M1]);
    let d2 = delta(1, Some("T1"), &[M2, M3]);
    // In order: both rebuild byte for byte (the message key order kept).
    let out = replay(&[turn("T1", &d1, Some(&h1)), turn("T2", &d2, Some(&h2))]);
    assert_eq!(out, [Some(b1.clone()), Some(b2.clone())]);
    // A wrong hash drops the turn, and the turn based on it.
    let bad = hash_of("other");
    let out = replay(&[turn("T1", &d1, Some(&bad)), turn("T2", &d2, Some(&h2))]);
    assert_eq!(out, [None, None]);
    // No hash: dropped too.
    assert_eq!(replay(&[turn("T1", &d1, None)]), [None]);
    // A base other than the turn replayed just before (T1 was not recorded): dropped; a later
    // turn that stands alone replays again.
    let d3 = delta(0, None, &[M1, M2, M3]);
    let out = replay(&[turn("T2", &d2, Some(&h2)), turn("T3", &d3, Some(&h2))]);
    assert_eq!(out, [None, Some(b2.clone())]);
    let d2_other = delta(1, Some("T0"), &[M2, M3]);
    let out = replay(&[turn("T1", &d1, Some(&h1)), turn("T2", &d2_other, Some(&h2))]);
    assert_eq!(out, [Some(b1.clone()), None]);
    // A raw body replays as itself and is the next delta's base.
    let raw = json!({ "v": 1, "raw": b1 });
    let out = replay(&[turn("T1", &raw, Some(&h1)), turn("T2", &d2, Some(&h2))]);
    assert_eq!(out, [Some(b1), Some(b2)]);
}

#[test]
fn replay_matches_finisherds_deltas() {
    // `apps/finisherd/test/agent-journal-review.test.ts` writes this fixture from finisherd's
    // own `splitRequest` (and checks it is current): the Rust replay rebuilds the same bytes.
    let text = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/replay.json"),
    )
    .unwrap();
    let fixture: Value = serde_json::from_str(&text).unwrap();
    let turns = fixture["turns"].as_array().unwrap();
    let input: Vec<ReplayTurn<'_>> = turns
        .iter()
        .map(|t| ReplayTurn {
            turn_id: t["turnId"].as_str().unwrap(),
            delta: &t["delta"],
            system: t["system"].as_str().unwrap(),
            tools: t["tools"].as_str().unwrap(),
            body_blake3: t["bodyBlake3"].as_str(),
            images: &[],
        })
        .collect();
    let want: Vec<Option<String>> = turns
        .iter()
        .map(|t| Some(t["body"].as_str().unwrap().to_owned()))
        .collect();
    assert_eq!(turns.len(), 4);
    assert_eq!(replay(&input), want);
    // Past the first, each delta is based on the turn before it.
    assert!(turns[1]["delta"]["baseTurnId"] == turns[0]["turnId"]);
}

// Images as blobs (#329) --------------------------------------------------------------------

/// A PNG as the replay sees it: the signature and some bytes (it never decodes pixels).
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR-some-pixels";

fn image_message(bytes: &[u8]) -> String {
    format!(
        r#"{{"role":"user","content":[{{"type":"image_url","image_url":{{"url":"data:image/png;base64,{}"}}}}]}}"#,
        STANDARD.encode(bytes)
    )
}

/// `text` cut around every occurrence of `b64`: the chunks of a v2 delta.
fn chunks(text: &str, b64: &str) -> Vec<String> {
    text.split(b64).map(str::to_owned).collect()
}

#[test]
fn replay_splices_image_blobs_back_byte_for_byte() {
    let img = image_message(PNG);
    let b64 = STANDARD.encode(PNG);
    let b1 = body(&[M1, &img, &img]);
    let h1 = hash_of(&b1);
    let messages = format!("[{M1},{img},{img}]");
    let mut d = delta(0, None, &[]);
    d["v"] = json!(2);
    d["messages"] = json!(chunks(&messages, &b64));
    // The same image twice in a turn: one blob, referenced twice.
    d["images"] = json!([0, 0]);
    let png = [Some(PNG.to_vec())];
    let with = |images| ReplayTurn {
        images,
        ..turn("T1", &d, Some(&h1))
    };
    assert_eq!(replay(&[with(&png)]), [Some(b1.clone())]);
    // A missing blob, an index past the turn's images, other bytes: dropped, never guessed.
    assert_eq!(replay(&[with(&[None])]), [None]);
    assert_eq!(replay(&[with(&[])]), [None]);
    let other = [Some(b"\x89PNG\r\n\x1a\nother".to_vec())];
    assert_eq!(replay(&[with(&other)]), [None]);
    // The next turn is based on it: its messages (images included) are the base.
    let b2 = body(&[M1, &img, &img, M2]);
    let mut d2 = delta(3, Some("T1"), &[M2]);
    d2["v"] = json!(1);
    let out = replay(&[with(&png), turn("T2", &d2, Some(&hash_of(&b2)))]);
    assert_eq!(out, [Some(b1.clone()), Some(b2)]);
    // The raw form: the body itself in chunks.
    let raw = json!({ "v": 2, "raw": chunks(&b1, &b64), "images": [0, 0] });
    let out = replay(&[ReplayTurn {
        images: &png,
        ..turn("T1", &raw, Some(&h1))
    }]);
    assert_eq!(out, [Some(b1.clone())]);
    // Chunks and images that do not pair up (n images need n + 1 chunks): dropped.
    let bad = json!({ "v": 2, "raw": chunks(&b1, &b64), "images": [0] });
    let out = replay(&[ReplayTurn {
        images: &png,
        ..turn("T1", &bad, Some(&h1))
    }]);
    assert_eq!(out, [None]);
    // A version this reader does not know is dropped (fail closed).
    let mut v3 = d.clone();
    v3["v"] = json!(3);
    let out = replay(&[ReplayTurn {
        images: &png,
        ..turn("T1", &v3, Some(&h1))
    }]);
    assert_eq!(out, [None]);
}

#[test]
fn replay_matches_finisherds_image_deltas() {
    // `apps/finisherd/test/agent-journal-images.test.ts` writes this fixture from finisherd's
    // own `turnContent` (and checks it is current): the Rust replay rebuilds the same bytes,
    // and drops a turn whose image blob is missing or other bytes.
    let text = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/replay-images.json"),
    )
    .unwrap();
    let fixture: Value = serde_json::from_str(&text).unwrap();
    let turns = fixture["turns"].as_array().unwrap();
    let images: Vec<Vec<Option<Vec<u8>>>> = turns
        .iter()
        .map(|t| {
            t["images"]
                .as_array()
                .unwrap()
                .iter()
                .map(|b| Some(STANDARD.decode(b.as_str().unwrap()).unwrap()))
                .collect()
        })
        .collect();
    let input = |images: &'_ [Vec<Option<Vec<u8>>>]| -> Vec<Option<String>> {
        let turns: Vec<ReplayTurn<'_>> = turns
            .iter()
            .zip(images)
            .map(|(t, images)| ReplayTurn {
                turn_id: t["turnId"].as_str().unwrap(),
                delta: &t["delta"],
                system: t["system"].as_str().unwrap(),
                tools: t["tools"].as_str().unwrap(),
                body_blake3: t["bodyBlake3"].as_str(),
                images,
            })
            .collect();
        replay(&turns)
    };
    let want: Vec<Option<String>> = turns
        .iter()
        .map(|t| Some(t["body"].as_str().unwrap().to_owned()))
        .collect();
    assert_eq!(turns.len(), 3);
    assert!(turns.iter().any(|t| t["delta"]["v"] == 2));
    assert!(turns.iter().any(|t| t["delta"]["v"] == 1));
    assert_eq!(input(&images), want);
    // The second turn's image blob is gone: it is dropped, and the third, based on it.
    let i = turns
        .iter()
        .position(|t| t["delta"]["v"] == 2 && t["delta"]["from"] != 0)
        .unwrap();
    let mut missing = images.clone();
    missing[i] = vec![None; missing[i].len()];
    let out = input(&missing);
    assert_eq!(out[i], None);
    assert_eq!(out[..i], want[..i]);
    assert_eq!(out[i + 1..], vec![None; turns.len() - i - 1]);
}
