//! The builders over transcripts in the property generators (plan 8C Task 19, with 4B's
//! replay and rebase properties): random clips (start, `sourceIn`, speed, length) and
//! transcripts (word lengths, pauses, fillers) through `captions_from_transcript`,
//! `caption_resync` and `paper_edit`. What a builder composes commits as one client tx, replays
//! to the same state, is undone exactly, and rebased over a concurrent edit merges as the
//! same request composed at the head does (a paper edit), or both orders converge.

mod common;
mod transcript_support;

use common::stale::rebase_over;
use common::*;
use fin_core::analysis::{Transcript, WordRange};
use fin_core::compose::{PaperMode, caption_resync, captions_from_transcript, paper_edit};
use fin_core::{CaptionSetText, Op, Project, apply_committed};
use proptest::prelude::*;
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
            let made = try_apply(base, c.ops).ok()?.project;
            let edited = apply(
                &made,
                vec![
                    CaptionSetText {
                        item: "cap1".into(),
                        text: "edited text".into(),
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
            let c = paper_edit(base, "c1", t, &rs, mode, *fillers).unwrap();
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
        let applied = match try_apply(&base, ops.clone()) {
            Ok(a) => a,
            // A caption block shorter than a frame is the insert's to refuse.
            Err(e) if matches!(r, Req::Captions(_)) && e.code == "INVALID_RANGE" => return Ok(()),
            Err(e) => return Err(TestCaseError::fail(format!("{r:?}: {e:?} for {ops:?}"))),
        };
        assert_well_formed(&applied.project);
        // Replay: the committed tx re-run from the base.
        let replayed = apply_committed(&base, &tx(ops.clone()), &applied.bindings);
        prop_assert_eq!(&replayed.unwrap().project, &applied.project);
        // Undo restores the base exactly.
        prop_assert_eq!(&undo(&applied), &base);
        // Rebase over a concurrent edit.
        let other = theirs(k);
        prop_assume!(try_apply(&base, vec![other.clone()]).is_ok());
        let ab = rebase_over(&base, vec![other.clone()], ops.clone()).ok().map(|x| x.applied.project);
        let ba = rebase_over(&base, ops.clone(), vec![other.clone()]).ok().map(|x| x.applied.project);
        if let (Some(ab), Some(ba)) = (&ab, &ba) {
            prop_assert_eq!(shape(ab), shape(ba), "{:?} vs {:?}", r, other);
        }
        if let (Req::Paper(..), Some(ab)) = (&r, &ab) {
            // The stale paper edit equals the same request composed at the head.
            let head = apply(&base, vec![other.clone()]).project;
            let (_, fresh) = compose(&head, &t, &r).unwrap();
            let fresh = try_apply(&head, fresh);
            prop_assert!(fresh.is_ok(), "{:?}", fresh);
            prop_assert_eq!(shape(ab), shape(&fresh.unwrap().project));
        }
        if matches!(r, Req::Paper(..)) && k == 0 {
            prop_assert!(ab.is_some(), "a paper edit conflicts with an insert before it");
        }
    }
}
