//! Captions from a transcript and their resync (plan 8C Task 19, Decision 22): the time map
//! through `sourceIn` and `speed`, the blocks' `source`, `caption.setWords` as a client op
//! (its checks, its rebase against a trim, its inverses after the flip) and `caption resync`
//! (same artifact, remapped by time, refusals).

use crate::common;
use crate::transcript_support;

use common::memlog::MemLog;
use common::stale::rebase_over;
use common::*;
use fin_core::compose::{caption_resync, captions_from_transcript};
use fin_core::history::LogView;
use fin_core::{
    ApplyMode, CaptionMerge, CaptionSetText, CaptionSetWords, CaptionSource, CaptionSplit, Edge,
    ItemTrim, MemIds, Op, Project, TrimMode, Word, apply_tx_mode,
};
use serde_json::json;
use transcript_support::*;

fn w(text: &str, start: &str, end: &str) -> Word {
    Word {
        text: text.into(),
        start: r(start),
        end: r(end),
    }
}

/// "Hello world" then, after a 1.1 s pause, "again".
fn hello() -> fin_core::analysis::Transcript {
    transcript(vec![
        word("Hello", 100, 500),
        word("world", 600, 900),
        word("again", 2000, 2300),
    ])
}

fn ops_json(ops: &[Op]) -> serde_json::Value {
    serde_json::to_value(ops).unwrap()
}

#[test]
fn captions_from_transcript_golden_ops() {
    let p = one_clip();
    let c = captions_from_transcript(&p, "c1", &hello(), &art('a'), None, "t3", "st1").unwrap();
    let source =
        |a: u32, b: u32| json!({"artifact": "ar:transcript:aaaaaaaaaaaaaaaa", "wordRange": [a, b]});
    assert_eq!(
        ops_json(&c.ops),
        json!([
            {"op": "item.insert", "id": "$cap1", "track": "t3", "at": "1/10", "duration": "4/5",
             "mode": "overwrite", "kind": "caption",
             "words": [{"text": "Hello", "start": "0", "end": "2/5"},
                       {"text": "world", "start": "1/2", "end": "4/5"}],
             "style": "st1", "source": source(0, 2)},
            {"op": "item.insert", "id": "$cap2", "track": "t3", "at": "2", "duration": "3/10",
             "mode": "overwrite", "kind": "caption",
             "words": [{"text": "again", "start": "0", "end": "3/10"}],
             "style": "st1", "source": source(2, 3)},
        ])
    );
    assert_eq!(c.echo["blocks"], json!(2));
    assert_eq!(c.echo["artifact"], json!("ar:transcript:aaaaaaaaaaaaaaaa"));
    assert_eq!(c.echo["words"]["words"], json!([0, 2]));
    assert_eq!(c.echo["words"]["timeline"], json!(["1/10", "23/10"]));
    // Committed as a client tx.
    let a = apply(&p, c.ops);
    assert_eq!(
        block(&a.project, "cap1")
            .source
            .as_ref()
            .unwrap()
            .word_range,
        [0, 2]
    );
}

#[test]
fn captions_map_through_source_in_and_speed() {
    // Timeline 2 s, source 1.5 s, speed 2: source s lands at 2 + (s − 1.5) / 2.
    let p = project_with(vec![clip_op("$c", secs(2), rat(3, 2), secs(2), secs(10))]);
    let t = transcript(vec![word("a", 2000, 2400), word("b", 2410, 3001)]);
    let c = captions_from_transcript(&p, "c1", &t, &art('a'), None, "t3", "st1").unwrap();
    let Op::ItemInsert(ins) = &c.ops[0] else {
        panic!("{:?}", c.ops)
    };
    // a: (2 − 1.5) / 2 = 1/4 to (2.4 − 1.5) / 2 = 9/20; b: 91/200 to 1501/2000; relative to
    // the block (at 2 + 1/4): a 0 to 1/5, b 41/200 to 1001/2000.
    assert_eq!(ins.at, rat(9, 4));
    assert_eq!(ins.duration, rat(1001, 2000));
    let fin_core::ItemBody::Caption { block } = &ins.body else {
        panic!()
    };
    assert_eq!(
        block.words,
        vec![
            Word {
                text: "a".into(),
                start: rat(0, 1),
                end: rat(1, 5)
            },
            Word {
                text: "b".into(),
                start: rat(41, 200),
                end: rat(1001, 2000)
            },
        ]
    );
}

#[test]
fn captions_drop_words_outside_clip() {
    // Source [1.5, 3.5): words 2 and 3 (midpoints 2.2 s, 3.2 s); word 1 (1.2 s) and 4 (4.2 s)
    // are outside. Word 3's end (3.4) is inside; a word the edge cuts keeps its visible part.
    let p = project_with(vec![clip_op("$c", secs(0), rat(3, 2), secs(1), secs(2))]);
    let t = numbered(6);
    let c = captions_from_transcript(&p, "c1", &t, &art('a'), None, "t3", "st1").unwrap();
    let words: Vec<String> = c
        .ops
        .iter()
        .flat_map(|op| match op {
            Op::ItemInsert(i) => match &i.body {
                fin_core::ItemBody::Caption { block } => {
                    block.words.iter().map(|w| w.text.clone()).collect()
                }
                _ => vec![],
            },
            _ => vec![],
        })
        .collect();
    assert_eq!(words, ["w2", "w3"]);
    assert_eq!(c.echo["words"]["words"], json!([2, 3]));
    // A range the clip does not show is refused.
    let wr = fin_core::analysis::WordRange { first: 1, last: 2 };
    let e = captions_from_transcript(&p, "c1", &t, &art('a'), Some(wr), "t3", "st1").unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["reason"]),
        ("WORD_RANGE_INVALID", &json!("outsideClip"))
    );
    // A clip that shows no word: no ops.
    let q = project_with(vec![clip_op(
        "$c",
        secs(0),
        rat(41, 100),
        secs(1),
        rat(1, 2),
    )]);
    let c = captions_from_transcript(&q, "c1", &t, &art('a'), None, "t3", "st1").unwrap();
    assert!(c.ops.is_empty());
    assert_eq!(c.echo["blocks"], json!(0));
    // A caption is not a clip.
    let e = captions_from_transcript(&p, "t3", &t, &art('a'), None, "t3", "st1").unwrap_err();
    assert_eq!(e.code, "NOT_FOUND");
}

