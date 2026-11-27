//! The browser's session (6F Task 4): a `snapshot.get` project, `ops.subscribe` items applied
//! through `fin_core::apply_committed`, and plans hashed as `fin look` hashes them (BLAKE3 of the
//! compact JSON, plan 6A Decision 4), equal to `fin_core`'s own natively.
//!
//! `tests/session_plans.json` holds the 12 frame and 4 audio plan hashes of the 4C corpus reel
//! without a measurer: checked here against `fin_core` natively, and by `tests/node/t0.mjs`
//! against the wasm build in Node. `FIN_WASM_SESSION_BLESS=1` rewrites it after review (refused
//! under `CI`).
#![cfg(not(target_arch = "wasm32"))]

use std::path::Path;

use fin_core::eval::{eval_audio, eval_frame};
use fin_core::layout::testing::FakeMeasurer;
use fin_core::{
    AssetAdd, CommittedTx, DeleteMode, Edge, InsertMode, Interp, ItemBody, ItemDelete, ItemInsert,
    ItemMove, ItemSplit, ItemTrim, KeyframeSet, MarkerAdd, Op, ParamSet, ParamValue, Project,
    Rational, SCHEMA_VERSION, TrimMode, Tx, VideoInfo, upcast_snapshot,
};
use fin_store::{HistoryReq, MAIN, Store};
use fin_wasm::core::session::{Session, plan_hash, state_hash};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const CORPUS: &str = "../fin-core/tests/eval_corpus";
const CASE: &str = "20-mixed-reel";
const GOLDEN: &str = "tests/session_plans.json";
/// The reel's eight corpus frames and four more (a frame in, a cut, past the last caption).
const TIMES: [&str; 12] = [
    "0", "1/30", "15/4", "4", "17/4", "15/2", "8", "17/2", "9", "19/2", "13", "27/2",
];

fn r(s: &str) -> Rational {
    s.parse().unwrap()
}

fn secs(n: i64) -> Rational {
    Rational::from_int(n)
}

/// BLAKE3 of the compact JSON, computed here independently of the session's own helper.
fn hash(v: &impl Serialize) -> String {
    blake3::hash(serde_json::to_string(v).unwrap().as_bytes())
        .to_hex()
        .to_string()
}

fn case(name: &str) -> Value {
    let path = Path::new(CORPUS)
        .join("projects")
        .join(format!("{name}.json"));
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap()
}

