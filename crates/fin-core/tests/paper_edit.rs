//! The paper edit (plan 8C Task 19, Decision 22, review focus 6): cuts inside the silence
//! between words on frame boundaries, mapped through `sourceIn` and `speed`; keep inverts the
//! ranges; fillers; one transaction closing the ranges on the clip's track and its members'
//! (`track.closeRange`, #724); nothing to cut is a noop; and every builder over transcripts is
//! undone exactly.

use crate::common;
use crate::transcript_support;

use common::*;
use fin_core::analysis::{Transcript, WordRange};
use fin_core::compose::{Composed, PaperMode, caption_resync, captions_from_transcript};
use fin_core::{
    CaptionSetText, InsertMode, ItemBody, ItemInsert, ItemLink, ItemSplit, Op, Rational,
    TrackCloseRange,
};
use serde_json::json;
use transcript_support::*;

/// `compose::paper_edit` of a transcript read as `art('a')` (`tests/paper_left_behind.rs` covers
/// what the ref changes).
fn paper_edit(
    p: &fin_core::Project,
    clip: &str,
    t: &Transcript,
    ranges: &[WordRange],
    mode: PaperMode,
    no_fillers: bool,
) -> Result<Composed, fin_core::CoreError> {
    fin_core::compose::paper_edit(p, clip, t, &art('a'), ranges, mode, no_fillers)
}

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

fn close(track: &str, from: Rational, to: Rational) -> Op {
    TrackCloseRange {
        track: track.into(),
        from,
        to,
    }
    .into()
}

/// `close` on `t1`.
fn ripple(from: Rational, to: Rational) -> Op {
    close("t1", from, to)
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
            split("c1", rat(7, 10), "$cut1"),
            ripple(rat(7, 10), rat(17, 10))
        ]
    );
    assert_eq!(c.echo["tracks"], json!(["t1"]));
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
            split("c1", rat(3, 5), "$cut1"),
            ripple(rat(13, 5), rat(31, 10))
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
            split("c1", rat(31, 30), "$cut1"),
            ripple(rat(31, 30), rat(11, 5))
        ]
    );
}