#[test]
fn captions_set_source_artifact_and_word_range() {
    let p = one_clip();
    let t = numbered(8); // a word a second: every pause (0.6 s) starts a block
    let wr = fin_core::analysis::WordRange { first: 2, last: 4 };
    let c = captions_from_transcript(&p, "c1", &t, &art('b'), Some(wr), "t3", "st1").unwrap();
    let a = apply(&p, c.ops);
    let sources: Vec<CaptionSource> = a.project.timelines[0].tracks[2]
        .items
        .iter()
        .map(|i| block(&a.project, &i.id).source.clone().unwrap())
        .collect();
    let want: Vec<CaptionSource> = (2..5)
        .map(|k| CaptionSource {
            artifact: "ar:transcript:bbbbbbbbbbbbbbbb".into(),
            word_range: [k, k + 1],
        })
        .collect();
    assert_eq!(sources, want);
}

/// `cap1` from [`hello`]'s first block: "Hello world", [1/10, 9/10).
fn with_captions() -> Project {
    let p = one_clip();
    let c = captions_from_transcript(&p, "c1", &hello(), &art('a'), None, "t3", "st1").unwrap();
    apply(&p, c.ops).project
}

fn set_words(item: &str, words: Vec<Word>, source: Option<CaptionSource>) -> Op {
    CaptionSetWords {
        item: item.into(),
        words,
        source,
    }
    .into()
}

#[test]
fn set_words_accepted_from_clients_with_checks() {
    let p = with_captions(); // cap1: 4/5 s long
    let good = vec![w("Hi", "0", "1/5"), w("there", "1/5", "4/5")];
    let a = try_apply(&p, vec![set_words("cap1", good.clone(), None)]).unwrap();
    assert_eq!(block(&a.project, "cap1").words, good);
    let refused =
        |words: Vec<Word>| try_apply(&p, vec![set_words("cap1", words, None)]).unwrap_err();
    for (words, code) in [
        (vec![], "INVALID_OP"),
        (vec![w("a\u{1}b", "0", "1/5")], "INVALID_OP"),
        (vec![w("a\u{202E}b", "0", "1/5")], "INVALID_OP"),
        (vec![w(" \u{3000}", "0", "1/5")], "INVALID_OP"),
        (vec![w("", "0", "1/5")], "INVALID_OP"),
        (vec![w("a", "1/5", "1/10")], "INVALID_OP"),
        (vec![w("a", "0", "2/5"), w("b", "1/5", "3/5")], "INVALID_OP"),
        (vec![w("a", "-1/10", "1/5")], "INVALID_RANGE"),
        (vec![w("a", "0", "9/10")], "INVALID_RANGE"),
        (
            (0..=fin_core::captions::MAX_CAPTION_WORDS)
                .map(|_| w("x", "0", "0"))
                .collect(),
            "CAPTION_TOO_LONG",
        ),
    ] {
        let n = words.len();
        let e = refused(words);
        assert_eq!(e.code, code, "{n} words: {e:?}");
        assert_eq!(e.details["opIndex"], json!(0));
    }
    // The source's shape.
    for source in [
        CaptionSource {
            artifact: "free text".into(),
            word_range: [0, 2],
        },
        CaptionSource {
            artifact: art('a').to_string(),
            word_range: [2, 2],
        },
    ] {
        let e = try_apply(&p, vec![set_words("cap1", good.clone(), Some(source))]).unwrap_err();
        assert_eq!(e.code, "INVALID_OP", "{e:?}");
    }
    // A locked track.
    let mut locked = p.clone();
    locked.timelines[0].tracks[2].lock = true;
    let e = try_apply(&locked, vec![set_words("cap1", good.clone(), None)]).unwrap_err();
    assert_eq!(e.code, "TRACK_LOCKED");
    // Internal applies keep times outside the item and are not re-judged.
    let out = vec![w("a", "-1", "1/5")];
    let internal = apply_tx_mode(
        &p,
        &tx(vec![set_words("cap1", out, None)]),
        &mut MemIds::after(&p),
        ApplyMode::Internal,
    );
    assert!(internal.is_ok());
}

/// A client's word holds at most the transcript's per-word byte cap (#728 O3), counted in
/// UTF-8 bytes; inverses and other internal applies are not re-judged.
#[test]
fn set_words_caps_each_word_at_the_transcript_word_bytes() {
    use fin_core::analysis::MAX_WORD_BYTES;
    let p = with_captions();
    let words = |text: String| vec![w(&text, "0", "1/5"), w("b", "1/5", "4/5")];
    for at_cap in ["x".repeat(MAX_WORD_BYTES), "é".repeat(MAX_WORD_BYTES / 2)] {
        assert!(try_apply(&p, vec![set_words("cap1", words(at_cap), None)]).is_ok());
    }
    for over in [
        "x".repeat(MAX_WORD_BYTES + 1),
        "é".repeat(MAX_WORD_BYTES / 2 + 1),
    ] {
        let bytes = over.len();
        let e = try_apply(&p, vec![set_words("cap1", words(over), None)]).unwrap_err();
        assert_eq!(e.code, "INVALID_OP", "{e:?}");
        assert_eq!(e.details["word"], json!(0));
        assert_eq!(e.details["max"], json!(MAX_WORD_BYTES));
        assert_eq!(e.details["actual"], json!(bytes));
    }
    let long = words("x".repeat(MAX_WORD_BYTES + 1));
    let tx_ = tx(vec![set_words("cap1", long, None)]);
    assert!(apply_tx_mode(&p, &tx_, &mut MemIds::after(&p), ApplyMode::Internal).is_ok());
}