/// The golden the Node run reads: the case, its timeline and each plan's hash.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Golden {
    case: String,
    timeline: String,
    frames: Vec<FrameHash>,
    audio: Vec<AudioHash>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FrameHash {
    t: Rational,
    blake3: String,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AudioHash {
    range: [Rational; 2],
    blake3: String,
}

fn bless() -> bool {
    let bless = std::env::var("FIN_WASM_SESSION_BLESS").is_ok_and(|v| v == "1");
    assert!(
        !(bless && std::env::var_os("CI").is_some()),
        "FIN_WASM_SESSION_BLESS is refused under CI: bless locally after review and commit"
    );
    bless
}

#[test]
fn snapshot_round_trip_hash_equal() {
    let c = case(CASE);
    let timeline = c["timeline"].as_str().unwrap();
    let project: Project = upcast_snapshot(c["project"].clone()).unwrap();
    let text = serde_json::to_string(&c["project"]).unwrap();
    let mut s = Session::from_snapshot(&text, 7, None).unwrap();
    assert_eq!(s.rev(), 7);
    assert_eq!(s.generation(), None);
    // The snapshot reads back as the model JSON it came from, and hashes as the server's state.
    assert_eq!(serde_json::to_value(s.project()).unwrap(), c["project"]);
    assert_eq!(state_hash(s.project()), hash(&project));

    let mut frames = Vec::new();
    for t in TIMES.map(r) {
        let native = eval_frame(&project, timeline, t, None).unwrap();
        let ours = s.frame(timeline, t).unwrap();
        assert_eq!(ours, native, "t={t}");
        assert_eq!(plan_hash(&ours), hash(&native), "t={t}");
        frames.push(FrameHash {
            t,
            blake3: hash(&native),
        });
    }
    let ranges: Vec<[Rational; 2]> = serde_json::from_value(c["audio"].clone()).unwrap();
    let mut audio = Vec::new();
    for [from, to] in ranges {
        let native = eval_audio(&project, timeline, from, to).unwrap();
        let ours = s.audio(timeline, from, to).unwrap();
        assert_eq!(plan_hash(&ours), hash(&native), "{from}..{to}");
        audio.push(AudioHash {
            range: [from, to],
            blake3: hash(&native),
        });
    }
    let golden = Golden {
        case: CASE.into(),
        timeline: timeline.into(),
        frames,
        audio,
    };
    if bless() {
        let text = serde_json::to_string_pretty(&golden).unwrap() + "\n";
        std::fs::write(GOLDEN, text).unwrap();
    } else {
        let want: Golden = serde_json::from_str(&std::fs::read_to_string(GOLDEN).unwrap()).unwrap();
        assert_eq!(
            golden, want,
            "{GOLDEN} differs: rerun with FIN_WASM_SESSION_BLESS=1 after review"
        );
    }

    // With a measurer the session's plans are the committed 4C corpus plans exactly.
    s.set_measurer(Some(Box::new(FakeMeasurer {
        missing: Vec::new(),
    })));
    let expected: Vec<Value> = serde_json::from_str(
        &std::fs::read_to_string(Path::new(CORPUS).join("expected.json")).unwrap(),
    )
    .unwrap();
    let mut checked = 0;
    for e in expected.iter().filter(|e| e["case"] == CASE) {
        let got = match (e.get("t"), e.get("range")) {
            (Some(t), _) => plan_hash(&s.frame(timeline, r(t.as_str().unwrap())).unwrap()),
            (_, Some(range)) => {
                let [a, b]: [Rational; 2] = serde_json::from_value(range.clone()).unwrap();
                plan_hash(&s.audio(timeline, a, b).unwrap())
            }
            _ => unreachable!("{e}"),
        };
        assert_eq!(got, e["blake3"], "{e}");
        checked += 1;
    }
    assert_eq!(
        checked, 12,
        "the reel has 8 frames and 4 audio ranges in expected.json"
    );
}

#[test]
fn captions_unmeasured_without_fonts() {
    let c = case("17-captions");
    let project: Project = upcast_snapshot(c["project"].clone()).unwrap();
    let s =
        Session::from_snapshot(&serde_json::to_string(&c["project"]).unwrap(), 1, None).unwrap();
    let mut captions = 0;
    for t in ["0", "1/4", "3/4", "2", "3", "7/2", "5", "69/10"].map(r) {
        let plan = s.frame("tl1", t).unwrap();
        assert_eq!(plan, eval_frame(&project, "tl1", t, None).unwrap(), "t={t}");
        assert_eq!(plan.text_engine, None, "t={t}: nothing was measured");
        let v = serde_json::to_value(&plan).unwrap();
        for layer in v["layers"].as_array().unwrap() {
            if layer["kind"] != "caption" {
                continue;
            }
            captions += 1;
            let cap = &layer["caption"];
            assert!(cap["layout"].is_null(), "t={t}: {cap}");
            assert_eq!(
                cap["unmeasured"],
                json!({"reason": "noMeasurer", "keys": []})
            );
        }
    }
    assert!(captions > 0, "the case shows captions");
}

// ---- the server's replay: a fin-store project standing in for snapshot.get / ops.subscribe ----

struct History {
    _tmp: tempfile::TempDir,
    store: Store,
    /// The head project after each rev, from the store (`states[rev]`).
    states: Vec<Project>,
}

/// The tag `s` mints under (spec 4 §4.9.1): its namespace's, or the one its first claim takes.
fn tag(s: &Store) -> String {
    s.namespace().map_or_else(
        || fin_core::ids::device_tag(s.project_id(), s.server_id(), 0),
        |(_, t)| t,
    )
}

/// A clip of `asset` (the store's tagged `a1`).
fn clip(asset: &str, id: &str, at: i64, dur: i64, from: i64) -> Op {
    ItemInsert {
        id: id.into(),
        track: "t1".into(),
        at: secs(at),
        duration: secs(dur),
        mode: InsertMode::Ripple,
        body: ItemBody::Clip {
            asset: asset.into(),
            source_in: secs(from),
            speed: secs(1),
        },
    }
    .into()
}

fn commit(h: &mut History, id: &str, ops: Vec<Op>) {
    let base_rev = h.store.head(MAIN);
    h.store
        .commit(Tx {
            tx_id: id.into(),
            author: "test".into(),
            branch: MAIN.into(),
            base_rev,
            schema_version: SCHEMA_VERSION,
            args_hash: None,
            via: None,
            seen_rev: None,
            stack: None,
            subject: None,
            ops,
        })
        .unwrap_or_else(|e| panic!("{id}: {e:?}"));
    h.states.push(h.store.snapshot(MAIN).unwrap().1);
}

fn history_op(h: &mut History, id: &str, redo: bool) {
    let r = HistoryReq {
        tx_id: id.into(),
        author: "test".into(),
        stack: None,
        branch: MAIN.into(),
        dry_run: false,
        args_hash: None,
        to: None,
        after_seq: None,
    };
    let res = if redo {
        h.store.redo(r)
    } else {
        h.store.undo(r)
    };
    assert_eq!(
        res.unwrap_or_else(|e| panic!("{id}: {e:?}"))
            .committed
            .len(),
        1
    );
    h.states.push(h.store.snapshot(MAIN).unwrap().1);
}

/// Twenty committed revs of mixed edits, an undo and a redo among them.
fn history() -> History {
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::create(
        &tmp.path().join("server-data"),
        &tmp.path().join("p"),
        "Demo",
        secs(30),
        None,
    )
    .unwrap();
    let states = vec![store.snapshot(MAIN).unwrap().1];
    let mut h = History {
        _tmp: tmp,
        store,
        states,
    };
    let video = VideoInfo::coded(1920, 1080, secs(30));
    let loc = fin_core::AssetLocation::project("media/a.mov");
    let fp = format!("fp2:{}", "0".repeat(64));
    let asset = AssetAdd::media("$a", loc, secs(600), Some(video), None, fp);
    commit(&mut h, "x01", vec![asset.into()]);
    // Minted ids carry the store's device tag: `c1` here is `c1_<tag>`.
    let tag = tag(&h.store);
    let id = |base: &str| format!("{base}_{tag}");
    let a1 = id("a1");
    commit(&mut h, "x02", vec![clip(&a1, "$c", 0, 4, 0)]);
    commit(&mut h, "x03", vec![clip(&a1, "$c", 4, 3, 10)]);
    commit(
        &mut h,
        "x04",
        vec![clip(&a1, "$c", 7, 5, 20), clip(&a1, "$d", 12, 2, 30)],
    );
    let trim = |item: &str, edge, by| -> Op {
        ItemTrim {
            item: item.into(),
            edge,
            delta: secs(by),
            mode: TrimMode::Ripple,
            alone: false,
        }
        .into()
    };
    commit(&mut h, "x05", vec![trim(&id("c2"), Edge::End, -1)]);
    commit(&mut h, "x06", vec![trim(&id("c1"), Edge::Start, 1)]);
    let split = ItemSplit {
        item: id("c3"),
        offset: secs(2),
        id: "$s".into(),
    };
    commit(&mut h, "x07", vec![split.into()]);
    let marker = MarkerAdd {
        id: "$m".into(),
        timeline: "tl1".into(),
        at: secs(3),
        duration: None,
        label: "beat".into(),
        color: None,
    };
    commit(&mut h, "x08", vec![marker.into()]);
    let opacity = ParamSet {
        item: id("c1"),
        path: "opacity".into(),
        value: Some(ParamValue::Number(0.5)),
    };
    commit(&mut h, "x09", vec![opacity.into()]);
    let key = |at: &str, v: f64| -> Op {
        KeyframeSet::timed(
            id("c2"),
            "opacity",
            r(at),
            ParamValue::Number(v),
            Interp::Linear,
        )
        .into()
    };
    commit(&mut h, "x10", vec![key("0", 0.0), key("1", 1.0)]);
    history_op(&mut h, "x11", false); // undo x10
    history_op(&mut h, "x12", true); // redo it
    let delete = ItemDelete {
        item: id("c4"),
        mode: DeleteMode::Ripple,
    };
    commit(&mut h, "x13", vec![delete.into()]);
    let mv = ItemMove {
        item: id("c2"),
        track: "t1".into(),
        at: secs(20),
        mode: InsertMode::Overwrite,
    };
    commit(&mut h, "x14", vec![mv.into()]);
    commit(&mut h, "x15", vec![clip(&a1, "$c", 0, 1, 40)]);
    commit(&mut h, "x16", vec![trim(&id("c3"), Edge::End, 2)]);
    commit(&mut h, "x17", vec![key("1/2", 0.25)]);
    history_op(&mut h, "x18", false); // undo x17
    commit(&mut h, "x19", vec![clip(&a1, "$c", 30, 2, 50)]);
    let scale = ParamSet {
        item: id("c1"),
        path: "transform.scale".into(),
        value: Some(ParamValue::Vec2([1.5, 1.5])),
    };
    commit(&mut h, "x20", vec![scale.into()]);
    assert_eq!(h.store.head(MAIN), 20);
    assert_eq!(h.states.len(), 21);
    h
}

/// The `ops.subscribe` items after `after`, as JSON (the server streams `CommittedTx`).
fn items(h: &History, after: u64) -> Vec<(u64, String)> {
    let txs: Vec<CommittedTx> = h.store.ops_since(MAIN, after).unwrap();
    txs.iter()
        .map(|c| (c.rev, serde_json::to_string(c).unwrap()))
        .collect()
}

fn snapshot(h: &History, rev: u64) -> String {
    serde_json::to_string(&h.states[usize::try_from(rev).unwrap()]).unwrap()
}

#[test]
fn apply_committed_matches_server_replay() {
    let h = history();
    let generation = r#"{"incarnation":"01jxyz","n":0}"#;
    let mut s = Session::from_snapshot(&snapshot(&h, 0), 0, Some(generation)).unwrap();
    let all = items(&h, 0);
    assert_eq!(all.len(), 20);
    assert!(
        all.iter().any(|(_, j)| j.contains("\"link\"")),
        "an undo is among them"
    );
    for (rev, json) in &all {
        assert_eq!(s.apply(json).unwrap(), *rev);
        assert_eq!(s.rev(), *rev);
        let want = &h.states[usize::try_from(*rev).unwrap()];
        assert_eq!(state_hash(s.project()), hash(want), "rev {rev}");
    }
    let (head_rev, head) = h.store.snapshot(MAIN).unwrap();
    assert_eq!(s.rev(), head_rev);
    assert_eq!(state_hash(s.project()), hash(&head));
    assert_eq!(s.project(), &head);
    // The generation is kept as read, for the subscription.
    assert_eq!(
        serde_json::to_value(s.generation().unwrap()).unwrap(),
        serde_json::from_str::<Value>(generation).unwrap()
    );
    // And the plans of the replayed state are the server state's.
    for t in ["0", "3", "17/2", "21"].map(r) {
        assert_eq!(
            plan_hash(&s.frame("tl1", t).unwrap()),
            hash(&eval_frame(&head, "tl1", t, None).unwrap())
        );
    }

    // A session that starts at a later snapshot reaches the same head.
    let mut mid = Session::from_snapshot(&snapshot(&h, 10), 10, None).unwrap();
    for (rev, json) in items(&h, 10) {
        assert_eq!(mid.apply(&json).unwrap(), rev);
    }
    assert_eq!(state_hash(mid.project()), hash(&head));
}

#[test]
fn rev_gap_refused() {
    let h = history();
    let all = items(&h, 0);
    let mut s = Session::from_snapshot(&snapshot(&h, 5), 5, None).unwrap();
    let before = state_hash(s.project());
    for (got, json) in [(7, &all[6].1), (5, &all[4].1), (1, &all[0].1)] {
        let e = s.apply(json).unwrap_err();
        assert_eq!(e.code, "REV_GAP", "rev {got}");
        assert_eq!(e.details, json!({"have": 5, "got": got}));
        assert!(
            e.fix.as_deref().is_some_and(|f| f.contains("snapshot.get")),
            "{e:?}"
        );
        assert_eq!(s.rev(), 5);
        assert_eq!(
            state_hash(s.project()),
            before,
            "a refused item changes nothing"
        );
    }
    // The next rev in order still applies.
    assert_eq!(s.apply(&all[5].1).unwrap(), 6);
    assert_eq!(state_hash(s.project()), hash(&h.states[6]));
}

#[test]
fn malformed_input_is_invalid_format() {
    let e = Session::from_snapshot("{", 0, None).err().unwrap();
    assert_eq!(e.code, "INVALID_FORMAT");
    let h = history();
    let e = Session::from_snapshot(&snapshot(&h, 0), 0, Some(r#"{"n":0}"#))
        .err()
        .unwrap();
    assert_eq!(e.code, "INVALID_FORMAT");
    let mut s = Session::from_snapshot(&snapshot(&h, 0), 0, None).unwrap();
    assert_eq!(s.apply("[]").unwrap_err().code, "INVALID_FORMAT");
    assert_eq!(s.rev(), 0);
}

/// The largest revision a JS number holds exactly (`Number.MAX_SAFE_INTEGER`).
const MAX_SAFE: u64 = (1 << 53) - 1;

/// `json` (an `ops.subscribe` item) with `rev` replaced.
fn at_rev(json: &str, rev: u64) -> String {
    let mut v: Value = serde_json::from_str(json).unwrap();
    v["rev"] = json!(rev);
    v.to_string()
}

#[test]
fn unsafe_revisions_refused() {
    let h = history();
    let all = items(&h, 0);
    let e = Session::from_snapshot(&snapshot(&h, 0), MAX_SAFE + 1, None)
        .err()
        .unwrap();
    assert_eq!(e.code, "INVALID_FORMAT");
    assert_eq!(e.details["what"], "rev");
    // At the largest safe rev the next item is unsafe: refused before replay, nothing changes.
    let mut s = Session::from_snapshot(&snapshot(&h, 0), MAX_SAFE, None).unwrap();
    let before = state_hash(s.project());
    for rev in [MAX_SAFE + 1, u64::MAX] {
        let e = s.apply(&at_rev(&all[0].1, rev)).unwrap_err();
        assert_eq!(e.code, "INVALID_FORMAT", "rev {rev}: {e:?}");
        assert_eq!(e.details["what"], "rev");
        assert_eq!(s.rev(), MAX_SAFE);
        assert_eq!(state_hash(s.project()), before);
    }
    // From a lower rev an unsafe item is refused the same way, not reported as a gap with an
    // inexact `got`.
    let mut s = Session::from_snapshot(&snapshot(&h, 0), 0, None).unwrap();
    let e = s.apply(&at_rev(&all[0].1, MAX_SAFE + 2)).unwrap_err();
    assert_eq!(e.code, "INVALID_FORMAT");
    assert_eq!(s.rev(), 0);
}

#[test]
fn replay_failure_has_a_client_fix() {
    let h = history();
    let all = items(&h, 0);
    let mut s = Session::from_snapshot(&snapshot(&h, 5), 5, None).unwrap();
    let before = state_hash(s.project());
    // Rev 6 with a binding its ops never allocate: the replay refuses it.
    let mut item: Value = serde_json::from_str(&all[5].1).unwrap();
    item["bindings"]["$bogus"] = json!("clip-bogus");
    let e = s.apply(&item.to_string()).unwrap_err();
    assert_eq!(e.code, "REPLAY_FAILED", "{e:?}");
    // fin-core's code and details stay; the fix is the client's, not "restore from a backup".
    assert_eq!(e.details["txId"], item["tx"]["txId"]);
    assert!(e.details["cause"]["code"].is_string(), "{e:?}");
    let fix = e.fix.as_deref().unwrap_or_default();
    assert!(fix.contains("snapshot.get"), "{fix}");
    assert!(!fix.contains("backup"), "{fix}");
    assert_eq!(s.rev(), 5);
    assert_eq!(state_hash(s.project()), before);
    // The untampered item still applies.
    assert_eq!(s.apply(&all[5].1).unwrap(), 6);
}

/// 6F Task 16: what the player reads of a timeline (its rate for the scheduler, its end to stop
/// at, its resolution for the canvas), from the speculative state frames show.
#[test]
fn timeline_facts_for_the_player() {
    let c = case(CASE);
    let timeline = c["timeline"].as_str().unwrap();
    let project: Project = upcast_snapshot(c["project"].clone()).unwrap();
    let text = serde_json::to_string(&c["project"]).unwrap();
    let s = Session::from_snapshot(&text, 1, None).unwrap();
    let info = s.timeline(timeline).unwrap();
    let tl = project.timelines.iter().find(|t| t.id == timeline).unwrap();
    let end = fin_core::view::timeline_end(tl).unwrap();
    assert!(end > Rational::zero());
    assert_eq!(
        serde_json::to_value(&info).unwrap(),
        json!({ "rate": tl.rate, "end": end, "resolution": tl.resolution })
    );
    let e = s.timeline("tl-missing").unwrap_err();
    assert_eq!(e.code, "NOT_FOUND");
    assert_eq!(e.details["kind"], "timeline");
}
