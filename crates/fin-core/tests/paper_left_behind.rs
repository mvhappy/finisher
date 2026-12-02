//! A paper edit's `leftBehind` (#728 O4, decided 2026-11-27): the edit never infers which other
//! tracks follow; its echo names each caption track it left behind, one holding captions made
//! from the same transcript (citing the clip's transcript artifact as their source) that no
//! member of the edit is on, with those of its captions whose timing no longer matches (each
//! ending after the first removed piece starts).

use crate::common;
use crate::transcript_support;

use common::*;
use fin_core::analysis::{ArtifactRef, Transcript, WordRange};
use fin_core::compose::{PaperMode, captions_from_transcript, paper_edit};
use fin_core::{ItemLink, Project, Track, TrackKind};
use serde_json::json;
use transcript_support::*;

/// Four words, one caption block each (`preset:bold` splits at a pause of 1/2 s): `w0` 0–410
/// ms, `w1` 1000–1400, `w2` 2030–2400, `w3` 3000–3400.
fn four() -> Transcript {
    transcript(vec![
        word("w0", 0, 410),
        word("w1", 1000, 1400),
        word("w2", 2030, 2400),
        word("w3", 3000, 3400),
    ])
}

/// `p` with caption track `id` added to its first timeline.
fn with_track(mut p: Project, id: &str) -> Project {
    p.timelines[0]
        .tracks
        .push(Track::new(id, TrackKind::Caption, id));
    p
}

/// `p` with c1's captions of `t` (artifact `art`) on `track`; the captions made.
fn captioned(
    p: &Project,
    t: &Transcript,
    art: &ArtifactRef,
    track: &str,
) -> (Project, Vec<String>) {
    let c = captions_from_transcript(p, "c1", t, art, None, track, "preset:bold").unwrap();
    let a = apply(p, c.ops).project;
    let ids = a.timelines[0]
        .tracks
        .iter()
        .find(|x| x.id == track)
        .unwrap()
        .items
        .iter()
        .map(|i| i.id.clone())
        .collect();
    (a, ids)
}

/// Cutting `w1` (0.7–1.7 s on the timeline) from c1.
fn cut_w1(p: &Project) -> serde_json::Value {
    paper_edit(
        p,
        "c1",
        &four(),
        &art('a'),
        &[WordRange { first: 1, last: 1 }],
        PaperMode::Cut,
        false,
    )
    .unwrap()
    .echo
}

#[test]
fn no_caption_track_of_the_transcript_leaves_none_behind() {
    // t3 is a caption track with no captions: nothing is left behind.
    let echo = cut_w1(&one_clip());
    assert_eq!(echo["leftBehind"], json!([]), "{echo}");
    // A noop names none either.
    let noop = paper_edit(
        &one_clip(),
        "c1",
        &four(),
        &art('a'),
        &[],
        PaperMode::Cut,
        false,
    )
    .unwrap()
    .echo;
    assert_eq!(noop["outcome"], "noop");
    assert_eq!(noop["leftBehind"], json!([]), "{noop}");
}

#[test]
fn a_caption_track_of_the_same_transcript_is_left_behind() {
    let (p, caps) = captioned(&one_clip(), &four(), &art('a'), "t3");
    assert_eq!(caps.len(), 4, "one block per word: {caps:?}");
    let echo = cut_w1(&p);
    assert_eq!(echo["tracks"], json!(["t1"]), "{echo}");
    // w0's caption ends before the cut: its timing still matches. The others' does not.
    assert_eq!(
        echo["leftBehind"],
        json!([{ "track": "t3", "captions": [caps[1], caps[2], caps[3]] }]),
        "{echo}"
    );
}

#[test]
fn a_caption_track_of_another_transcript_is_not_listed() {
    let (p, _) = captioned(&one_clip(), &four(), &art('b'), "t3");
    let p = with_track(p, "t4");
    let (p, mine) = captioned(&p, &four(), &art('a'), "t4");
    let echo = cut_w1(&p);
    assert_eq!(
        echo["leftBehind"],
        json!([{ "track": "t4", "captions": [mine[1], mine[2], mine[3]] }]),
        "only t4's captions cite c1's transcript: {echo}"
    );
}

#[test]
fn a_caption_track_a_member_is_on_follows_and_is_not_listed() {
    // w0's caption linked with c1: its track follows the edit, so none is left behind.
    let (p, caps) = captioned(&one_clip(), &four(), &art('a'), "t3");
    let link = ItemLink {
        items: vec!["c1".into(), caps[0].clone()],
        id: "$l".into(),
    };
    let p = apply(&p, vec![link.into()]).project;
    let echo = cut_w1(&p);
    assert_eq!(echo["tracks"], json!(["t1", "t3"]), "{echo}");
    assert_eq!(echo["leftBehind"], json!([]), "{echo}");
}

#[test]
fn captions_all_before_the_cut_are_not_left_behind() {
    // Cutting w3 (from 2.7 s): only w3's caption ends after it.
    let (p, caps) = captioned(&one_clip(), &four(), &art('a'), "t3");
    let echo = paper_edit(
        &p,
        "c1",
        &four(),
        &art('a'),
        &[WordRange { first: 3, last: 3 }],
        PaperMode::Cut,
        false,
    )
    .unwrap()
    .echo;
    assert_eq!(
        echo["leftBehind"],
        json!([{ "track": "t3", "captions": [caps[3]] }]),
        "{echo}"
    );
}

#[test]
fn keep_from_the_clip_start_leaves_every_caption_behind() {
    // Keeping w2..w3 removes from the clip's start: every caption of the track is named, w0's
    // too (it now stands over removed words).
    let (p, caps) = captioned(&one_clip(), &four(), &art('a'), "t3");
    let echo = paper_edit(
        &p,
        "c1",
        &four(),
        &art('a'),
        &[WordRange { first: 2, last: 3 }],
        PaperMode::Keep,
        false,
    )
    .unwrap()
    .echo;
    assert_eq!(echo["removed"][0]["timeline"][0], "0", "{echo}");
    assert_eq!(
        echo["leftBehind"],
        json!([{ "track": "t3", "captions": caps }]),
        "{echo}"
    );
}

#[test]
fn a_caption_track_on_another_timeline_is_not_listed() {
    // A second timeline holding a copy of t3 (renamed): only the clip's timeline is read.
    let (mut p, caps) = captioned(&one_clip(), &four(), &art('a'), "t3");
    let mut other = p.timelines[0].clone();
    other.id = "tl9".into();
    other.tracks.retain(|t| t.id == "t3");
    other.tracks[0].id = "t9".into();
    for it in &mut other.tracks[0].items {
        it.id = format!("{}_9", it.id);
    }
    p.timelines.push(other);
    let echo = cut_w1(&p);
    assert_eq!(
        echo["leftBehind"],
        json!([{ "track": "t3", "captions": caps[1..] }]),
        "{echo}"
    );
}