/// A caption's source is a transcript: a well-formed ref of another kind (built-in or a
/// pack's) is refused (#728 O3).
#[test]
fn set_words_source_must_be_a_transcript() {
    let p = with_captions();
    let good = vec![w("Hi", "0", "1/5"), w("there", "1/5", "4/5")];
    for artifact in [
        "ar:scenes:aaaaaaaaaaaaaaaa",
        "ar:@acme/vision:faces:aaaaaaaaaaaaaaaa",
    ] {
        let source = CaptionSource {
            artifact: artifact.into(),
            word_range: [0, 2],
        };
        let e = try_apply(&p, vec![set_words("cap1", good.clone(), Some(source))]).unwrap_err();
        assert_eq!(e.code, "INVALID_OP", "{artifact}: {e:?}");
        assert_eq!(e.details["reason"], json!("kind"), "{artifact}");
        assert_eq!(e.details["artifact"], json!(artifact));
    }
}

fn start_trim(item: &str, delta: &str) -> Op {
    ItemTrim {
        item: item.into(),
        edge: Edge::Start,
        delta: r(delta),
        mode: TrimMode::Overwrite,
        alone: false,
    }
    .into()
}

#[test]
fn set_words_rebases_against_concurrent_trim() {
    let p = with_captions(); // cap1 [1/10, 9/10), words "Hello" 0..2/5, "world" 1/2..4/5
    let ours = set_words(
        "cap1",
        vec![w("Hi", "1/5", "2/5"), w("all", "1/2", "4/5")],
        None,
    );
    let trim = start_trim("cap1", "1/10");
    // Their trim first, our stale setWords rebased: word times move with the content.
    let ab = rebase_over(&p, vec![trim.clone()], vec![ours.clone()]).unwrap();
    // Our setWords first, their stale trim rebased.
    let ba = rebase_over(&p, vec![ours.clone()], vec![trim.clone()]).unwrap();
    assert_eq!(ab.applied.project, ba.applied.project);
    assert_eq!(
        block(&ab.applied.project, "cap1").words,
        vec![w("Hi", "1/10", "3/10"), w("all", "2/5", "7/10")]
    );
    // A trim that moves our words out of the caption: the stale op is refused at the head,
    // as a stale keyframe.set is.
    let deep = start_trim("cap1", "3/10");
    let e = rebase_over(&p, vec![deep.clone()], vec![ours.clone()]).unwrap_err();
    assert_eq!(e.code, "CONFLICT", "{e:?}");
    assert!(rebase_over(&p, vec![ours], vec![deep]).is_ok());
}

#[test]
fn set_words_source_moves_with_words() {
    let p = with_captions();
    let source = CaptionSource {
        artifact: art('c').to_string(),
        word_range: [4, 6],
    };
    let words = vec![w("Hi", "0", "1/5")];
    let a = apply(
        &p,
        vec![set_words("cap1", words.clone(), Some(source.clone()))],
    );
    assert_eq!(block(&a.project, "cap1").words, words);
    assert_eq!(block(&a.project, "cap1").source, Some(source));
    // The inverse restores the old words and source.
    assert_eq!(undo(&a), p);
    // No source: the block's goes.
    let a = apply(&p, vec![set_words("cap1", vec![w("Hi", "0", "1/5")], None)]);
    assert_eq!(block(&a.project, "cap1").source, None);
}

/// After the flip, inverses holding only `caption.setWords` (the undo of `caption.setText`,
/// `caption.split`, `caption.merge`) still undo, redo and copy, after a start trim moved their
/// words outside the caption, and replay.
#[test]
fn set_words_inverses_still_apply_after_the_flip() {
    for edit in [
        Op::from(CaptionSetText {
            item: "cap1".into(),
            text: "Hi there".into(),
        }),
        Op::from(CaptionSplit {
            item: "cap1".into(),
            word: 1,
            id: "$r".into(),
        }),
        Op::from(CaptionMerge {
            item: "cap1".into(),
            with: "cap2".into(),
            keep_source: false,
        }),
    ] {
        let mut log = MemLog::new(with_captions());
        log.fork("br", "main", 0);
        log.commit("br", "e1", "alice", vec![edit.clone()]);
        log.commit("br", "t1", BOB, vec![start_trim("cap1", "1/5")]);
        log.undo("br", "alice", "u1")
            .unwrap_or_else(|e| panic!("{edit:?}: {e:?}"));
        // Undoing the edit equals trimming the original: the inverse's times mapped through
        // the trim (the first now starts before the caption, kept).
        let trimmed = apply(&with_captions(), vec![start_trim("cap1", "1/5")]).project;
        assert_eq!(
            block(&log.state("br"), "cap1"),
            block(&trimmed, "cap1"),
            "{edit:?}"
        );
        log.redo("br", "alice", "r1")
            .unwrap_or_else(|e| panic!("{edit:?}: {e:?}"));
        log.undo("br", "alice", "u2")
            .unwrap_or_else(|e| panic!("{edit:?}: {e:?}"));
        // A merge copies the undos, which re-run internally (their root is an undo).
        let merged = log.merge("br", "main", "alice", "m1", false);
        assert!(merged.is_ok(), "{edit:?}: {merged:?}");
        assert_eq!(log.state("main"), log.state("br"), "{edit:?}");
        // Replay of every record main holds.
        let mut s = with_captions();
        for rec in log.records("main", 0, log.head_seq("main")).unwrap() {
            let c = rec.committed().unwrap();
            s = fin_core::apply_committed(&s, &c.tx, &c.bindings)
                .unwrap_or_else(|e| panic!("{edit:?}: {e:?}"))
                .project;
        }
        assert_eq!(s, log.state("main"), "{edit:?}");
    }
}

