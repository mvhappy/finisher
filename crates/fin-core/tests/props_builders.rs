//! The builders over transcripts in the property generators (plan 8C Task 19, with 4B's
//! replay and rebase properties): random clips (start, `sourceIn`, speed, length) and
//! transcripts (word lengths, pauses, fillers) through `captions_from_transcript`,
//! `caption_resync` and `paper_edit`. What a builder composes commits as one client tx, replays
//! to the same state, is undone exactly, and rebased over a concurrent edit merges as the
//! same request composed at the head does (a paper edit), or both orders converge.

use crate::common;
use crate::transcript_support;

use common::stale::rebase_over;
use common::*;
use fin_core::analysis::{Transcript, WordRange};
use fin_core::compose::{PaperMode, caption_resync, captions_from_transcript, paper_edit};
use fin_core::{CaptionSetText, Op, Project, Rational, apply_committed};
use proptest::prelude::*;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The linked property's cases and refusals (to bound how often it skips).
static TOTAL: AtomicUsize = AtomicUsize::new(0);
static SKIPPED: AtomicUsize = AtomicUsize::new(0);
use transcript_support::*;

/// A clip on `t1` (and a 1 s clip after it) and a transcript of its source.
#[derive(Debug, Clone)]
struct Case {
    at_frames: i64,
    source_in_ms: i64,
    speed: (i64, i64),
    len_frames: i64,
    /// Each word's pause before it and its length, in ms; whether it is a filler.
    words: Vec<(u64, u64, bool)>,
}

fn case() -> impl Strategy<Value = Case> {
    (
        0i64..60,
        0i64..3000,
        prop::sample::select(vec![(1, 2), (1, 1), (3, 2), (2, 1)]),
        60i64..300,
        prop::collection::vec((0u64..900, 60u64..600, prop::bool::weighted(0.2)), 2..14),
    )
        .prop_map(|(at_frames, source_in_ms, speed, len_frames, words)| Case {
            at_frames,
            source_in_ms,
            speed,
            len_frames,
            words,
        })
}

impl Case {
    fn project(&self) -> Project {
        let at = rat(self.at_frames, 30);
        let len = rat(self.len_frames, 30);
        let after = (at + len).unwrap();
        project_with(vec![
            clip_op(
                "$c",
                at,
                rat(self.source_in_ms, 1000),
                rat(self.speed.0, self.speed.1),
                len,
            ),
            clip_op("$d", after, secs(50), secs(1), secs(1)),
        ])
    }

    fn transcript(&self) -> Transcript {
        let mut t = 0u64;
        let words = self
            .words
            .iter()
            .enumerate()
            .map(|(i, (pause, len, filler))| {
                let start = t + pause;
                t = start + len;
                let mut w = word(&format!("w{i}"), start, t);
                w.filler = *filler;
                w
            })
            .collect();
        transcript(words)
    }
}

/// A builder request: which builder, and its ranges as fractions of the transcript.
#[derive(Debug, Clone)]
enum Req {
    Captions(Option<(u8, u8)>),
    Resync,
    Paper(Vec<(u8, u8)>, bool, bool),
}

fn req() -> impl Strategy<Value = Req> {
    let range = (0u8..16, 0u8..16);
    prop_oneof![
        prop::option::of(range.clone()).prop_map(Req::Captions),
        Just(Req::Resync),
        (
            prop::collection::vec(range, 0..3),
            any::<bool>(),
            any::<bool>()
        )
            .prop_map(|(r, keep, fillers)| Req::Paper(r, keep, fillers)),
    ]
}

/// The words of `t` the clip shows, `[first, last]`.
fn shown(p: &Project, t: &Transcript) -> Option<WordRange> {
    let c1 = item(p, "c1");
    fin_core::analysis::words_within(t, fin_core::analysis::clip_span(c1).unwrap())
}

/// For a two-word `cap1` whose first start and last end the import held inward (inside the
/// clip's line from source to caption time), the larger held amount; `None` otherwise. Such a
/// caption is resync's kept blind spot (#728, judge 2026-11-26; #798): only its inner edges
/// lie on the line, so no line through its untouched words is certain.
fn held_two(p: &Project, c: &Case, t: &Transcript) -> Option<Rational> {
    let (b, cap) = (block(p, "cap1"), item(p, "cap1"));
    let ([w0, w1], Some(src)) = (b.words.as_slice(), &b.source) else {
        return None;
    };
    let (f, l) = (
        &t.words[src.word_range[0] as usize],
        &t.words[src.word_range[1] as usize - 1],
    );
    let speed = rat(c.speed.0, c.speed.1);
    let offset = rat(c.at_frames, 30).checked_sub(cap.start).unwrap();
    let at = |ms: u64| {
        let s = rat(ms as i64, 1000)
            .checked_sub(rat(c.source_in_ms, 1000))
            .unwrap();
        offset.checked_add(s.checked_div(speed).unwrap()).unwrap()
    };
    let (lo, hi) = (at(f.start_ms), at(l.end_ms));
    (w0.start > lo && w1.end < hi).then(|| {
        let (a, z) = (
            w0.start.checked_sub(lo).unwrap(),
            hi.checked_sub(w1.end).unwrap(),
        );
        a.max(z)
    })
}

