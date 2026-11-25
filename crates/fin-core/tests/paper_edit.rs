//! The paper edit (plan 8C Task 19, Decision 22, review focus 6): cuts inside the silence
//! between words on frame boundaries, mapped through `sourceIn` and `speed`; keep inverts the
//! ranges; fillers; one transaction with ripple; nothing to cut is a noop; and every builder
//! over transcripts is undone exactly.

mod common;
mod transcript_support;

use common::*;
use fin_core::analysis::{Transcript, WordRange};
use fin_core::compose::{PaperMode, caption_resync, captions_from_transcript, paper_edit};
use fin_core::{
    CaptionSetText, DeleteMode, InsertMode, ItemBody, ItemDelete, ItemInsert, ItemLink, ItemSplit,
    Op, Rational,
};
use serde_json::json;
use transcript_support::*;

fn wr(first: u32, last: u32) -> WordRange {
    WordRange { first, last }
}

/// Four words with uneven gaps: `w0` 0–410 ms, `w1` 1000–1400, `w2` 2030–2400, `w3`
/// 3000–3400.
fn four() -> Transcript {
    transcript(vec![
        word("w0", 0, 410),
        word("w1", 1000, 1400),
        word("w2", 2030, 2400),
        word("w3", 3000, 3400),
    ])
}

fn split(item: &str, offset: Rational, id: &str) -> Op {
    ItemSplit {
        item: item.into(),
        offset,
        id: id.into(),
    }
    .into()
}

fn ripple(item: &str) -> Op {
    ItemDelete {
        item: item.into(),
        mode: DeleteMode::Ripple,
    }
    .into()
}

#[test]
fn paper_cut_inside_silence_at_frame_boundary() {
    // 30 fps. Cutting w1: the gap 0.41–1.0 has its midpoint at 0.705, nearest boundary 21/30
    // = 0.7; the gap 1.4–2.03, midpoint 1.715, boundary 51/30 = 1.7.
    let p = one_clip();
    let c = paper_edit(&p, "c1", &four(), &[wr(1, 1)], PaperMode::Cut, false).unwrap();
    assert_eq!(
        c.ops,
        vec![
            split("c1", rat(17, 10), "$cut2"),
            split("c1", rat(7, 10), "$cut1"),
            ripple("$cut1")
        ]
    );
    assert_eq!(
        c.echo["removed"],
        json!([{"words": [1, 1], "timeline": ["7/10", "17/10"]}])
    );
    assert_eq!(c.echo["ranges"][0]["words"], json!([1, 1]));
    assert_eq!(c.echo["mode"], json!("cut"));
    // Through sourceIn 1.5 s and speed 2 at timeline 2 s: source s lands at 2 + (s − 1.5) / 2.
    // Words a 2.0–2.41, b 3.0–3.4, c 4.03–4.4 land at 2.25–2.455, 2.75–2.95, 3.265–3.45. The
    // gap before b has its midpoint at 2.6025 (boundary 78/30 = 2.6), the gap after it 3.1075
    // (93/30 = 3.1): offsets 3/5 and 11/10 from the clip's start.
    let q = project_with(vec![clip_op("$c", secs(2), rat(3, 2), secs(2), secs(4))]);
    let t = transcript(vec![
        word("a", 2000, 2410),
        word("b", 3000, 3400),
        word("c", 4030, 4400),
    ]);
    let c = paper_edit(&q, "c1", &t, &[wr(1, 1)], PaperMode::Cut, false).unwrap();
    assert_eq!(
        c.ops,
        vec![
            split("c1", rat(11, 10), "$cut2"),
            split("c1", rat(3, 5), "$cut1"),
            ripple("$cut1")
        ]
    );
    let a = apply(&q, c.ops);
    assert_eq!(
        rows(&a.project, 0),
        [
            ("c1".to_string(), secs(2), rat(3, 5), rat(3, 2)),
            ("c2".to_string(), rat(13, 5), rat(29, 10), rat(37, 10)),
        ]
    );
}