// ---- caption resync ----

fn resync_err(
    p: &Project,
    current: &fin_core::analysis::Transcript,
    current_ref: char,
    original: Option<(char, &fin_core::analysis::Transcript)>,
) -> fin_core::CoreError {
    let orig_ref = original.map(|(c, _)| art(c));
    let original = original.map(|(_, t)| (orig_ref.as_ref().unwrap(), t));
    caption_resync(p, "cap1", current, &art(current_ref), original).unwrap_err()
}

#[test]
fn resync_same_artifact_golden() {
    let p = with_captions();
    let edited = apply(
        &p,
        vec![
            CaptionSetText {
                item: "cap1".into(),
                text: "Hullo there".into(),
            }
            .into(),
        ],
    )
    .project;
    let c = caption_resync(&edited, "cap1", &hello(), &art('a'), None).unwrap();
    assert_eq!(
        ops_json(&c.ops),
        json!([{"op": "caption.setWords", "item": "cap1",
                "words": [{"text": "Hello", "start": "0", "end": "2/5"},
                          {"text": "world", "start": "1/2", "end": "4/5"}],
                "source": {"artifact": "ar:transcript:aaaaaaaaaaaaaaaa", "wordRange": [0, 2]}}])
    );
    assert_eq!(c.echo["remapped"], json!(false));
    assert_eq!(c.echo["words"]["words"], json!([0, 1]));
    // Unchanged: nothing to write.
    let c = caption_resync(&p, "cap1", &hello(), &art('a'), None).unwrap();
    assert!(c.ops.is_empty());
    assert_eq!(c.echo["outcome"], json!("noop"));
    // After a start trim the words keep their place on the timeline; the one the caption no
    // longer shows is left out and the source narrows to the words shown.
    let trimmed = apply(&edited, vec![start_trim("cap1", "1/2")]).project;
    let c = caption_resync(&trimmed, "cap1", &hello(), &art('a'), None).unwrap();
    assert_eq!(
        ops_json(&c.ops)[0]["words"],
        json!([{"text": "world", "start": "0", "end": "3/10"}])
    );
    assert_eq!(ops_json(&c.ops)[0]["source"]["wordRange"], json!([1, 2]));
}

#[test]
fn resync_keeps_the_caption_time_scale() {
    // A clip at speed 2: the caption's words run at half the source's pace; a resync restores
    // them exactly.
    let p = project_with(vec![clip_op("$c", secs(0), secs(0), secs(2), secs(5))]);
    let c = captions_from_transcript(&p, "c1", &hello(), &art('a'), None, "t3", "st1").unwrap();
    let made = apply(&p, c.ops).project;
    let edited = apply(
        &made,
        vec![
            CaptionSetText {
                item: "cap1".into(),
                text: "x y".into(),
            }
            .into(),
        ],
    )
    .project;
    let c = caption_resync(&edited, "cap1", &hello(), &art('a'), None).unwrap();
    let a = apply(&edited, c.ops);
    assert_eq!(block(&a.project, "cap1"), block(&made, "cap1"));
}

#[test]
fn resync_remaps_by_time_after_insertion_before_range() {
    let p = with_captions(); // words 0..2 of hello()
    // A newer transcript found a word before the range: indices shift, times hold.
    let newer = transcript(vec![
        word("Oh", 0, 60),
        word("Hello", 110, 500),
        word("world", 590, 900),
        word("again", 2000, 2300),
    ]);
    let orig = hello();
    let c = caption_resync(&p, "cap1", &newer, &art('b'), Some((&art('a'), &orig))).unwrap();
    assert_eq!(
        ops_json(&c.ops),
        json!([{"op": "caption.setWords", "item": "cap1",
                "words": [{"text": "Hello", "start": "1/100", "end": "2/5"},
                          {"text": "world", "start": "49/100", "end": "4/5"}],
                "source": {"artifact": "ar:transcript:bbbbbbbbbbbbbbbb", "wordRange": [1, 3]}}])
    );
    assert_eq!(c.echo["remapped"], json!(true));
    assert_eq!(c.echo["from"], json!("ar:transcript:aaaaaaaaaaaaaaaa"));
    let a = apply(&p, c.ops);
    assert_eq!(
        block(&a.project, "cap1").source.as_ref().unwrap().artifact,
        art('b').to_string()
    );
}

#[test]
fn resync_remaps_by_time_after_deletion_inside_range() {
    // cap1 holds "one two three" (words 0..3); the newer transcript lost "two".
    let p = one_clip();
    let orig = transcript(vec![
        word("one", 0, 300),
        word("two", 300, 600),
        word("three", 600, 900),
    ]);
    let c = captions_from_transcript(&p, "c1", &orig, &art('a'), None, "t3", "st1").unwrap();
    let p = apply(&p, c.ops).project;
    let newer = transcript(vec![word("one", 0, 300), word("three", 600, 900)]);
    let c = caption_resync(&p, "cap1", &newer, &art('b'), Some((&art('a'), &orig))).unwrap();
    assert_eq!(
        ops_json(&c.ops)[0]["words"],
        json!([{"text": "one", "start": "0", "end": "3/10"},
               {"text": "three", "start": "3/5", "end": "9/10"}])
    );
    assert_eq!(ops_json(&c.ops)[0]["source"]["wordRange"], json!([0, 2]));
}