/// Ranges inside `s`, from fractions.
fn ranges(s: WordRange, fr: &[(u8, u8)]) -> Vec<WordRange> {
    let n = s.last - s.first + 1;
    fr.iter()
        .map(|(a, b)| {
            let (a, b) = (s.first + u32::from(*a) % n, s.first + u32::from(*b) % n);
            WordRange {
                first: a.min(b),
                last: a.max(b),
            }
        })
        .collect()
}

/// The project a request starts from (captions made first, and edited, for a resync) and
/// what the builder composes there; `None` when the clip shows no word.
fn compose(base: &Project, t: &Transcript, r: &Req) -> Option<(Project, Vec<Op>)> {
    let s = shown(base, t)?;
    let a = art('a');
    Some(match r {
        Req::Captions(fr) => {
            let words = fr.map(|f| ranges(s, &[f])[0]);
            let c = captions_from_transcript(base, "c1", t, &a, words, "t3", "st1").unwrap();
            (base.clone(), c.ops)
        }
        Req::Resync => {
            let c = captions_from_transcript(base, "c1", t, &a, None, "t3", "st1").unwrap();
            let made = apply(base, c.ops).project;
            // The same number of words, other texts (a typed correction).
            let n = block(&made, "cap1").words.len();
            let text = vec!["x"; n].join(" ");
            let edited = apply(
                &made,
                vec![
                    CaptionSetText {
                        item: "cap1".into(),
                        text,
                    }
                    .into(),
                ],
            )
            .project;
            let c = caption_resync(&edited, "cap1", t, &a, None).unwrap();
            (edited, c.ops)
        }
        Req::Paper(fr, keep, fillers) => {
            let mode = if *keep {
                PaperMode::Keep
            } else {
                PaperMode::Cut
            };
            let rs = ranges(s, fr);
            if *keep && rs.is_empty() {
                return None;
            }
            let c = paper_edit(base, "c1", t, &art('a'), &rs, mode, *fillers).unwrap();
            (base.clone(), c.ops)
        }
    })
}

/// Every track's items without their ids: start, length, `sourceIn` and a caption's words.
fn shape(p: &Project) -> Vec<Vec<String>> {
    p.timelines[0]
        .tracks
        .iter()
        .map(|t| {
            t.items
                .iter()
                .map(|i| {
                    let words = match &i.body {
                        fin_core::ItemBody::Caption { block } => format!("{:?}", block.words),
                        _ => String::new(),
                    };
                    format!("{} {} {:?} {words}", i.start, i.duration, i.source_in())
                })
                .collect()
        })
        .collect()
}

/// A concurrent edit of another author: a clip inserted at the timeline's start on `t1`
/// (ripple), or the trailing clip `c2` trimmed.
fn theirs(k: u8) -> Op {
    match k {
        0 => clip_op("$x", secs(0), secs(60), secs(1), secs(1)),
        _ => common::trim("c2", fin_core::Edge::End, rat(-1, 2)),
    }
}