#[test]
fn paper_cut_short_gap_rule() {
    // The gap 1.005–1.02 s holds no frame boundary (1.0 and 31/30): the cut is the boundary
    // nearest the later word's start, 31/30 (the midpoint's nearest, 1.0, lies outside it).
    let t = transcript(vec![
        word("w0", 0, 400),
        word("w1", 1000, 1005),
        word("w2", 1020, 1400),
        word("w3", 3000, 3400),
    ]);
    let c = paper_edit(&one_clip(), "c1", &t, &[wr(2, 2)], PaperMode::Cut, false).unwrap();
    assert_eq!(
        c.ops,
        vec![
            split("c1", rat(11, 5), "$cut2"),
            split("c1", rat(31, 30), "$cut1"),
            ripple("$cut1")
        ]
    );
}

#[test]
fn paper_keep_inverts_ranges() {
    let p = one_clip();
    let keep = paper_edit(&p, "c1", &four(), &[wr(1, 1)], PaperMode::Keep, false).unwrap();
    // The runs before and after reach the clip's edges: removed from its start and to its end.
    assert_eq!(
        keep.ops,
        vec![
            split("c1", rat(17, 10), "$cut2"),
            split("c1", rat(7, 10), "$cut1"),
            ripple("$cut2"),
            ripple("c1"),
        ]
    );
    let cut = paper_edit(
        &p,
        "c1",
        &four(),
        &[wr(0, 0), wr(2, 3)],
        PaperMode::Cut,
        false,
    )
    .unwrap();
    assert_eq!(keep.ops, cut.ops);
    assert_eq!(keep.echo["mode"], json!("keep"));
    let a = apply(&p, keep.ops);
    assert_eq!(
        rows(&a.project, 0),
        [("c3".to_string(), secs(0), secs(1), rat(7, 10))]
    );
    // Keeping nothing is refused.
    let e = paper_edit(&p, "c1", &four(), &[], PaperMode::Keep, false).unwrap_err();
    assert_eq!(e.code, "INVALID_REQUEST");
}

#[test]
fn paper_no_fillers() {
    let p = one_clip();
    let mut t = four();
    t.words[1] = filler("um", 1000, 1400);
    let fillers = paper_edit(&p, "c1", &t, &[], PaperMode::Cut, true).unwrap();
    let cut = paper_edit(&p, "c1", &four(), &[wr(1, 1)], PaperMode::Cut, false).unwrap();
    assert_eq!(fillers.ops, cut.ops);
    // Kept ranges lose their fillers too.
    let keep = paper_edit(&p, "c1", &t, &[wr(0, 3)], PaperMode::Keep, true).unwrap();
    assert_eq!(keep.ops, cut.ops);
    // Without the flag a filler stays.
    let none = paper_edit(&p, "c1", &t, &[], PaperMode::Cut, false).unwrap();
    assert!(none.ops.is_empty());
}

#[test]
fn paper_one_transaction_ripple() {
    // c1 [0, 10) and c2 [10, 15): cutting w1 and w3 removes 1.0 s and 1.0 s, rippling c2.
    let p = project_with(vec![
        clip_op("$c", secs(0), secs(0), secs(1), secs(10)),
        clip_op("$d", secs(10), secs(20), secs(1), secs(5)),
    ]);
    let c = paper_edit(
        &p,
        "c1",
        &four(),
        &[wr(1, 1), wr(3, 3)],
        PaperMode::Cut,
        false,
    )
    .unwrap();
    // Gap w2–w3 2.4–3.0, midpoint 2.7 (81/30); w3 runs to the last word: to the clip's end.
    assert_eq!(
        c.ops,
        vec![
            split("c1", rat(27, 10), "$cut3"),
            split("c1", rat(17, 10), "$cut2"),
            split("c1", rat(7, 10), "$cut1"),
            ripple("$cut3"),
            ripple("$cut1"),
        ]
    );
    let a = apply(&p, c.ops);
    assert_eq!(
        rows(&a.project, 0),
        [
            ("c1".to_string(), secs(0), rat(7, 10), secs(0)),
            ("c4".to_string(), rat(7, 10), secs(1), rat(17, 10)),
            ("c2".to_string(), rat(17, 10), secs(5), secs(20)),
        ]
    );
    assert_well_formed(&a.project);
    // One transaction: one undo restores it.
    assert_eq!(undo(&a), p);
}

