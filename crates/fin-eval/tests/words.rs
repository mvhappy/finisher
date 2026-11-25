//! Word keep coverage and F1 (plan Decisions 4, 5 and 8), over projects built with fin-core's
//! own ops.

use std::sync::atomic::{AtomicUsize, Ordering};

use fin_core::{MemIds, Op, Project, Rational, SCHEMA_VERSION, Tx, apply_tx, new_project};
use fin_eval::checks::check;
use fin_eval::checks_inputs::Inputs;
use fin_eval::task::Pred;
use fin_eval::words::{Coverage, Reference, SILENCE_DB, Word, prf, us, word_keep_f1};
use serde_json::{Value, json};

fn apply(p: &Project, ops: Vec<Value>) -> Project {
    let ops: Vec<Op> = ops
        .into_iter()
        .map(|v| serde_json::from_value(v).unwrap())
        .collect();
    let tx = Tx {
        tx_id: "tx-test".into(),
        author: "test".into(),
        branch: "main".into(),
        base_rev: 0,
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops,
    };
    let mut ids = MemIds::after(p);
    apply_tx(p, &tx, &mut ids).unwrap().project
}

fn media(id: &str, video: bool, audio: bool) -> Value {
    let mut v = json!({
        "op": "asset.add", "id": id, "kind": "media", "location": {"root": {"kind": "project"}, "path": format!("media/{id}.mov")},
        "fingerprint": "fp2:0000000000000000000000000000000000000000000000000000000000000000", "duration": "60",
    });
    if video {
        v["video"] = json!({"width": 1920, "height": 1080, "rate": "30"});
    }
    if audio {
        v["audio"] = json!({"sampleRate": 48000, "channels": 2});
    }
    v
}

static NEXT: AtomicUsize = AtomicUsize::new(0);

fn clip(track: &str, at: &str, asset: &str, source_in: &str, dur: &str) -> Value {
    let id = format!("$c{}", NEXT.fetch_add(1, Ordering::Relaxed));
    json!({
        "op": "item.insert", "id": id, "track": track, "at": at, "duration": dur,
        "mode": "overwrite", "kind": "clip", "asset": asset, "sourceIn": source_in,
    })
}

/// A project with audio asset `a1` (and a/v asset `a2`), no items.
fn base() -> Project {
    let p = new_project("p1".into(), "Demo".into(), Rational::from_int(30)).unwrap();
    apply(&p, vec![media("$a", false, true), media("$b", true, true)])
}

fn word(id: &str, start_us: i64, end_us: i64) -> Word {
    Word {
        asset: "a1".into(),
        id: id.into(),
        start_us,
        end_us,
        text: id.into(),
        filler: false,
        speaker: None,
    }
}

fn kept(p: &Project, words: &[Word]) -> Vec<bool> {
    Coverage::of_timeline(p, &p.timelines[0])
        .unwrap()
        .kept(words)
        .unwrap()
}

#[test]
fn word_kept_at_half_coverage() {
    // The clip plays source [0, 1.5 s) of a1.
    let p = apply(&base(), vec![clip("t2", "0", "a1", "0", "3/2")]);
    let half = word("half", 1_000_000, 2_000_000); // 0.50 s of 1 s covered
    let under = word("under", 1_010_000, 2_010_000); // 0.49 s of 1 s covered
    assert_eq!(kept(&p, &[half, under]), [true, false]);
}

#[test]
fn ripple_does_not_change_word_f1() {
    let words: Vec<Word> = (0..10)
        .map(|i| word(&format!("w{i}"), i * 1_000_000, i * 1_000_000 + 800_000))
        .collect();
    let reference: Reference = serde_json::from_value(
        json!({"keep": [{"asset": "a1", "ranges": [[0, 3000000], [6000000, 9000000]]}]}),
    )
    .unwrap();
    // Keeps source 0–4 s and 6–9 s: w0–w3 and w6–w8.
    let p = apply(
        &base(),
        vec![
            clip("t2", "0", "a1", "0", "4"),
            clip("t2", "4", "a1", "6", "3"),
        ],
    );
    let before = word_keep_f1(&p, None, &words, &reference).unwrap();
    // A ripple insert at the start pushes both pieces later; a move swaps their order.
    let rippled = apply(
        &p,
        vec![json!({
            "op": "item.insert", "id": "$x", "track": "t2", "at": "0", "duration": "5",
            "mode": "ripple", "kind": "clip", "asset": "a2", "sourceIn": "0",
        })],
    );
    assert_eq!(
        word_keep_f1(&rippled, None, &words, &reference).unwrap(),
        before
    );
    assert!(before.recall == 1.0 && before.precision < 1.0, "{before:?}");
    let second = p.timelines[0].tracks[1].items[1].id.clone();
    let moved = apply(
        &p,
        vec![
            json!({"op": "item.move", "item": second, "track": "t2", "at": "20", "mode": "overwrite"}),
        ],
    );
    assert_eq!(
        word_keep_f1(&moved, None, &words, &reference).unwrap(),
        before
    );
}

