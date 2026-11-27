//! The walk's track matte composites (arch D47, [`crate::matte_track`]): scheduled as an
//! instance is entered (each a level of the walk's stack, drawn between `MatteOpen` and
//! `MatteClose`), counted and charged, and handed to the layers whose masks read them.

use std::collections::BTreeMap;

use fin_core::eval::Layer;
use serde_json::{Value, json};

use super::{At, Draw, Level, State};
use crate::matte_track::{MAX_MATTE_TRACKS, MatteKey, order, reads};
use crate::memory::pair_bytes;
use crate::output::Skipped;
use crate::source::LayerIssue;
use crate::stages::{Resources, TrackMatte};
use crate::transition::schedule as steps;

/// A level that draws a composite: its key, where its skips start, whether it opened.
pub(super) struct Composite {
    key: MatteKey,
    before: usize,
    open: bool,
}

/// The frame's composites: the instances numbered so far, how many composites were made, and
/// each scheduled one's outcome once known.
#[derive(Default)]
pub(super) struct Made {
    pub(super) instances: u32,
    made: usize,
    tracks: BTreeMap<MatteKey, TrackMatte>,
}

fn limit(details: serde_json::Value) -> LayerIssue {
    LayerIssue {
        code: "MEDIA_LIMIT".into(),
        details,
    }
}

/// Schedules the composites of `mattes` (the instance of the level on top of `stack`): a level
/// each, the first to make on top; past [`MAX_MATTE_TRACKS`] a frame, or past its memory cap,
/// a track is not made and its readers are told why.
pub(super) fn schedule<'a>(
    mattes: &'a BTreeMap<String, Vec<Layer>>,
    stack: &mut Vec<Level<'a>>,
    st: &mut State<'_>,
) {
    let Some(top) = stack.last() else {
        return;
    };
    let (instance, frame, out) = (top.instance, top.frame, top.out);
    let mut levels = Vec::new();
    for track in order(mattes, top.layers) {
        let key = MatteKey {
            instance,
            track: track.to_string(),
        };
        let layers = &mattes[track];
        if st.mattes.made >= MAX_MATTE_TRACKS {
            let issue = limit(json!({ "limit": "matteTracks", "max": MAX_MATTE_TRACKS }));
            st.mattes.tracks.insert(key, Err(issue));
            continue;
        }
        // Its pair (one texture kept for the frame) and an open transition's, held for the
        // frame.
        let pairs = 1 + u64::from(steps(layers).iter().any(|s| s.open));
        if let Err(bytes) = st.ledger.take(pairs * pair_bytes(out), 0) {
            let cap = st.ledger.cap();
            let issue = limit(json!({ "limit": "gpuMemory", "bytes": bytes, "budget": cap }));
            st.mattes.tracks.insert(key, Err(issue));
            continue;
        }
        st.mattes.made += 1;
        let mut level = Level::new(layers, frame, out, true, instance);
        level.matte = Some(Composite {
            key,
            before: 0,
            open: false,
        });
        levels.push(level);
    }
    stack.extend(levels.into_iter().rev());
}

/// Opens `level`'s composite before its first layer (once).
pub(super) fn open<E>(
    level: &mut Level<'_>,
    st: &mut State<'_>,
    draw: &mut impl FnMut(Draw<'_, '_>) -> Result<(), E>,
) -> Result<(), E> {
    let Some(m) = level.matte.as_mut().filter(|m| !m.open) else {
        return Ok(());
    };
    m.open = true;
    m.before = st.skips.len();
    draw(Draw::MatteOpen)
}

/// Closes composite `m`: what its layers left out becomes its readers' to report.
pub(super) fn close<E>(
    m: Composite,
    st: &mut State<'_>,
    draw: &mut impl FnMut(Draw<'_, '_>) -> Result<(), E>,
) -> Result<(), E> {
    let notes = st
        .skips
        .drain(m.before..)
        .map(|s| note(s, &m.key.track))
        .collect();
    st.mattes
        .tracks
        .insert(m.key.clone(), Ok((m.key.clone(), notes)));
    draw(Draw::MatteClose(&m.key))
}

/// A composite layer's skip as an issue of the layer it masks: its code and details, the
/// source layer (`source`, `sourceDrawn`; a mask of its own as `sourceMask`) and the track.
/// A skip that is itself a note (the source's mask read another matte track that failed)
/// keeps its deepest `source` and `track`; the link through this track goes first in `via`
/// (`{track, source, mask}`, outermost first).
fn note(s: Skipped, track: &str) -> LayerIssue {
    let mut details = if s.details.is_object() {
        s.details
    } else {
        json!({ "value": s.details })
    };
    let mask = details.as_object_mut().and_then(|d| d.remove("mask"));
    if details.get("track").is_some() && details.get("source").is_some() {
        let mut via = vec![json!({ "track": track, "source": s.item, "mask": mask })];
        if let Some(Value::Array(inner)) = details.get_mut("via").map(Value::take) {
            via.extend(inner);
        }
        details["via"] = Value::Array(via);
        return LayerIssue {
            code: s.code,
            details,
        };
    }
    if let Some(mask) = mask {
        details["sourceMask"] = mask;
    }
    details["source"] = json!(s.item);
    details["sourceDrawn"] = json!(s.drawn);
    details["track"] = json!(track);
    LayerIssue {
        code: s.code,
        details,
    }
}

/// The composites `l`'s masks read, met `at`, into `res`. A level walked for its skips alone
/// made none: its layers are not drawn, so their track masks are taken as made, with nothing
/// to report.
pub(super) fn fill(l: &Layer, at: &At, made: &Made, res: &mut Resources) {
    for t in reads(l) {
        let key = MatteKey {
            instance: at.instance,
            track: t.to_string(),
        };
        let got = match made.tracks.get(&key) {
            Some(m) => m.clone(),
            None if !at.drawing => Ok((key, Vec::new())),
            None => continue,
        };
        res.tracks.insert(t.to_string(), got);
    }
}