proptest! {
    #![proptest_config(prop_config(128))]

    #[test]
    fn builders_in_property_generators(c in case(), r in req(), k in 0u8..2) {
        let t = c.transcript();
        let Some((base, ops)) = compose(&c.project(), &t, &r) else { return Ok(()) };
        let applied = try_apply(&base, ops.clone())
            .map_err(|e| TestCaseError::fail(format!("{r:?}: {e:?} for {ops:?}")))?;
        assert_well_formed(&applied.project);
        // Replay: the committed tx re-run from the base.
        let replayed = apply_committed(&base, &tx(ops.clone()), &applied.bindings);
        prop_assert_eq!(&replayed.unwrap().project, &applied.project);
        // Undo restores the base exactly.
        prop_assert_eq!(&undo(&applied), &base);
        // Rebase over a concurrent edit.
        let other = theirs(k);
        prop_assume!(try_apply(&base, vec![other.clone()]).is_ok());
        // Neither edit touches what the other does: both orders merge, and converge.
        let ab = rebase_over(&base, vec![other.clone()], ops.clone());
        let ba = rebase_over(&base, ops.clone(), vec![other.clone()]);
        let (ab, ba) = match (ab, ba) {
            (Ok(ab), Ok(ba)) => (ab.applied.project, ba.applied.project),
            (ab, ba) => {
                return Err(TestCaseError::fail(format!(
                    "{r:?} vs {other:?}: {:?} / {:?}",
                    ab.err(),
                    ba.err()
                )))
            }
        };
        prop_assert_eq!(shape(&ab), shape(&ba), "{:?} vs {:?}", r, other);
        if let Req::Paper(..) = &r {
            // The stale paper edit equals the same request composed at the head.
            let head = apply(&base, vec![other.clone()]).project;
            let (_, fresh) = compose(&head, &t, &r).unwrap();
            let fresh = try_apply(&head, fresh);
            prop_assert!(fresh.is_ok(), "{:?}", fresh);
            prop_assert_eq!(shape(&ab), shape(&fresh.unwrap().project));
        }
    }

    /// A resync straight after the import changes nothing, whatever the clip's `sourceIn` and
    /// speed and a trim of the caption since, but for a two-word caption held at both edges
    /// (`held_two`: retimed once, within the held amounts, #798); after a typed correction a
    /// resync restores the words, and a second resync changes nothing (review S3).
    #[test]
    fn resync_after_import_is_a_noop(c in case(), edge in any::<bool>(), frames in -6i64..12) {
        let t = c.transcript();
        let base = c.project();
        prop_assume!(shown(&base, &t).is_some());
        let made = captions_from_transcript(&base, "c1", &t, &art('a'), None, "t3", "st1").unwrap();
        let made = apply(&base, made.ops).project;
        let fresh = made.clone();
        let trim = fin_core::ItemTrim {
            item: "cap1".into(),
            edge: if edge { fin_core::Edge::Start } else { fin_core::Edge::End },
            delta: rat(frames, 30),
            mode: fin_core::TrimMode::Overwrite,
            alone: false,
        };
        let made = match try_apply(&made, vec![trim.into()]) {
            Ok(a) => a.project,
            Err(_) => made,
        };
        let again = caption_resync(&made, "cap1", &t, &art('a'), None);
        let again = match again {
            Ok(c) => c,
            // A trim may hide every word.
            Err(e) if e.details["reason"] == "remapEmpty" => return Ok(()),
            Err(e) => return Err(TestCaseError::fail(format!("{e:?}"))),
        };
        match held_two(&made, &c, &t) {
            None => prop_assert!(again.ops.is_empty(), "{:?}", again.ops),
            // The kept blind spot (#728, #798): timed by another line, within the held amounts,
            // and then settled.
            Some(held) => {
                // As shown: a trim may leave stored times outside the caption.
                let dur = item(&made, "cap1").duration;
                let was: Vec<fin_core::Word> = block(&made, "cap1")
                    .words
                    .iter()
                    .map(|w| fin_core::Word {
                        start: w.start.clamp(Rational::zero(), dur),
                        end: w.end.clamp(Rational::zero(), dur),
                        ..w.clone()
                    })
                    .collect();
                if let Some(op) = again.ops.first() {
                    prop_assert_eq!(again.ops.len(), 1);
                    let now = serde_json::to_value(op).unwrap()["words"].clone();
                    let now: Vec<fin_core::Word> = serde_json::from_value(now).unwrap();
                    prop_assert_eq!(now.len(), 2);
                    prop_assert_eq!((now[0].start, now[1].end), (was[0].start, was[1].end));
                    for (a, b) in now.iter().zip(&was) {
                        for d in [a.start.checked_sub(b.start), a.end.checked_sub(b.end)] {
                            let d = d.unwrap();
                            prop_assert!(d.max(d.checked_neg().unwrap()) <= held, "{now:?} {was:?}");
                        }
                    }
                    let settled = apply(&made, again.ops).project;
                    let third = caption_resync(&settled, "cap1", &t, &art('a'), None).unwrap();
                    prop_assert!(third.ops.is_empty(), "{:?}", third.ops);
                }
            }
        }
        // Twice is once, from a typed correction of the fresh import.
        let n = block(&fresh, "cap1").words.len();
        let edited = apply(
            &fresh,
            vec![CaptionSetText { item: "cap1".into(), text: vec!["x"; n].join(" ") }.into()],
        )
        .project;
        let once = caption_resync(&edited, "cap1", &t, &art('a'), None).unwrap();
        let once = apply(&edited, once.ops).project;
        let twice = caption_resync(&once, "cap1", &t, &art('a'), None).unwrap();
        prop_assert!(twice.ops.is_empty(), "{:?}", twice.ops);
    }

    /// A paper edit of a clip linked with an audio clip of other extents keeps them in sync:
    /// every group after it holds pieces whose `start − sourceIn` moved alike (review B1).
    #[test]
    fn paper_edits_keep_linked_members_in_sync(
        c in case(),
        lead in -30i64..30,
        tail in -30i64..30,
        fr in prop::collection::vec((0u8..16, 0u8..16), 1..3),
        keep in any::<bool>(),
    ) {
        let t = c.transcript();
        let at = rat(c.at_frames + 30, 30);
        let len = rat(c.len_frames, 30);
        let a_at = (at + rat(lead, 30)).unwrap();
        let a_len = (len + rat(tail - lead, 30)).unwrap();
        prop_assume!(a_len > rat(1, 30));
        let audio: Op = fin_core::ItemInsert {
            id: "$au".into(),
            track: "t2".into(),
            at: a_at,
            duration: a_len,
            mode: fin_core::InsertMode::Ripple,
            body: fin_core::ItemBody::Clip { asset: "$a".into(), source_in: secs(5), speed: secs(1) },
        }
        .into();
        let link: Op = fin_core::ItemLink { items: vec!["$c".into(), "$au".into()], id: "$l".into() }.into();
        let base = project_with(vec![
            clip_op("$c", at, rat(c.source_in_ms, 1000), rat(c.speed.0, c.speed.1), len),
            audio,
            link,
        ]);
        // A linked pair downstream on both tracks (c3 on t1, c4 on t2), a second after both.
        let after = ((at + len).unwrap().max((a_at + a_len).unwrap()) + secs(1)).unwrap();
        let down = |id: &str, track: &str| -> Op {
            fin_core::ItemInsert {
                id: id.into(),
                track: track.into(),
                at: after,
                duration: secs(1),
                mode: fin_core::InsertMode::Overwrite,
                body: fin_core::ItemBody::Clip { asset: "a1".into(), source_in: secs(30), speed: secs(1) },
            }
            .into()
        };
        let pair: Op = fin_core::ItemLink { items: vec!["$dv".into(), "$da".into()], id: "$l2".into() }.into();
        let base = apply(&base, vec![down("$dv", "t1"), down("$da", "t2"), pair]).project;
        let Some(s) = shown(&base, &t) else { return Ok(()) };
        TOTAL.fetch_add(1, Ordering::Relaxed);
        let mode = if keep { PaperMode::Keep } else { PaperMode::Cut };
        let composed = match paper_edit(&base, "c1", &t, &art('a'), &ranges(s, &fr), mode, false) {
            Ok(x) => x,
            Err(e) if e.code == "INVALID_REQUEST" => {
                // Only a cut under a frame from a member's edge (no gap is refused since the
                // tracks close ranges, #724), and not for most cases.
                let reason = e.details["reason"].as_str().unwrap_or_default();
                prop_assert_eq!(reason, "linkedEdge", "{:?}", e);
                let skipped = SKIPPED.fetch_add(1, Ordering::Relaxed) + 1;
                let total = TOTAL.load(Ordering::Relaxed);
                prop_assert!(total < 40 || skipped * 4 < total, "{} of {} refused", skipped, total);
                return Ok(());
            }
            Err(e) => return Err(TestCaseError::fail(format!("{e:?}"))),
        };
        let applied = try_apply(&base, composed.ops.clone())
            .map_err(|e| TestCaseError::fail(format!("{e:?} for {:?}", composed.ops)))?;
        assert_well_formed(&applied.project);
        prop_assert_eq!(&undo(&applied), &base);
        // `start − sourceIn / speed` of each piece moved by the same time in every group.
        let z = |i: &fin_core::Item| {
            let fin_core::ItemBody::Clip { source_in, speed, .. } = &i.body else { unreachable!() };
            i.start.checked_sub(source_in.checked_div(*speed).unwrap()).unwrap()
        };
        let z0: Vec<Rational> = ["c1", "c2"].iter().map(|id| z(item(&base, id))).collect();
        // The downstream pair moved alike, and stays one group.
        let (d3, d4) = (item(&applied.project, "c3"), item(&applied.project, "c4"));
        prop_assert_eq!(
            (z(d3) - z(item(&base, "c3"))).unwrap(),
            (z(d4) - z(item(&base, "c4"))).unwrap()
        );
        prop_assert!(d3.common.link.is_some() && d3.common.link == d4.common.link);
        // Whatever the links: every part of the video and of the audio that overlap on the
        // timeline moved by the same time (one segment), and they share a group.
        let parts = |k: usize| -> Vec<(Rational, Rational, Rational, Option<String>)> {
            applied.project.timelines[0].tracks[k]
                .items
                .iter()
                .filter(|i| i.id != "c3" && i.id != "c4")
                .map(|i| (i.start, i.end().unwrap(), (z(i) - z0[k]).unwrap(), i.common.link.clone()))
                .collect()
        };
        let (v, au) = (parts(0), parts(1));
        for (vs, ve, vm, vl) in &v {
            for (as_, ae, am, al) in &au {
                if vs < ae && as_ < ve {
                    prop_assert_eq!(vm, am, "{:?} / {:?}", v, au);
                    prop_assert!(vl.is_some() && vl == al, "{:?} / {:?}", v, au);
                }
            }
        }
    }
}