#[test]
fn resync_remap_empty_or_ambiguous_refused() {
    let p = with_captions(); // span 100..900 ms of hello()
    let orig = hello();
    // No word in the span.
    let empty = transcript(vec![word("again", 2000, 2300)]);
    let e = resync_err(&p, &empty, 'b', Some(('a', &orig)));
    assert_eq!(
        (e.code.as_str(), &e.details["reason"]),
        ("WORD_RANGE_INVALID", &json!("remapEmpty"))
    );
    // A word the span's end cuts in its middle half.
    let cut = transcript(vec![word("Hello", 100, 500), word("worldly", 600, 1200)]);
    let e = resync_err(&p, &cut, 'b', Some(('a', &orig)));
    assert_eq!(
        (e.code.as_str(), &e.details["reason"]),
        ("WORD_RANGE_INVALID", &json!("remapAmbiguous"))
    );
    assert_eq!(e.details["sourceMs"], json!([100, 900]));
    // An edge near a word's end is not a cut (less than a quarter of it outside).
    let near = transcript(vec![word("Hello", 100, 500), word("world", 600, 960)]);
    assert!(caption_resync(&p, "cap1", &near, &art('b'), Some((&art('a'), &orig))).is_ok());
}

/// `remapAmbiguous` has a floor of 40 ms (#728, judge 2026-11-26): an edge less than 40 ms
/// inside a word on either side does not cut it, however short the word; the word goes by its
/// midpoint. Long words keep the quarter rule.
#[test]
fn resync_remap_ambiguous_has_a_floor_in_ms() {
    let p = with_captions(); // span 100..900 ms of hello()
    let orig = hello();
    let resync = |last: fin_core::analysis::TWord| {
        let t = transcript(vec![word("Hello", 100, 500), last]);
        caption_resync(&p, "cap1", &t, &art('b'), Some((&art('a'), &orig)))
    };
    let ambiguous = |r: Result<fin_core::compose::Composed, fin_core::CoreError>| {
        matches!(r, Err(e) if e.code == "WORD_RANGE_INVALID"
            && e.details["reason"] == json!("remapAmbiguous"))
    };
    // A 40 ms word the end grazes 25 ms in: inside its middle half, under the floor.
    let r = resync(word("world", 875, 915));
    assert!(!ambiguous(r.clone()), "{r:?}");
    assert_eq!(
        ops_json(&r.unwrap().ops)[0]["source"]["wordRange"],
        json!([0, 2])
    );
    // A 100 ms word: 30 ms in is under the floor, 45 ms in (55 ms from its end) cuts it.
    assert!(!ambiguous(resync(word("world", 870, 970))));
    assert!(ambiguous(resync(word("world", 855, 955))));
    // 70 ms in but 30 ms from its end: under the floor on the end's side.
    assert!(!ambiguous(resync(word("world", 830, 930))));
    // Exactly the floor on either side cuts.
    assert!(ambiguous(resync(word("world", 860, 960))));
    assert!(ambiguous(resync(word("world", 840, 940))));
    // A 400 ms word 150 ms in still cuts it.
    assert!(ambiguous(resync(word("world", 750, 1150))));
}

/// The resync blind spots (#728, judge 2026-11-26), kept: a two-word caption whose outer
/// edges a trim held inward keeps only its inner edges exact, so no line through untouched
/// words is certain. Touching words give one inner point, and a line through it and a held
/// edge that holds the other edge inward fits: a resync of the same artifact is a noop, a remap
/// retimes the words by that line. Apart, the inner edges are two points no held edge's line
/// fits, and the words are timed by the span (the held edges). Either is off by at most the
/// held amounts; telling them apart needs the caption's clip or line, which its source does
/// not hold.
#[test]
fn resync_two_word_caption_held_at_both_edges_is_timed_by_a_held_edge() {
    let held = |orig: &fin_core::analysis::Transcript, words: Vec<Word>| {
        let p = one_clip();
        let c = captions_from_transcript(&p, "c1", orig, &art('a'), None, "t3", "st1").unwrap();
        let p = apply(&p, c.ops).project;
        let src = block(&p, "cap1").source.clone();
        apply(&p, vec![set_words("cap1", words, src)]).project
    };
    let remap = |p: &Project, orig: &fin_core::analysis::Transcript| {
        let c = caption_resync(p, "cap1", orig, &art('b'), Some((&art('a'), orig))).unwrap();
        ops_json(&c.ops)[0]["words"].clone()
    };
    // The import times caption = source - 1/10 s; the trim held "one" from 1/10 (not 0) and
    // "two" to 3/4 (not 4/5).
    let orig = transcript(vec![word("one", 100, 500), word("two", 500, 900)]);
    let p = held(&orig, vec![w("one", "1/10", "2/5"), w("two", "2/5", "3/4")]);
    let same = caption_resync(&p, "cap1", &orig, &art('a'), None).unwrap();
    assert_eq!(same.echo["outcome"], json!("noop"));
    // The line through (500 ms, 2/5) and (900 ms, 3/4) puts "one" at 1/20, not 0.
    assert_eq!(
        remap(&p, &orig),
        json!([{"text": "one", "start": "1/20", "end": "2/5"},
               {"text": "two", "start": "2/5", "end": "3/4"}])
    );
    // Apart (import: "one" 0..3/10, "two" 2/5..4/5): timed by the held edges.
    let orig = transcript(vec![word("one", 100, 400), word("two", 500, 900)]);
    let p = held(
        &orig,
        vec![w("one", "1/10", "3/10"), w("two", "2/5", "3/4")],
    );
    assert_eq!(
        remap(&p, &orig),
        json!([{"text": "one", "start": "1/10", "end": "11/32"},
               {"text": "two", "start": "17/40", "end": "3/4"}])
    );
}