#[test]
fn paper_keep_inverts_ranges() {
    let p = one_clip();
    let keep = paper_edit(&p, "c1", &four(), &[wr(1, 1)], PaperMode::Keep, false).unwrap();
    // The runs before and after reach the clip's edges: removed from its start and to its end,
    // trimming c1 (nothing to split).
    assert_eq!(
        keep.ops,
        vec![ripple(rat(17, 10), secs(10)), ripple(secs(0), rat(7, 10))]
    );
    // Away from the clip's edges keep and cut agree: keeping w1..w3 is cutting w0.
    let keep_tail = paper_edit(&p, "c1", &four(), &[wr(1, 3)], PaperMode::Keep, false).unwrap();
    let cut_head = paper_edit(&p, "c1", &four(), &[wr(0, 0)], PaperMode::Cut, false).unwrap();
    assert_eq!(keep_tail.ops, cut_head.ops);
    assert_eq!(keep.echo["mode"], json!("keep"));
    let a = apply(&p, keep.ops);
    assert_eq!(
        rows(&a.project, 0),
        [("c1".to_string(), secs(0), secs(1), rat(7, 10))]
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
    // c1 [0, 10) and c2 [10, 15): cutting w1 and w3 removes 1.0 s and 0.7 s, rippling c2.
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
    // Gap w2–w3 2.4–3.0, midpoint 2.7 (81/30); w3 is the last word: the cut stops at the
    // boundary nearest its end, 3.4 (102/30), and the tail stays.
    assert_eq!(
        c.ops,
        vec![
            split("c1", rat(27, 10), "$cut2"),
            ripple(rat(27, 10), rat(17, 5)),
            split("c1", rat(7, 10), "$cut1"),
            ripple(rat(7, 10), rat(17, 10)),
        ]
    );
    let a = apply(&p, c.ops);
    assert_eq!(
        rows(&a.project, 0),
        [
            ("c1".to_string(), secs(0), rat(7, 10), secs(0)),
            ("c4".to_string(), rat(7, 10), secs(1), rat(17, 10)),
            ("c3".to_string(), rat(17, 10), rat(33, 5), rat(17, 5)),
            ("c2".to_string(), rat(83, 10), secs(5), secs(20)),
        ]
    );
    assert_well_formed(&a.project);
    // One transaction: one undo restores it.
    assert_eq!(undo(&a), p);
}

#[test]
fn paper_cuts_linked_members_too() {
    // c1 on t1 and its audio c2 on t2, linked: both split at the same points, each deletes
    // its own removed piece, and the kept pieces of each segment are linked again.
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

#[test]
fn paper_cut_keeps_the_lead_in_and_tail() {
    // Words at 0.5–0.9, 1.5–1.9 and 2.5–2.9 s of a 10 s clip.
    let p = one_clip();
    let t = transcript(vec![
        word("a", 500, 900),
        word("b", 1500, 1900),
        word("c", 2500, 2900),
    ]);
    // Cutting the first word stops at the boundary nearest its start (15/30): the lead-in stays.
    let c = paper_edit(&p, "c1", &t, &[wr(0, 0)], PaperMode::Cut, false).unwrap();
    assert_eq!(
        c.ops,
        vec![
            split("c1", rat(1, 2), "$cut1"),
            ripple(rat(1, 2), rat(6, 5))
        ]
    );
    // Cutting the last word stops at the boundary nearest its end (87/30): the tail stays.
    let c = paper_edit(&p, "c1", &t, &[wr(2, 2)], PaperMode::Cut, false).unwrap();
    assert_eq!(
        c.ops,
        vec![
            split("c1", rat(11, 5), "$cut1"),
            ripple(rat(11, 5), rat(29, 10))
        ]
    );
    // Keep goes to the clip's edges.
    let k = paper_edit(&p, "c1", &t, &[wr(1, 1)], PaperMode::Keep, false).unwrap();
    assert_eq!(
        k.ops,
        vec![ripple(rat(11, 5), secs(10)), ripple(secs(0), rat(6, 5))]
    );
}

#[test]
fn paper_cut_snaps_to_a_clip_edge_under_a_frame() {
    // A clip starting off the frame grid, at 1/100 s: the first word starts at source 30 ms,
    // timeline 1/25, whose nearest boundary 1/30 would leave 7/300 s (under a frame) before
    // it: the removal reaches the clip's start.
    let p = project_with(vec![clip_op("$c", rat(1, 100), secs(0), secs(1), secs(5))]);
    let t = transcript(vec![word("a", 30, 400), word("b", 1000, 1400)]);
    let c = paper_edit(&p, "c1", &t, &[wr(0, 0)], PaperMode::Cut, false).unwrap();
    // Gap 0.41–1.01 s on the timeline, midpoint 0.71: boundary 21/30; offset 7/10 − 1/100.
    assert_eq!(c.ops, vec![ripple(rat(1, 100), rat(7, 10))]);
    // With room for a frame the lead-in stays: the word at source 100 ms (timeline 11/100,
    // boundary 1/10) leaves 9/100 s.
    let t = transcript(vec![word("a", 100, 400), word("b", 1000, 1400)]);
    let c = paper_edit(&p, "c1", &t, &[wr(0, 0)], PaperMode::Cut, false).unwrap();
    assert_eq!(
        c.ops,
        vec![
            split("c1", rat(9, 100), "$cut1"),
            ripple(rat(1, 10), rat(7, 10))
        ]
    );
}

#[test]
fn paper_cut_tie_takes_the_later_boundary() {
    // The gap 0.1–0.2 s has its midpoint at 4.5 frames: 5/30, not 4/30; the gap 0.6–1.5 s at
    // 31.5 frames: 32/30.
    let t = transcript(vec![
        word("a", 0, 100),
        word("b", 200, 600),
        word("c", 1500, 1900),
    ]);
    let c = paper_edit(&one_clip(), "c1", &t, &[wr(1, 1)], PaperMode::Cut, false).unwrap();
    assert_eq!(
        c.ops,
        vec![
            split("c1", rat(1, 6), "$cut1"),
            ripple(rat(1, 6), rat(16, 15))
        ]
    );
}

#[test]
fn paper_cut_merges_a_kept_piece_under_a_frame() {
    // Cutting w1 and w3 keeps w2 (1.02–1.03 s), but both cuts around it land on 31/30: the
    // kept piece is empty and the two removals are one.
    let t = transcript(vec![
        word("w0", 0, 400),
        word("w1", 1000, 1010),
        word("w2", 1020, 1030),
        word("w3", 1040, 1400),
        word("w4", 3000, 3400),
    ]);
    let c = paper_edit(
        &one_clip(),
        "c1",
        &t,
        &[wr(1, 1), wr(3, 3)],
        PaperMode::Cut,
        false,
    )
    .unwrap();
    assert_eq!(
        c.ops,
        vec![
            split("c1", rat(7, 10), "$cut1"),
            ripple(rat(7, 10), rat(11, 5))
        ]
    );
    assert_eq!(
        c.echo["removed"],
        json!([{"words": [1, 3], "timeline": ["7/10", "11/5"]}])
    );
}

/// `c1` (video, t1, 0–10 s from source 0) linked with an audio clip on t2 at `[at, at + len)`
/// from source `src`.
fn linked(at: Rational, len: Rational, src: Rational) -> fin_core::Project {
    let audio: Op = ItemInsert {
        id: "$d".into(),
        track: "t2".into(),
        at,
        duration: len,
        mode: InsertMode::Ripple,
        body: ItemBody::Clip {
            asset: "$a".into(),
            source_in: src,
            speed: secs(1),
        },
    }
    .into();
    let link: Op = ItemLink {
        items: vec!["$c".into(), "$d".into()],
        id: "$l".into(),
    }
    .into();
    project_with(vec![
        clip_op("$c", secs(0), secs(0), secs(1), secs(10)),
        audio,
        link,
    ])
}

/// Track `t`'s clips as `(start, duration, sourceIn)` and their link groups.
fn pieces(p: &fin_core::Project, t: usize) -> Vec<(Rational, Rational, Rational, Option<String>)> {
    p.timelines[0].tracks[t]
        .items
        .iter()
        .map(|i| {
            (
                i.start,
                i.duration,
                i.source_in().unwrap(),
                i.common.link.clone(),
            )
        })
        .collect()
}

/// The clip's and its audio's parts are in sync, whatever their links: every part of the video
/// (`t1`) and of the audio (`t2`) that overlap on the timeline show the same source offset as
/// before (`start − sourceIn` of the audio minus that of the video is `want`), and at least one
/// pair overlaps. Items from source 50 s on are other clips (`audio_at`), left out.
fn in_sync(p: &fin_core::Project, want: Rational) {
    let ours = |t: usize| -> Vec<(Rational, Rational, Rational)> {
        pieces(p, t)
            .into_iter()
            .filter(|x| x.2 < secs(50))
            .map(|(s, d, src, _)| (s, (s + d).unwrap(), src))
            .collect()
    };
    let (v, a) = (ours(0), ours(1));
    let mut met = 0;
    for (vs, ve, vsrc) in &v {
        for (as_, ae, asrc) in &a {
            if vs < ae && as_ < ve {
                met += 1;
                let d = ((*as_ - *asrc).unwrap() - (*vs - *vsrc).unwrap()).unwrap();
                assert_eq!(d, want, "{v:?} / {a:?}");
            }
        }
    }
    assert!(met > 0, "no parts overlap: {v:?} / {a:?}");
}

/// Track `t`'s items as `(id, start, duration, sourceIn)`.
fn layout(p: &fin_core::Project, t: usize) -> Vec<(String, Rational, Rational, Rational)> {
    rows(p, t)
}

/// The link group of item `id`.
fn group(p: &fin_core::Project, id: &str) -> Option<String> {
    item(p, id).common.link.clone()
}

/// Items `ids` share one link group, and no other item is in it.
fn one_group(p: &fin_core::Project, ids: &[&str]) {
    let g = group(p, ids[0]).unwrap_or_else(|| panic!("{} is unlinked", ids[0]));
    let mut members: Vec<String> = p.timelines[0]
        .tracks
        .iter()
        .flat_map(|t| &t.items)
        .filter(|i| i.common.link.as_ref() == Some(&g))
        .map(|i| i.id.clone())
        .collect();
    members.sort();
    let mut want: Vec<String> = ids.iter().map(|s| s.to_string()).collect();
    want.sort();
    assert_eq!(members, want);
}

fn r4(id: &str, s: Rational, d: Rational, src: Rational) -> (String, Rational, Rational, Rational) {
    (id.to_string(), s, d, src)
}

fn link_op(items: &[&str], id: &str) -> Op {
    ItemLink {
        items: items.iter().map(|s| s.to_string()).collect(),
        id: id.into(),
    }
    .into()
}

/// An audio clip of `$a` on `track` at `[at, at + len)` from source `src`.
fn audio_on(id: &str, track: &str, at: Rational, len: Rational, src: Rational) -> Op {
    ItemInsert {
        id: id.into(),
        track: track.into(),
        at,
        duration: len,
        mode: InsertMode::Overwrite,
        body: ItemBody::Clip {
            asset: "a1".into(),
            source_in: src,
            speed: secs(1),
        },
    }
    .into()
}

/// Review item 1 (#724): the next clip's J-cut audio c4 [0.5, 15) lies under the clip on the
/// member track `t2`, linked to its video c2 [10, 15). Cutting w1 splits it; its right part
/// joins its group again, and the undo restores the groups exactly.
#[test]
fn paper_cut_relinks_a_split_neighbour_to_its_group() {
    let p = project_with(vec![
        clip_op("$c", secs(0), secs(0), secs(1), secs(10)),
        clip_op("$v", secs(10), secs(20), secs(1), secs(5)),
    ]);
    let p = apply(
        &p,
        vec![
            audio_on("$m", "t2", secs(0), rat(1, 2), secs(0)),
            audio_on("$n", "t2", rat(1, 2), rat(29, 2), secs(50)),
            link_op(&["c1", "$m"], "$l1"),
            link_op(&["c2", "$n"], "$l2"),
        ],
    )
    .project;
    let c = paper_edit(&p, "c1", &four(), &[wr(1, 1)], PaperMode::Cut, false).unwrap();
    let a = apply(&p, c.ops);
    assert_eq!(
        layout(&a.project, 0),
        [
            r4("c1", secs(0), rat(7, 10), secs(0)),
            r4("c5", rat(7, 10), rat(83, 10), rat(17, 10)),
            r4("c2", secs(9), secs(5), secs(20)),
        ]
    );
    assert_eq!(
        layout(&a.project, 1),
        [
            r4("c3", secs(0), rat(1, 2), secs(0)),
            r4("c4", rat(1, 2), rat(1, 5), secs(50)),
            r4("c6", rat(7, 10), rat(133, 10), rat(512, 10)),
        ]
    );
    one_group(&a.project, &["c1", "c3"]);
    one_group(&a.project, &["c2", "c4", "c6"]);
    assert_eq!(group(&a.project, "c5"), None);
    assert_eq!(undo(&a), p);
}

/// Two members on one track (`t2`): the track is closed once (closing it per member would move
/// c3 twice), each member keeps its own parts, and the segments relink.
#[test]
fn paper_cut_closes_a_track_holding_two_members_once() {
    let p = apply(
        &one_clip(),
        vec![
            audio_on("$m", "t2", secs(0), secs(3), secs(0)),
            audio_on("$n", "t2", secs(5), secs(5), secs(5)),
            link_op(&["c1", "$m", "$n"], "$l"),
        ],
    )
    .project;
    let c = paper_edit(&p, "c1", &four(), &[wr(1, 1)], PaperMode::Cut, false).unwrap();
    assert_eq!(c.echo["tracks"], json!(["t1", "t2"]));
    let a = apply(&p, c.ops);
    assert_eq!(
        layout(&a.project, 1),
        [
            r4("c2", secs(0), rat(7, 10), secs(0)),
            r4("c5", rat(7, 10), rat(13, 10), rat(17, 10)),
            r4("c3", secs(4), secs(5), secs(5)),
        ]
    );
    one_group(&a.project, &["c1", "c2"]);
    one_group(&a.project, &["c4", "c5", "c3"]);
    in_sync(&a.project, secs(0));
    assert_eq!(undo(&a), p);
}

/// Members on three tracks; on `t4` the piece is a pure gap before the member, closed all the
/// same.
#[test]
fn paper_cut_follows_members_on_three_tracks() {
    let t4: Op = fin_core::TrackAdd {
        id: "$t".into(),
        timeline: "tl1".into(),
        kind: fin_core::TrackKind::Audio,
        index: None,
        name: None,
    }
    .into();
    let p = apply(
        &one_clip(),
        vec![
            t4,
            audio_on("$m", "t2", secs(0), secs(10), secs(0)),
            audio_on("$n", "$t", secs(2), secs(8), secs(2)),
            link_op(&["c1", "$m", "$n"], "$l"),
        ],
    )
    .project;
    let c = paper_edit(&p, "c1", &four(), &[wr(1, 1)], PaperMode::Cut, false).unwrap();
    assert_eq!(c.echo["tracks"], json!(["t1", "t2", "t4"]));
    let a = apply(&p, c.ops);
    let t4 = a.project.timelines[0]
        .tracks
        .iter()
        .position(|t| t.id == "t4")
        .unwrap();
    assert_eq!(
        layout(&a.project, t4),
        [r4("c3", secs(1), secs(8), secs(2))]
    );
    assert_eq!(
        layout(&a.project, 1),
        [
            r4("c2", secs(0), rat(7, 10), secs(0)),
            r4("c5", rat(7, 10), rat(83, 10), rat(17, 10)),
        ]
    );
    one_group(&a.project, &["c1", "c2"]);
    one_group(&a.project, &["c4", "c5", "c3"]);
    in_sync(&a.project, secs(0));
    assert_eq!(undo(&a), p);
}

/// Two pieces with a linked member: `$cut<g>_<j>` for g = 2 and `$link<s>` for s = 2.
#[test]
fn paper_cut_names_every_piece_and_segment() {
    let p = linked(secs(0), secs(10), secs(0));
    let c = paper_edit(
        &p,
        "c1",
        &four(),
        &[wr(1, 1), wr(3, 3)],
        PaperMode::Cut,
        false,
    )
    .unwrap();
    for name in ["$cut2_1", "$cut1_1"] {
        assert!(
            c.ops
                .iter()
                .any(|o| matches!(o, Op::ItemSplit(s) if s.id == name && s.item == "c2")),
            "{name}: {:?}",
            c.ops
        );
    }
    assert_eq!(
        c.ops.last(),
        Some(&link_op(&["$cut2", "$cut2_1"], "$link2"))
    );
    let a = apply(&p, c.ops);
    let want = |a: &str, b: &str, c: &str| {
        vec![
            r4(a, secs(0), rat(7, 10), secs(0)),
            r4(c, rat(7, 10), secs(1), rat(17, 10)),
            r4(b, rat(17, 10), rat(33, 5), rat(17, 5)),
        ]
    };
    assert_eq!(layout(&a.project, 0), want("c1", "c3", "c4"));
    assert_eq!(layout(&a.project, 1), want("c2", "c5", "c6"));
    one_group(&a.project, &["c1", "c2"]);
    one_group(&a.project, &["c4", "c6"]);
    one_group(&a.project, &["c3", "c5"]);
    in_sync(&a.project, secs(0));
    assert_eq!(undo(&a), p);
}

/// A locked member track refuses the edit (`TRACK_LOCKED`, from the unlink of its member).
#[test]
fn paper_cut_refuses_a_locked_follower() {
    let p = apply(
        &linked(secs(3), secs(7), secs(0)),
        vec![
            fin_core::TrackSet {
                track: "t2".into(),
                path: "lock".into(),
                value: Some(fin_core::ParamValue::Bool(true)),
            }
            .into(),
        ],
    )
    .project;
    let c = paper_edit(&p, "c1", &four(), &[wr(0, 0)], PaperMode::Cut, false).unwrap();
    assert_eq!(try_apply(&p, c.ops).unwrap_err().code, "TRACK_LOCKED");
}

#[test]
fn paper_cut_keeps_a_later_linked_member_in_sync() {
    // Audio [3, 10) from source 0: cutting w0 removes [0, 0.7) of the video only; the audio
    // keeps all 7 s and moves back 0.7 s with the video's content.
    let p = linked(secs(3), secs(7), secs(0));
    let c = paper_edit(&p, "c1", &four(), &[wr(0, 0)], PaperMode::Cut, false).unwrap();
    let a = apply(&p, c.ops);
    let (v, au) = (pieces(&a.project, 0), pieces(&a.project, 1));
    assert_eq!((v.len(), au.len()), (1, 1));
    assert_eq!((v[0].0, v[0].1, v[0].2), (secs(0), rat(93, 10), rat(7, 10)));
    assert_eq!((au[0].0, au[0].1, au[0].2), (rat(23, 10), secs(7), secs(0)));
    assert!(v[0].3.is_some() && v[0].3 == au[0].3, "relinked");
    in_sync(&a.project, secs(3));
    assert_eq!(undo(&a), p);
}

#[test]
fn paper_cut_keeps_a_member_starting_inside_the_removal_in_sync() {
    // Audio [1, 10) from source 0; cutting w1 removes [0.7, 1.7): the audio loses [1, 1.7)
    // and its rest lines up with the video's again at 0.7.
    let p = linked(secs(1), secs(9), secs(0));
    let c = paper_edit(&p, "c1", &four(), &[wr(1, 1)], PaperMode::Cut, false).unwrap();
    let a = apply(&p, c.ops);
    let au = pieces(&a.project, 1);
    assert_eq!(au.len(), 1);
    assert_eq!(
        (au[0].0, au[0].1, au[0].2),
        (rat(7, 10), rat(83, 10), rat(7, 10))
    );
    in_sync(&a.project, secs(1));
    assert_eq!(undo(&a), p);
}

#[test]
fn paper_cut_leaves_a_member_ending_before_it() {
    // Audio [0, 2.5): cutting w3 (2.7–3.4) does not reach it.
    let p = linked(secs(0), rat(5, 2), secs(0));
    let c = paper_edit(&p, "c1", &four(), &[wr(3, 3)], PaperMode::Cut, false).unwrap();
    let a = apply(&p, c.ops);
    let au = pieces(&a.project, 1);
    assert_eq!((au[0].0, au[0].1, au[0].2), (secs(0), rat(5, 2), secs(0)));
    in_sync(&a.project, secs(0));
    assert_eq!(undo(&a), p);
}

#[test]
fn paper_cut_cuts_members_extending_past_both_sides() {
    // An L-cut: audio [0, 12). Keeping w0 removes [0.7, 10): the audio loses the same and its
    // tail past the video's end follows; then a J-cut: the video [1, 10) inside audio [0, 10).
    let p = linked(secs(0), secs(12), secs(0));
    let c = paper_edit(&p, "c1", &four(), &[wr(0, 0)], PaperMode::Keep, false).unwrap();
    let a = apply(&p, c.ops);
    let au = pieces(&a.project, 1);
    assert_eq!(
        au.iter().map(|x| (x.0, x.1, x.2)).collect::<Vec<_>>(),
        [
            (secs(0), rat(7, 10), secs(0)),
            (rat(7, 10), secs(2), secs(10))
        ]
    );
    in_sync(&a.project, secs(0));
    assert_eq!(undo(&a), p);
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
    let q = project_with(vec![
        clip_op("$c", secs(1), secs(1), secs(1), secs(9)),
        audio,
        link,
    ]);
    let c = paper_edit(&q, "c1", &four(), &[wr(2, 2)], PaperMode::Cut, false).unwrap();
    let a = apply(&q, c.ops);
    assert_eq!(pieces(&a.project, 0).len(), 2);
    assert_eq!(pieces(&a.project, 1).len(), 2);
    in_sync(&a.project, secs(0));
    assert_eq!(undo(&a), q);
}

#[test]
fn paper_cut_closes_a_gap_holding_another_item() {
    // Audio [3, 10) linked, and an unrelated audio clip c3 [0.2, 0.5) inside the removed
    // [0, 0.7) the audio does not span (an L-cut's neighbour): t2 loses that time too, c3 with
    // it, and the linked audio moves back with the video (#724; refused `linkedNoRoom` before).
    let other = audio_at("$o", rat(1, 5), rat(3, 10));
    let p = apply(&linked(secs(3), secs(7), secs(0)), vec![other]).project;
    let c = paper_edit(&p, "c1", &four(), &[wr(0, 0)], PaperMode::Cut, false).unwrap();
    assert_eq!(c.echo["tracks"], json!(["t1", "t2"]));
    let a = apply(&p, c.ops);
    let au = pieces(&a.project, 1);
    assert_eq!(au.len(), 1);
    assert_eq!((au[0].0, au[0].1), (rat(23, 10), secs(7)));
    in_sync(&a.project, secs(3));
    assert_eq!(undo(&a), p);
}

/// The L-cut a music bed made impossible (#724): the linked audio c2 [3, 10) and a bed c3
/// [0, 3) before it on t2. Cutting w1 removes [0.7, 1.7), inside the bed: the bed is split at
/// 0.7 and its middle cut out, its tail and the audio moving back 1 s with the video.
#[test]
fn paper_cut_cuts_the_middle_out_of_a_music_bed() {
    let bed = audio_at("$b", secs(0), secs(3));
    let p = apply(&linked(secs(3), secs(7), secs(0)), vec![bed]).project;
    let c = paper_edit(&p, "c1", &four(), &[wr(1, 1)], PaperMode::Cut, false).unwrap();
    assert_eq!(
        c.ops[..5],
        [
            fin_core::ItemUnlink {
                group: "lk1".into(),
                items: None
            }
            .into(),
            split("c1", rat(7, 10), "$cut1"),
            ripple(rat(7, 10), rat(17, 10)),
            split("c3", rat(7, 10), "$cut1_1"),
            close("t2", rat(7, 10), rat(17, 10)),
        ]
    );
    let a = apply(&p, c.ops);
    let t2: Vec<(String, Rational, Rational, Rational)> = rows(&a.project, 1);
    assert_eq!(
        t2,
        [
            ("c3".to_string(), secs(0), rat(7, 10), secs(50)),
            ("c5".to_string(), rat(7, 10), rat(13, 10), rat(517, 10)),
            ("c2".to_string(), secs(2), secs(7), secs(0)),
        ]
    );
    in_sync(&a.project, secs(3));
    assert_eq!(undo(&a), p);
}

/// The owner's risk (#724): a paper edit written at a base, committed stale over another
/// author's insert into the range it closes on a member's track, is `SAME_EDGE`; the insert is
/// never carved.
#[test]
fn a_stale_paper_edit_never_carves_a_concurrent_insert() {
    use common::memlog::MemLog;
    let p = linked(secs(3), secs(7), secs(0));
    let c = paper_edit(&p, "c1", &four(), &[wr(0, 0)], PaperMode::Cut, false).unwrap();
    let mut log = MemLog::new(p);
    log.commit(
        "main",
        "b1",
        BOB,
        vec![audio_at("$n", rat(1, 5), rat(3, 10))],
    );
    let e = log.commit_at("main", "a1", "alice", 0, c.ops).unwrap_err();
    assert_eq!(e.code, "CONFLICT", "{e:?}");
    assert_eq!(
        (&e.details["reason"], &e.details["againstTx"]),
        (&json!("SAME_EDGE"), &json!("b1"))
    );
}
/// An unlinked audio clip on t2 from source 50 s.
fn audio_at(id: &str, at: Rational, len: Rational) -> Op {
    ItemInsert {
        id: id.into(),
        track: "t2".into(),
        at,
        duration: len,
        mode: InsertMode::Overwrite,
        body: ItemBody::Clip {
            asset: "a1".into(),
            source_in: secs(50),
            speed: secs(1),
        },
    }
    .into()
}

fn crossfade(track: &str, a: &str, b: &str) -> Op {
    serde_json::from_value(json!({"op": "transition.set", "id": "$tr", "track": track,
                                  "between": [a, b], "kind": "crossfade", "duration": "1/2"}))
    .unwrap()
}

#[test]
fn paper_cut_keeps_a_transition_beside_a_shifted_member() {
    // Audio c2 [3, 10) linked to the video, c3 [10, 15) after it with a crossfade: cutting w0
    // shifts both back 0.7 s and keeps the crossfade (re-review 1).
    let p = linked(secs(3), secs(7), secs(0));
    let p = apply(
        &p,
        vec![
            audio_at("$n", secs(10), secs(5)),
            crossfade("t2", "c2", "c3"),
        ],
    )
    .project;
    let c = paper_edit(&p, "c1", &four(), &[wr(0, 0)], PaperMode::Cut, false).unwrap();
    let a = apply(&p, c.ops);
    let t2 = &a.project.timelines[0].tracks[1];
    assert_eq!(t2.transitions.len(), 1, "{:?}", t2.transitions);
    assert_eq!(
        pieces(&a.project, 1)
            .iter()
            .map(|x| x.0)
            .collect::<Vec<_>>(),
        [rat(23, 10), rat(93, 10)]
    );
    assert_eq!(undo(&a), p);
}

#[test]
fn paper_cut_keeps_a_transition_at_a_member_edge() {
    // Audio c2 [0, 10) linked, c3 [10, 15) after it with a crossfade: keeping w0 removes the
    // audio's tail [0.7, 10); c3 moves back to its new end, so they still touch and the
    // crossfade stays (#724; refused `transitionAtCut` before).
    let p = linked(secs(0), secs(10), secs(0));
    let p = apply(
        &p,
        vec![
            audio_at("$n", secs(10), secs(5)),
            crossfade("t2", "c2", "c3"),
        ],
    )
    .project;
    let c = paper_edit(&p, "c1", &four(), &[wr(0, 0)], PaperMode::Keep, false).unwrap();
    let a = apply(&p, c.ops);
    assert_eq!(a.project.timelines[0].tracks[1].transitions.len(), 1);
    assert_eq!(undo(&a), p);
}

/// A transition the close would drop is refused: one leaving an item that is split (its left
/// part no longer meets the next item), or one with an item wholly inside a removed piece.
#[test]
fn paper_cut_refuses_to_drop_a_transition() {
    let two = project_with(vec![
        clip_op("$c", secs(0), secs(0), secs(1), secs(10)),
        clip_op("$d", secs(10), secs(20), secs(1), secs(5)),
    ]);
    let dissolve: Op = serde_json::from_value(json!({"op": "transition.set", "id": "$tr",
        "track": "t1", "between": ["c1", "c2"], "kind": "dissolve", "duration": "1/2"}))
    .unwrap();
    let p = apply(&two, vec![dissolve]).project;
    let e = paper_edit(&p, "c1", &four(), &[wr(1, 1)], PaperMode::Cut, false).unwrap_err();
    assert_eq!(
        (&e.details["reason"], &e.details["item"]),
        (&json!("transitionAtCut"), &json!(["c1", "c2"]))
    );
    // c3 [0.2, 0.5) on t2, wholly inside the removed [0, 0.7), meets c2 with a crossfade.
    let p = linked(secs(3), secs(7), secs(0));
    let p = apply(
        &p,
        vec![
            audio_at("$o", rat(1, 5), rat(3, 10)),
            audio_at("$n", rat(1, 2), rat(5, 2)),
            serde_json::from_value(json!({"op": "transition.set", "id": "$tr", "track": "t2",
                "between": ["c3", "c4"], "kind": "crossfade", "duration": "1/5"}))
            .unwrap(),
        ],
    )
    .project;
    let e = paper_edit(&p, "c1", &four(), &[wr(0, 0)], PaperMode::Cut, false).unwrap_err();
    assert_eq!(e.details["reason"], json!("transitionAtCut"));
}
#[test]
fn paper_cut_shifts_member_tracks_downstream_alike() {
    // A following linked pair, video c3 [10, 15) and audio c4 [10, 15): cutting w0 of c1
    // (audio c2 [3, 10)) moves both back 0.7 s together (re-review 2).
    let p = linked(secs(3), secs(7), secs(0));
    let v: Op = ItemInsert {
        id: "$v".into(),
        track: "t1".into(),
        at: secs(10),
        duration: secs(5),
        mode: InsertMode::Overwrite,
        body: ItemBody::Clip {
            asset: "a1".into(),
            source_in: secs(20),
            speed: secs(1),
        },
    }
    .into();
    let au = audio_at("$w", secs(10), secs(5));
    let l: Op = ItemLink {
        items: vec!["$v".into(), "$w".into()],
        id: "$l2".into(),
    }
    .into();
    let p = apply(&p, vec![v, au, l]).project;
    let c = paper_edit(&p, "c1", &four(), &[wr(0, 0)], PaperMode::Cut, false).unwrap();
    let a = apply(&p, c.ops);
    assert_eq!(pieces(&a.project, 0).last().unwrap().0, rat(93, 10));
    assert_eq!(pieces(&a.project, 1).last().unwrap().0, rat(93, 10));
    assert_eq!(undo(&a), p);
    // Audio [0, 5) under the video, [7, 8) removed: the audio is not cut, but what follows it
    // on its track moves back 1 s with the video's content.
    let p = linked(secs(0), secs(5), secs(0));
    let p = apply(&p, vec![audio_at("$w", secs(12), secs(2))]).project;
    let t = transcript(vec![
        word("a", 6600, 6900),
        word("b", 7100, 7900),
        word("c", 8100, 8400),
    ]);
    let c = paper_edit(&p, "c1", &t, &[wr(1, 1)], PaperMode::Cut, false).unwrap();
    let a = apply(&p, c.ops);
    assert_eq!(
        pieces(&a.project, 1)
            .iter()
            .map(|x| (x.0, x.1))
            .collect::<Vec<_>>(),
        [(secs(0), secs(5)), (secs(11), secs(2))]
    );
    assert_eq!(undo(&a), p);
}

#[test]
fn paper_cut_closes_time_a_short_member_does_not_span() {
    // Audio from a 0.5 s asset at [8, 8.5), linked: cutting w0..w2 removes [0, 2.7) it does
    // not span. Its track loses that time too (no stand-in since #724).
    let short: Op = audio_asset("$s", rat(1, 2));
    let p = apply(&one_clip(), vec![short]).project;
    let audio: Op = ItemInsert {
        id: "$d".into(),
        track: "t2".into(),
        at: secs(8),
        duration: rat(1, 2),
        mode: InsertMode::Overwrite,
        body: ItemBody::Clip {
            asset: "a2".into(),
            source_in: secs(0),
            speed: secs(1),
        },
    }
    .into();
    let link: Op = ItemLink {
        items: vec!["c1".into(), "$d".into()],
        id: "$l".into(),
    }
    .into();
    let p = apply(&p, vec![audio, link]).project;
    let c = paper_edit(&p, "c1", &four(), &[wr(0, 2)], PaperMode::Cut, false).unwrap();
    assert!(!c.ops.iter().any(|o| matches!(o, Op::ItemInsert(_))));
    let a = try_apply(&p, c.ops).unwrap();
    assert_eq!(pieces(&a.project, 1)[0].0, rat(53, 10));
    in_sync(&a.project, secs(8));
    assert_eq!(undo(&a), p);
}
#[test]
fn paper_cut_moves_a_linked_caption_and_refuses_to_split_one() {
    // A caption linked with the clip at [5, 6): its track loses [0, 0.7) too (refused
    // `linkedKind` while a stand-in clip closed the gap).
    let cap = |at: &str, len: &str| -> Op {
        serde_json::from_value(json!({
            "op": "item.insert", "id": "$k", "track": "t3", "at": at, "duration": len,
            "mode": "overwrite", "kind": "caption",
            "words": [{"text": "x", "start": "0", "end": "1"}], "style": "st1"
        }))
        .unwrap()
    };
    let link: Op = ItemLink {
        items: vec!["c1".into(), "$k".into()],
        id: "$l".into(),
    }
    .into();
    let p = apply(&one_clip(), vec![cap("5", "1"), link.clone()]).project;
    let c = paper_edit(&p, "c1", &four(), &[wr(0, 0)], PaperMode::Cut, false).unwrap();
    let a = apply(&p, c.ops);
    assert_eq!(a.project.timelines[0].tracks[2].items[0].start, rat(43, 10));
    assert_eq!(undo(&a), p);
    // A caption [0, 5) around the removed [0.7, 1.7) would have to be split: `item.split`
    // cannot cut a caption.
    let p = apply(&one_clip(), vec![cap("0", "5"), link]).project;
    let e = paper_edit(&p, "c1", &four(), &[wr(1, 1)], PaperMode::Cut, false).unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["reason"], &e.details["kind"]),
        ("INVALID_REQUEST", &json!("linkedKind"), &json!("caption"))
    );
}
#[test]
fn paper_cut_keeps_a_transition_at_an_unlinked_clip_edge() {
    // An unlinked clip c1 [0, 10) and c2 [10, 15) with a dissolve: keeping w0 removes c1's
    // tail; c2 moves back to meet it and the dissolve stays (#724).
    let p = project_with(vec![
        clip_op("$c", secs(0), secs(0), secs(1), secs(10)),
        clip_op("$d", secs(10), secs(20), secs(1), secs(5)),
    ]);
    let dissolve: Op = serde_json::from_value(json!({"op": "transition.set", "id": "$tr",
        "track": "t1", "between": ["c1", "c2"], "kind": "dissolve", "duration": "1/2"}))
    .unwrap();
    let p = apply(&p, vec![dissolve]).project;
    let c = paper_edit(&p, "c1", &four(), &[wr(0, 0)], PaperMode::Keep, false).unwrap();
    let a = apply(&p, c.ops);
    assert_eq!(a.project.timelines[0].tracks[0].transitions.len(), 1);
    assert_eq!(undo(&a), p);
}
#[test]
fn paper_cut_of_a_linked_clip_merges_to_another_branch() {
    // The copy re-runs the splits and the closes on both tracks.
    use common::memlog::MemLog;
    let p = linked(secs(3), secs(7), secs(0));
    let mut log = MemLog::new(p.clone());
    log.fork("br", "main", 0);
    let c = paper_edit(&p, "c1", &four(), &[wr(0, 0)], PaperMode::Cut, false).unwrap();
    assert!(c.ops.iter().any(|o| matches!(o, Op::TrackCloseRange(_))));
    log.commit("br", "e1", "alice", c.ops);
    log.merge("br", "main", "alice", "m1", false).unwrap();
    assert_eq!(log.state("main"), log.state("br"));
    log.pick("e1", "main", "alice", "k1").unwrap();
    assert_eq!(log.state("main"), log.state("br"));
}
#[test]
fn paper_keep_no_fillers_keeps_the_lead_in_before_a_filler() {
    // Words at 0.5–0.9 ("um"), 1.5–1.9 and 2.5–2.9 s of a 10 s clip; keep names all three.
    let p = one_clip();
    let t = transcript(vec![
        filler("um", 500, 900),
        word("b", 1500, 1900),
        word("c", 2500, 2900),
    ]);
    // A named filler at the clip's first word is removed by the cut rule: the lead-in stays.
    let keep = paper_edit(&p, "c1", &t, &[wr(0, 2)], PaperMode::Keep, true).unwrap();
    let cut = paper_edit(&p, "c1", &t, &[wr(0, 0)], PaperMode::Cut, false).unwrap();
    assert_eq!(keep.ops, cut.ops);
    // The same filler un-named in keep reaches the clip's start, as any un-named word does.
    let unnamed = paper_edit(&p, "c1", &t, &[wr(1, 2)], PaperMode::Keep, true).unwrap();
    let plain = paper_edit(&p, "c1", &t, &[wr(1, 2)], PaperMode::Keep, false).unwrap();
    assert_eq!(unnamed.ops, plain.ops);
    // At the clip's last word too: a named filler keeps the tail.
    let t = transcript(vec![
        word("a", 500, 900),
        word("b", 1500, 1900),
        filler("uh", 2500, 2900),
    ]);
    let keep = paper_edit(&p, "c1", &t, &[wr(0, 2)], PaperMode::Keep, true).unwrap();
    let cut = paper_edit(&p, "c1", &t, &[wr(2, 2)], PaperMode::Cut, false).unwrap();
    assert_eq!(keep.ops, cut.ops);
}

/// A clip off the frame grid (at 1/100 s): cutting a word that ends a frame into it snaps the
/// removal to the clip's start, leaving it under a frame: refused, not the close's raw
/// `INVALID_RANGE`.
#[test]
fn paper_cut_refuses_a_removal_under_a_frame() {
    let p = project_with(vec![clip_op("$c", rat(1, 100), secs(0), secs(1), secs(5))]);
    let t = transcript(vec![word("a", 0, 20), word("b", 30, 400)]);
    let e = paper_edit(&p, "c1", &t, &[wr(0, 0)], PaperMode::Cut, false).unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["reason"]),
        ("INVALID_REQUEST", &json!("cutUnderFrame"))
    );
}