#[test]
fn disabled_and_video_only_items_do_not_cover() {
    let w = [word("w", 1_000_000, 2_000_000)];
    // On the audio track it covers.
    let on_audio = apply(&base(), vec![clip("t2", "0", "a1", "0", "10")]);
    assert_eq!(kept(&on_audio, &w), [true]);
    // Muted, it does not.
    let muted = apply(
        &on_audio,
        vec![json!({"op": "track.set", "track": "t2", "path": "mute", "value": true})],
    );
    assert_eq!(kept(&muted, &w), [false]);
    // Another audio track soloed silences this one.
    let soloed = apply(
        &on_audio,
        vec![
            json!({"op": "track.add", "id": "$t", "timeline": "tl1", "kind": "audio"}),
            json!({"op": "track.set", "track": "t3", "path": "solo", "value": true}),
        ],
    );
    assert_eq!(kept(&soloed, &w), [false]);
    // A clip of the same span on the video track is silent.
    let mut words = w.to_vec();
    words[0].asset = "a2".into();
    let on_video = apply(&base(), vec![clip("t1", "0", "a2", "0", "10")]);
    assert_eq!(kept(&on_video, &words), [false]);
}

/// `p` with item `item`'s `audio.gain` at `db`.
fn gain(p: &Project, item: &str, db: f64) -> Project {
    apply(
        p,
        vec![json!({"op": "param.set", "item": item, "path": "audio.gain", "value": db})],
    )
}

/// `gainBelow {track: t2, range: 1–2 s, db: SILENCE_DB}` on `p`.
fn silent_by_gain_below(p: &Project) -> bool {
    let pred: Pred = serde_json::from_value(json!({
        "type": "gainBelow", "track": "t2", "range": {"startUs": 1_000_000, "endUs": 2_000_000},
        "db": SILENCE_DB,
    }))
    .unwrap();
    check(&pred, &Inputs::snapshot(p)).unwrap().0
}

#[test]
fn words_under_a_silent_gain_are_not_kept() {
    assert_eq!(SILENCE_DB, -60.0, "the floor mute-range's gainBelow uses");
    let w = [
        word("w", 1_000_000, 2_000_000),
        word("x", 5_000_000, 6_000_000),
    ];
    let p = apply(&base(), vec![clip("t2", "0", "a1", "0", "10")]);
    let c = p.timelines[0].tracks[1].items[0].id.clone();
    // Below the floor (and at the param's own floor of −96 dB) the words are not kept, and
    // gainBelow at the floor agrees the range is silent; at the floor itself both say it sounds.
    for (db, silent) in [(-96.0, true), (SILENCE_DB - 1.0, true), (SILENCE_DB, false)] {
        let q = gain(&p, &c, db);
        assert_eq!(kept(&q, &w), [!silent, !silent], "item gain {db} dB");
        assert_eq!(silent_by_gain_below(&q), silent, "gainBelow at {db} dB");
    }
    // Track gain adds: −20 dB on the track and −45 dB on the item is below the floor.
    let q = apply(
        &gain(&p, &c, -45.0),
        vec![json!({"op": "track.set", "track": "t2", "path": "gain", "value": -20.0})],
    );
    assert_eq!(kept(&q, &w), [false, false]);
    // Only the silent piece loses its words: mute 0–4 s of the clip.
    let split = apply(
        &p,
        vec![json!({"op": "item.split", "item": c, "offset": "4", "id": "$r"})],
    );
    assert_eq!(kept(&gain(&split, &c, -80.0), &w), [false, true]);
}

/// Audit RENDER-9: a range's plan keeps a keyframed gain's whole piece (here −80 dB at 0 s
/// rising to 0 dB at 10 s), so `gainBelow` reads only the part inside its range: −64 dB at most
/// over 1–2 s is below the floor, though the piece reaches 0 dB later.
#[test]
fn gain_below_reads_only_its_range_of_a_piece() {
    let p = apply(&base(), vec![clip("t2", "0", "a1", "0", "10")]);
    let c = p.timelines[0].tracks[1].items[0].id.clone();
    let key = |at: &str, db: f64| {
        json!({"op": "keyframe.set", "item": c, "path": "audio.gain", "at": at, "value": db,
            "interp": {"type": "linear"}})
    };
    let ramp = apply(&p, vec![key("0", -80.0), key("10", 0.0)]);
    assert!(silent_by_gain_below(&ramp));
    let late = apply(&p, vec![key("0", -80.0), key("5/2", 0.0)]);
    assert!(
        !silent_by_gain_below(&late),
        "−16 dB at 2 s is above the floor"
    );
}

#[test]
fn oracle_ranges_score_one() {
    let words: Vec<Word> = (0..8)
        .map(|i| word(&format!("w{i}"), i * 1_000_000, i * 1_000_000 + 600_000))
        .collect();
    let reference: Reference = serde_json::from_value(json!({
        "keep": [{"asset": "a1", "ranges": [[1000000, 1600000], [4000000, 6600000]]}]
    }))
    .unwrap();
    // The oracle: one clip per reference range, in order.
    let oracle = apply(
        &base(),
        vec![
            clip("t2", "0", "a1", "1", "3/5"),
            clip("t2", "3/5", "a1", "4", "13/5"),
        ],
    );
    let score = word_keep_f1(&oracle, None, &words, &reference).unwrap();
    assert_eq!((score.precision, score.recall, score.f1), (1.0, 1.0, 1.0));
    // The null solution (everything kept) keeps 8 words of which 4 (w1, w4, w5, w6) are wanted.
    let null = apply(&base(), vec![clip("t2", "0", "a1", "0", "10")]);
    let score = word_keep_f1(&null, None, &words, &reference).unwrap();
    assert_eq!((score.precision, score.recall), (0.5, 1.0));
    assert!(score.f1 < 1.0);
}

#[test]
fn prf_edges() {
    assert_eq!(prf(&[], &[]).f1, 1.0);
    assert_eq!(prf(&[false, false], &[true, false]).f1, 0.0);
    assert_eq!(us(1_500_000), "3/2".parse().unwrap());
}