/// A one-word caption retimed by hand passes as untouched (#728, judge 2026-11-26), kept: its
/// two edges are both a line's points and the edges a resync may hold, so a retime is another
/// line; the span line is the same line, so untouched and retimed resync alike.
#[test]
fn resync_one_word_retimed_equals_span_timing() {
    let p = one_clip();
    let orig = transcript(vec![word("one", 100, 500)]);
    let c = captions_from_transcript(&p, "c1", &orig, &art('a'), None, "t3", "st1").unwrap();
    let p = apply(&p, c.ops).project;
    let src = block(&p, "cap1").source.clone();
    let p = apply(
        &p,
        vec![set_words("cap1", vec![w("one", "1/10", "3/10")], src)],
    )
    .project;
    let same = caption_resync(&p, "cap1", &orig, &art('a'), None).unwrap();
    assert_eq!(same.echo["outcome"], json!("noop"));
    let c = caption_resync(&p, "cap1", &orig, &art('b'), Some((&art('a'), &orig))).unwrap();
    assert_eq!(
        ops_json(&c.ops)[0]["words"],
        json!([{"text": "one", "start": "1/10", "end": "3/10"}])
    );
}

/// A caption every word of which was retyped keeps no word matching its source, so `foreign`
/// has no edge to place the source's span by and merged content is not told from a retyping
/// (#728, judge 2026-11-26), kept: it is timed by its span. Since schema 13 a merge drops the
/// source (owner decision 2026-11-27), so merged content is skipped instead; a merge stored
/// before 13 (`keepSource`) still keeps one side's source and is timed by its span.
#[test]
fn resync_fully_retyped_caption_is_timed_by_its_span() {
    let p = with_captions(); // "Hello" 0..2/5, "world" 1/2..4/5 from 100..900 ms
    let src = block(&p, "cap1").source.clone();
    let typed = vec![
        w("foo", "0", "3/10"),
        w("bar", "3/10", "3/5"),
        w("baz", "3/5", "4/5"),
    ];
    let p = apply(&p, vec![set_words("cap1", typed, src)]).project;
    let c = caption_resync(&p, "cap1", &hello(), &art('a'), None).unwrap();
    assert_eq!(
        ops_json(&c.ops)[0]["words"],
        json!([{"text": "Hello", "start": "0", "end": "2/5"},
               {"text": "world", "start": "1/2", "end": "4/5"}])
    );
}

#[test]
fn resync_without_original_is_artifact_stale() {
    let p = with_captions();
    let e = resync_err(&p, &hello(), 'b', None);
    assert_eq!(e.code, "ARTIFACT_STALE");
    assert_eq!(
        e.details,
        json!({"artifact": "ar:transcript:aaaaaaaaaaaaaaaa",
               "current": "ar:transcript:bbbbbbbbbbbbbbbb"})
    );
    assert!(e.fix.as_deref().unwrap().contains("--from-transcript"));
    // A caption without a source is skipped (#728).
    let q = apply(&p, vec![set_words("cap1", vec![w("x", "0", "1/5")], None)]).project;
    let c = caption_resync(&q, "cap1", &hello(), &art('a'), None).unwrap();
    assert!(c.ops.is_empty());
    assert_eq!(
        c.echo,
        json!({"item": "cap1", "outcome": "noop", "reason": "noSource"})
    );
    // A source that is not an artifact ref (written before 8C) is stale.
    let src = CaptionSource {
        artifact: "whisper-1".into(),
        word_range: [0, 2],
    };
    let mut q = p.clone();
    q.timelines[0].tracks[2].items[0].body = match q.timelines[0].tracks[2].items[0].body.clone() {
        fin_core::ItemBody::Caption { mut block } => {
            block.source = Some(src);
            fin_core::ItemBody::Caption { block }
        }
        b => b,
    };
    assert_eq!(resync_err(&q, &hello(), 'a', None).code, "ARTIFACT_STALE");
}

#[test]
fn resync_original_ref_must_match_block_source() {
    let p = with_captions(); // cites 'a'
    let e = resync_err(&p, &hello(), 'b', Some(('c', &hello())));
    assert_eq!(e.code, "ARTIFACT_STALE");
    assert_eq!(
        e.details["artifact"],
        json!("ar:transcript:aaaaaaaaaaaaaaaa")
    );
}

#[test]
fn resync_commits_through_tx_commit() {
    let mut log = MemLog::new(with_captions());
    log.commit(
        "main",
        "e1",
        "alice",
        vec![
            CaptionSetText {
                item: "cap1".into(),
                text: "x y".into(),
            }
            .into(),
        ],
    );
    let c = caption_resync(&log.state("main"), "cap1", &hello(), &art('a'), None).unwrap();
    log.commit("main", "rs", "alice", c.ops);
    assert_eq!(
        block(&log.state("main"), "cap1"),
        block(&with_captions(), "cap1")
    );
    // Its undo restores the edited words.
    log.undo("main", "alice", "u1").unwrap();
    assert_eq!(
        block(&log.state("main"), "cap1")
            .words
            .iter()
            .map(|w| w.text.as_str())
            .collect::<Vec<_>>(),
        ["x", "y"]
    );
}

#[test]
fn set_words_takes_transcript_words_with_spaces() {
    // A transcript word may hold a space ("New York", "10 000" with a narrow no-break space):
    // a caption made of them resyncs (review S1).
    let p = one_clip();
    let t = transcript(vec![
        word("New York", 100, 500),
        word("10\u{202F}000", 600, 900),
    ]);
    let c = captions_from_transcript(&p, "c1", &t, &art('a'), None, "t3", "st1").unwrap();
    let made = apply(&p, c.ops).project;
    let edited = apply(
        &made,
        vec![
            CaptionSetText {
                item: "cap1".into(),
                text: "a b".into(),
            }
            .into(),
        ],
    )
    .project;
    let c = caption_resync(&edited, "cap1", &t, &art('a'), None).unwrap();
    let a = try_apply(&edited, c.ops).unwrap();
    assert_eq!(block(&a.project, "cap1"), block(&made, "cap1"));
}

