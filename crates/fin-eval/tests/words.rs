//! Word keep coverage and F1 (plan Decisions 4, 5 and 8), over projects built with fin-core's
//! own ops.

use std::sync::atomic::{AtomicUsize, Ordering};

use fin_core::{MemIds, Op, Project, Rational, SCHEMA_VERSION, Tx, apply_tx, new_project};
use fin_eval::words::{Coverage, Reference, Word, prf, us, word_keep_f1};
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
        ops,
    };
    let mut ids = MemIds::after(p);
    apply_tx(p, &tx, &mut ids).unwrap().project
}

fn media(id: &str, video: bool, audio: bool) -> Value {
    let mut v = json!({
        "op": "asset.add", "id": id, "kind": "media", "path": format!("media/{id}.mov"),
        "fingerprint": "fp", "duration": "60",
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