#[test]
fn paper_cuts_linked_members_too() {
    // c1 on t1 and its audio c2 on t2, linked: both split, the right parts linked, and the
    // delete takes the group.
    let audio: Op = ItemInsert {
        id: "$d".into(),
        track: "t2".into(),
        at: secs(0),
        duration: secs(10),
        mode: InsertMode::Ripple,
        body: ItemBody::Clip {
            asset: "$a".into(),
            source_in: secs(0),
            speed: secs(1),
        },
    }
    .into();
    let link: Op = ItemLink {
        items: vec!["$c".into(), "$d".into()],
        id: "$l".into(),
    }
    .into();
    let p = project_with(vec![
        clip_op("$c", secs(0), secs(0), secs(1), secs(10)),
        audio,
        link,
    ]);
    let c = paper_edit(&p, "c1", &four(), &[wr(1, 1)], PaperMode::Cut, false).unwrap();
    let a = apply(&p, c.ops);
    let starts = |t: usize| {
        rows(&a.project, t)
            .into_iter()
            .map(|r| (r.1, r.2))
            .collect::<Vec<_>>()
    };
    let want = vec![(secs(0), rat(7, 10)), (rat(7, 10), rat(83, 10))];
    assert_eq!(starts(0), want);
    assert_eq!(starts(1), want);
    assert_eq!(undo(&a), p);
}

#[test]
fn paper_nothing_to_cut_is_noop() {
    let p = one_clip();
    for (ranges, mode) in [(vec![], PaperMode::Cut), (vec![wr(0, 3)], PaperMode::Keep)] {
        let c = paper_edit(&p, "c1", &four(), &ranges, mode, false).unwrap();
        assert!(c.ops.is_empty(), "{mode:?}");
        assert_eq!(c.echo["outcome"], json!("noop"));
        assert_eq!(c.echo["removed"], json!([]));
    }
    // A range the clip does not show is refused, as any word range.
    let e = paper_edit(&p, "c1", &four(), &[wr(2, 9)], PaperMode::Cut, false).unwrap_err();
    assert_eq!(e.code, "WORD_RANGE_INVALID");
}

#[test]
fn builders_have_inverses() {
    let p = one_clip();
    let caps =
        captions_from_transcript(&p, "c1", &four(), &art('a'), None, "t3", "preset:bold").unwrap();
    let a = apply(&p, caps.ops);
    assert_eq!(undo(&a), p);
    let captioned = a.project;
    let edited = apply(
        &captioned,
        vec![
            CaptionSetText {
                item: "cap1".into(),
                text: "x".into(),
            }
            .into(),
        ],
    )
    .project;
    let rs = caption_resync(&edited, "cap1", &four(), &art('a'), None).unwrap();
    assert_eq!(rs.ops.len(), 1);
    let a = apply(&edited, rs.ops);
    assert_eq!(undo(&a), edited);
    for (ranges, mode) in [
        (vec![wr(1, 2)], PaperMode::Cut),
        (vec![wr(1, 2)], PaperMode::Keep),
    ] {
        let c = paper_edit(&captioned, "c1", &four(), &ranges, mode, true).unwrap();
        let a = apply(&captioned, c.ops);
        assert_eq!(undo(&a), captioned, "{mode:?}");
    }
}