#[test]
fn resync_refuses_a_caption_whose_words_left_its_source() {
    // cap1 ("Hello world", words 0..2) merged with a typed caption by a merge stored before
    // schema 13 (`keepSource`, replayed internally; one since has no source, #728): three
    // words, the source still two. Timing them from the source span would drop or stretch a
    // word (review S2).
    let p = with_captions();
    let typed: Op = fin_core::ItemInsert {
        id: "$t".into(),
        track: "t3".into(),
        at: r("9/10"),
        duration: r("1/2"),
        mode: fin_core::InsertMode::Overwrite,
        body: fin_core::ItemBody::Caption {
            block: fin_core::CaptionBlock {
                words: vec![w("typed", "0", "1/2")],
                style: "st1".into(),
                overrides: Default::default(),
                source: None,
            },
        },
    }
    .into();
    let p = apply(&p, vec![typed]).project;
    let merged = apply_tx_mode(
        &p,
        &tx(vec![
            CaptionMerge {
                item: "cap1".into(),
                with: "cap3".into(),
                keep_source: true,
            }
            .into(),
        ]),
        &mut MemIds::after(&p),
        ApplyMode::Internal,
    )
    .unwrap()
    .project;
    let e = caption_resync(&merged, "cap1", &hello(), &art('a'), None).unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["reason"]),
        ("ARTIFACT_STALE", &json!("wordsChanged"))
    );
    // An empty source range (a split of edited text can leave one) cites no words.
    let mut q = p.clone();
    if let fin_core::ItemBody::Caption { block } = &mut q.timelines[0].tracks[2].items[0].body {
        block.source.as_mut().unwrap().word_range = [1, 1];
    }
    let e = caption_resync(&q, "cap1", &hello(), &art('a'), None).unwrap_err();
    assert_eq!(e.details["reason"], json!("wordsChanged"));
    // The same text split otherwise still resyncs ("Hello world" as one word, its times
    // from the span).
    let mut q = p.clone();
    if let fin_core::ItemBody::Caption { block } = &mut q.timelines[0].tracks[2].items[0].body {
        block.words = vec![w("Hello world", "0", "4/5")];
    }
    assert!(caption_resync(&q, "cap1", &hello(), &art('a'), None).is_ok());
}

#[test]
fn resync_after_a_trim_into_the_first_word_is_a_noop() {
    // The clip starts inside "Hello" (source 300 ms): the import holds its start at 0. A resync
    // straight after, and after a start trim into "world", changes nothing (review S3).
    let p = project_with(vec![clip_op("$c", secs(0), rat(3, 10), secs(1), secs(5))]);
    let c = captions_from_transcript(&p, "c1", &hello(), &art('a'), None, "t3", "st1").unwrap();
    let made = apply(&p, c.ops).project;
    let c = caption_resync(&made, "cap1", &hello(), &art('a'), None).unwrap();
    assert!(c.ops.is_empty(), "{:?}", c.ops);
    let trimmed = apply(&made, vec![start_trim("cap1", "7/20")]).project;
    let c = caption_resync(&trimmed, "cap1", &hello(), &art('a'), None).unwrap();
    assert!(c.ops.is_empty(), "{:?}", c.ops);
}

#[test]
fn captions_fit_blocks_under_a_frame() {
    // A one-word block of 20 ms with room after it grows to a frame (review S6).
    let p = one_clip();
    let t = transcript(vec![word("a", 0, 20), word("b", 2000, 2400)]);
    let c = captions_from_transcript(&p, "c1", &t, &art('a'), None, "t3", "st1").unwrap();
    let Op::ItemInsert(first) = &c.ops[0] else {
        panic!()
    };
    assert_eq!(first.duration, rat(1, 30));
    apply(&p, c.ops);
    // With a style splitting at 10 ms pauses there is no room: the short block joins its
    // neighbour, the one after it when it is the first, else the one before.
    let style: Op = serde_json::from_value(
        json!({"op": "style.add", "id": "$s", "name": "Tight", "from": "preset:bold",
               "set": {"gap": "1/100"}}),
    )
    .unwrap();
    let p = apply(&p, vec![style]).project;
    let t = transcript(vec![word("a", 0, 20), word("b", 30, 400)]);
    let c = captions_from_transcript(&p, "c1", &t, &art('a'), None, "t3", "st2").unwrap();
    assert_eq!(c.echo["blocks"], json!(1));
    let a = apply(&p, c.ops);
    let b = block(&a.project, "cap1");
    assert_eq!(
        b.words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(),
        ["a", "b"]
    );
    assert_eq!(b.source.as_ref().unwrap().word_range, [0, 2]);
    let t = transcript(vec![
        word("a", 0, 300),
        word("b", 310, 330),
        word("c", 340, 700),
    ]);
    let c = captions_from_transcript(&p, "c1", &t, &art('a'), None, "t3", "st2").unwrap();
    let a = apply(&p, c.ops);
    let b = block(&a.project, "cap1");
    assert_eq!(
        b.words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(),
        ["a", "b"]
    );
    assert_eq!(b.source.as_ref().unwrap().word_range, [0, 2]);
    assert_eq!(item(&a.project, "cap1").duration, rat(33, 100));
    assert_eq!(
        block(&a.project, "cap2")
            .source
            .as_ref()
            .unwrap()
            .word_range,
        [2, 3]
    );
}

#[test]
fn resync_remap_anchors_on_inner_edges() {
    // The clip starts inside "Hello" (source 300 ms): the import held its start at 0. A newer
    // transcript remaps by time through the words' inner edges ("Hello"'s end, "world"'s
    // start), not the held span, so "world" keeps its place (source 590 ms at 0.29 s).
    let p = project_with(vec![clip_op("$c", secs(0), rat(3, 10), secs(1), secs(5))]);
    let c = captions_from_transcript(&p, "c1", &hello(), &art('a'), None, "t3", "st1").unwrap();
    let made = apply(&p, c.ops).project;
    let newer = transcript(vec![
        word("Oh", 0, 60),
        word("Hello", 110, 500),
        word("world", 590, 900),
    ]);
    let orig = hello();
    let c = caption_resync(&made, "cap1", &newer, &art('b'), Some((&art('a'), &orig))).unwrap();
    assert_eq!(
        ops_json(&c.ops)[0]["words"],
        json!([{"text": "Hello", "start": "0", "end": "1/5"},
               {"text": "world", "start": "29/100", "end": "3/5"}])
    );
}

