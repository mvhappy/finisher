//! Shared fixtures of the builders over transcripts (plan 8C Task 19): transcripts, artifact
//! refs and a project with one clip and a caption track.
#![allow(dead_code)]

use fin_core::analysis::{ArtifactRef, TWord, Transcript, TranscriptModels, WordTiming};
use fin_core::{
    InsertMode, ItemBody, ItemInsert, Op, Project, Rational, Track, TrackKind, apply_tx,
};

use super::common::{av_asset, project, secs, tx};

pub fn word(text: &str, start: u64, end: u64) -> TWord {
    TWord {
        text: text.into(),
        spoken: None,
        start_ms: start,
        end_ms: end,
        conf: 0.9,
        timing: WordTiming::Aligned,
        speaker: None,
        filler: false,
    }
}

pub fn filler(text: &str, start: u64, end: u64) -> TWord {
    TWord {
        filler: true,
        ..word(text, start, end)
    }
}

pub fn transcript(words: Vec<TWord>) -> Transcript {
    Transcript {
        language: "en".into(),
        models: TranscriptModels {
            asr: "parakeet".into(),
            aligner: "wav2vec2".into(),
            corrector: "none".into(),
        },
        words,
        segments: vec![],
        silences: vec![],
    }
}

/// `w0`, `w1`, …: word `i` at `[i × 1000, i × 1000 + 400]` ms.
pub fn numbered(n: u64) -> Transcript {
    transcript(
        (0..n)
            .map(|i| word(&format!("w{i}"), i * 1000, i * 1000 + 400))
            .collect(),
    )
}

/// `ar:transcript:` and 16 times `c`.
pub fn art(c: char) -> ArtifactRef {
    ArtifactRef::parse(&format!("ar:transcript:{}", c.to_string().repeat(16))).unwrap()
}

pub fn rat(n: i64, d: i64) -> Rational {
    Rational::new(n, d).unwrap()
}

/// A clip of asset `$a` (inserted with it) on `t1`.
pub fn clip_op(
    id: &str,
    at: Rational,
    source_in: Rational,
    speed: Rational,
    duration: Rational,
) -> Op {
    ItemInsert {
        id: id.into(),
        track: "t1".into(),
        at,
        duration,
        mode: InsertMode::Ripple,
        body: ItemBody::Clip {
            asset: "$a".into(),
            source_in,
            speed,
        },
    }
    .into()
}

/// Asset `a1` (100 s), the clips `clips` on `t1`, caption track `t3` and style `st1` (made
/// from `preset:bold`: blocks split at a pause of 1/2 s or a span over 3 s).
pub fn project_with(clips: Vec<Op>) -> Project {
    let mut p = project();
    p.timelines[0]
        .tracks
        .push(Track::new("t3", TrackKind::Caption, "C1"));
    let mut ops = vec![av_asset("$a", secs(100))];
    ops.extend(clips);
    ops.push(
        serde_json::from_value(
            serde_json::json!({"op": "style.add", "id": "$s", "name": "Talk", "from": "preset:bold"}),
        )
        .unwrap(),
    );
    apply_tx(&p, &tx(ops), &mut fin_core::MemIds::after(&p))
        .unwrap()
        .project
}

/// `c1`: a 10 s clip at 0 from source 0 at speed 1.
pub fn one_clip() -> Project {
    project_with(vec![clip_op("$c", secs(0), secs(0), secs(1), secs(10))])
}

/// The item `id` of the first timeline.
pub fn item<'a>(p: &'a Project, id: &str) -> &'a fin_core::Item {
    p.timelines[0]
        .tracks
        .iter()
        .flat_map(|t| &t.items)
        .find(|i| i.id == id)
        .unwrap_or_else(|| panic!("no item {id}"))
}

/// The caption block of item `id`.
pub fn block<'a>(p: &'a Project, id: &str) -> &'a fin_core::CaptionBlock {
    match &item(p, id).body {
        ItemBody::Caption { block } => block,
        b => panic!("{id} is not a caption: {b:?}"),
    }
}

/// Track `t`'s items as `(id, start, duration, sourceIn)` (sourceIn 0 for a non-clip).
pub fn rows(p: &Project, t: usize) -> Vec<(String, Rational, Rational, Rational)> {
    p.timelines[0].tracks[t]
        .items
        .iter()
        .map(|i| {
            (
                i.id.clone(),
                i.start,
                i.duration,
                i.source_in().unwrap_or_default(),
            )
        })
        .collect()
}