#[test]
fn resync_restores_retyped_words_by_the_span() {
    // A missed word typed in, or a typo split: the count differs but the caption still stands
    // for its source; the resync restores the words on the source's span (re-review 4).
    let p = with_captions();
    for text in ["Hello there world", "Hel lo world", "x y z"] {
        let edited = apply(
            &p,
            vec![
                CaptionSetText {
                    item: "cap1".into(),
                    text: text.into(),
                }
                .into(),
            ],
        )
        .project;
        let c = caption_resync(&edited, "cap1", &hello(), &art('a'), None)
            .unwrap_or_else(|e| panic!("{text}: {e:?}"));
        let a = apply(&edited, c.ops);
        assert_eq!(block(&a.project, "cap1"), block(&p, "cap1"), "{text}");
    }
}

#[test]
fn resync_rewrites_retimed_words() {
    // A client kept the texts and the source but moved the times: not untouched, so the resync
    // puts the transcript's times back (re-review 3).
    let p = with_captions();
    let source = block(&p, "cap1").source.clone();
    let retimed = apply(
        &p,
        vec![set_words(
            "cap1",
            vec![w("Hello", "0", "1/10"), w("world", "1/2", "4/5")],
            source,
        )],
    )
    .project;
    let c = caption_resync(&retimed, "cap1", &hello(), &art('a'), None).unwrap();
    assert_eq!(c.ops.len(), 1, "{:?}", c.echo);
    let a = apply(&retimed, c.ops);
    assert_eq!(block(&a.project, "cap1"), block(&p, "cap1"));
}

#[test]
fn resync_of_a_caption_showing_no_word_is_remap_empty() {
    // Untouched words all hidden by a trim: nothing to show, not a noop.
    let p = with_captions(); // cap1 [1/10, 9/10): Hello 0..2/5, world 1/2..4/5
    let mut q = p.clone();
    if let fin_core::ItemBody::Caption { block } = &mut q.timelines[0].tracks[2].items[0].body {
        for w in &mut block.words {
            w.start = (w.start - r("2")).unwrap();
            w.end = (w.end - r("2")).unwrap();
        }
    }
    let e = caption_resync(&q, "cap1", &hello(), &art('a'), None).unwrap_err();
    assert_eq!(e.details["reason"], json!("remapEmpty"));
    assert_eq!(e.details["remapped"], json!(false));
}

#[test]
fn captions_do_not_grow_over_a_caption_after_them() {
    // The last block (20 ms) would grow to a frame over a caption already on the track 5 ms
    // after it: it joins the block before it instead (re-review, S6).
    let p = one_clip();
    let typed: Op = fin_core::ItemInsert {
        id: "$t".into(),
        track: "t3".into(),
        at: r("81/40"),
        duration: r("1/2"),
        mode: fin_core::InsertMode::Overwrite,
        body: fin_core::ItemBody::Caption {
            block: fin_core::CaptionBlock {
                words: vec![w("typed", "0", "1/2")],
                style: "st1".into(),
                overrides: Default::default(),
                source: None,
            },
        },
    }
    .into();
    let p = apply(&p, vec![typed]).project;
    let t = transcript(vec![word("a", 1000, 1400), word("b", 2000, 2020)]);
    let c = captions_from_transcript(&p, "c1", &t, &art('a'), None, "t3", "st1").unwrap();
    assert_eq!(c.echo["blocks"], json!(1));
    let a = apply(&p, c.ops);
    let typed_after = a.project.timelines[0].tracks[2]
        .items
        .iter()
        .find(|i| i.start == r("81/40"));
    assert_eq!(typed_after.map(|i| i.duration), Some(r("1/2")));
}

#[test]
fn resync_rewrites_a_first_word_moved_outward() {
    // A held edge only ever moves inward: a first word started earlier by a client is a retime,
    // rewritten (by the span, which the moved edge now bounds), not a noop.
    let p = with_captions(); // cap1 [1/10, 9/10): Hello 0..2/5, world 1/2..4/5
    let p = apply(&p, vec![start_trim("cap1", "-1/10")]).project; // Hello 1/10..1/2
    let source = block(&p, "cap1").source.clone();
    let moved = vec![w("Hello", "0", "1/2"), w("world", "3/5", "9/10")];
    let retimed = apply(&p, vec![set_words("cap1", moved, source)]).project;
    let c = caption_resync(&retimed, "cap1", &hello(), &art('a'), None).unwrap();
    assert_eq!(c.ops.len(), 1, "{:?}", c.echo);
    assert!(c.echo.get("outcome").is_none());
}

#[test]
fn resync_restores_words_added_at_an_edge_or_stuttered() {
    // A word typed at the caption's edge, or a stutter, stays inside the source's span:
    // timed by it, not refused (stand-in review S2).
    let p = with_captions();
    for text in ["Oh Hello world", "Hello world again", "Hello Hello world"] {
        let edited = apply(
            &p,
            vec![
                CaptionSetText {
                    item: "cap1".into(),
                    text: text.into(),
                }
                .into(),
            ],
        )
        .project;
        let c = caption_resync(&edited, "cap1", &hello(), &art('a'), None)
            .unwrap_or_else(|e| panic!("{text}: {e:?}"));
        let a = apply(&edited, c.ops);
        assert_eq!(block(&a.project, "cap1"), block(&p, "cap1"), "{text}");
    }
}
