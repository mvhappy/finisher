//! `eval_audio`: what the mixer plays over a range (sub-project 4 spec §5.4, plan 4C Decision
//! 41). Gains stay in dB (no `pow` in `fin-core`); the mixer turns them and the shapes into
//! amplitudes.
//!
//! - Audio tracks sound their clips; nested items sound their timeline's audio, on any track.
//!   A muted track is omitted; when any track that sounds (an audio track, or one holding a
//!   nested item) is soloed, only soloed ones sound. Mute and solo apply per timeline: a nested
//!   timeline's own flags decide among its tracks.
//! - Clip items sound over their extent with transitions (`[cut − d/2, cut + d/2)` extends A
//!   and starts B early); other kinds on audio tracks are silent in 4C. Under a transition of a
//!   kind this build does not draw (a pack's, arch D47; one on an audio track comes only from
//!   replay or an internal apply) a clip or a nested item sounds to the cut, its window's
//!   midpoint, as a picture cuts there: that side has no crossfade (its fades apply as at a
//!   plain cut).
//! - Gain is the track gain plus the item's `audio.gain` (keyframed in dB; only number
//!   keyframes count), times the item's shapes: `fadeIn` over the item's first `fadeIn`,
//!   `fadeOut` over its last `fadeOut`, and a crossfade's `crossOut`/`crossIn` over its window
//!   with its curve. A side with a crossfade has no fade (never a double fade).
//! - A nested item's audio is its timeline's plan over the matching range (`sourceIn` on),
//!   clipped to the nested item's extent and moved onto this timeline, then shaped by the
//!   nested item's own audio as a clip is: its track gain and `audio.gain` add in dB (a
//!   keyframed one as an exact `add` term), its `audio.pan` adds to the pan (the mixer clamps
//!   the sum), and its fades and crossfade sides multiply after the contents' own shapes
//!   ([`super::audio_nested`]); its items list the nested items they sound through (`via`).
//!   A missing timeline is silent; a cycle is `NESTED_CYCLE`, and more than
//!   [`super::MAX_NESTED_LAYERS`] nested items in all `NESTED_TOO_LARGE`.
//! - Gain segments break at gain keyframes, fade ends and transition edges; pan segments at
//!   pan keyframes. They are the pieces of the item's whole evaluation (over its extent, within
//!   the enclosing nested items' extents) that meet `[from, to)`, uncut by the range (audit
//!   RENDER-9): the first may start before the item's `from` and the last end after its `to`,
//!   so the mixer measures each piece from the samples the full mix does.
//! - Each clip's enabled audio effects come with it ([`super::audio_effects`]); a nested
//!   item's are shifted with its gain and pan. A container's own effects (a nested item's) are
//!   not in the plan: effects run per clip, and compressing a sum is not compressing its
//!   parts; `effect.add` refuses audio effects on anything but a clip until nested-bus
//!   processing exists.
//! - An item the range clips at its start carries a pre-roll ([`super::audio_preroll`], audit
//!   RENDER-3): its origin (its extent start, or where an enclosing nested item clips it), the
//!   source time there, and where its effects and stretch start (about 500 ms before the range),
//!   so the mix of a range is the full mix's slice. Its effects are planned from there.
//! - Each track is indexed once ([`TrackIndex`]) and only the items that can meet the range
//!   are visited.

use std::collections::BTreeSet;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::CoreError;
use crate::eval::MAX_NESTED_LAYERS;
use crate::eval::audio_effects::{AudioEffectPlan, effects_of};
use crate::eval::audio_nested::Outer;
use crate::eval::audio_preroll::{PreRoll, pre_roll};
use crate::eval::frame::{nested_cycle, nested_too_large};
use crate::eval::range::RangeTransition;
use crate::eval::segments::{NumberCurve, breakpoints};
use crate::eval::source::clip_time;
use crate::eval::transition::{TrackIndex, Window, extent};
use crate::eval::{MAX_NESTING, check_audio, timeline_of};
use crate::model::{
    AudioParams, Curve, Interp, Item, ItemBody, ParamValue, Project, Timeline, Track, TrackKind,
};
use crate::time::Rational;

/// The items sounding in `[from, to)` of one timeline, in track then time order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AudioPlan {
    pub timeline: String,
    pub from: Rational,
    pub to: Rational,
    pub items: Vec<AudioItem>,
}

/// One item's part of the range: it plays `asset` from `sourceFrom` at `speed` over the
/// timeline span `[from, to)`. `gain` and `pan` cover that span without gaps, in order, with
/// the pieces of the item's whole evaluation: where the range clips the item, the first may
/// start before `from` and the last end after `to` (read them only within the span). An
/// item of a nested timeline lists the nested items it sounds through in `via`, outermost
/// first (its `item` and `track` are its own, on the nested timeline). `effects` are its
/// enabled effects with their numbers as segments over `[from, to)`, or over
/// `[preRoll.from, to)` when the item has a pre-roll, uncut by that span like `gain` and
/// `pan` (#567).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AudioItem {
    pub item: String,
    pub track: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub via: Vec<String>,
    pub asset: String,
    pub from: Rational,
    pub to: Rational,
    pub source_from: Rational,
    pub speed: Rational,
    pub gain: Vec<GainSegment>,
    pub pan: Vec<PanSegment>,
    /// The item's enabled audio effects in its order (plan 6C Decision 15); absent when none,
    /// so plans without effects hash as before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<AudioEffectPlan>,
    /// Where the item really starts, and where the mixer starts its effects and stretch, when
    /// the range clips its start (audit RENDER-3, sub-project 6 spec §8.2); absent otherwise,
    /// so plans of unclipped items hash as before. `effects` then cover `[preRoll.from, to)`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre_roll: Option<PreRoll>,
}

/// Gain over `[from, to)` in dB: `db` are the end values of the keyframe span the segment
/// lies in, `u` the segment's progress range through that span, so the dB at progress `x` of
/// the segment is `lerp(db[0], db[1], ease(lerp(u[0], u[1], x)))` with `ease` from `interp`
/// (`hold`: `db[0]` throughout), plus each of the `add` terms at `x`. The `shapes` multiply
/// the amplitude.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GainSegment {
    pub from: Rational,
    pub to: Rational,
    pub db: [f64; 2],
    pub interp: Interp,
    pub u: [f64; 2],
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shapes: Vec<Shape>,
    /// The keyframed gains of the nested items the segment sounds through, innermost first
    /// (audit RENDER-1); absent when none, so other plans hash as before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub add: Vec<CurveTerm>,
}

/// A curve added to a segment's own value, read like it over the same progress `x`:
/// `lerp(v[0], v[1], ease(lerp(u[0], u[1], x)))` with `ease` from `interp`. A nested item's
/// keyframed gain (dB) or pan over its contents: one `interp`/`u` cannot hold two eased curves,
/// so their sum is kept exact as terms.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CurveTerm {
    pub v: [f64; 2],
    pub interp: Interp,
    pub u: [f64; 2],
}

/// A fade or crossfade side over a segment: `p` is its progress at the segment's ends (0 → 1
/// across the whole fade). Its amplitude factor is `curve(p)` for `fadeIn`/`crossIn` and
/// `curve(1 − p)` for `fadeOut`/`crossOut` (`linear`: `x`; `equalPower`: `sqrt(x)`-shaped, as
/// the mixer defines it).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Shape {
    pub kind: ShapeKind,
    pub curve: Curve,
    pub p: [f64; 2],
}

/// Which fade a [`Shape`] is.
// `AudioShapeKind` in the schema: a mask's outline is the model's `ShapeKind`, and two
// definitions of one name make schemars number the second.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "AudioShapeKind")]
pub enum ShapeKind {
    FadeIn,
    FadeOut,
    CrossIn,
    CrossOut,
}

/// Pan over `[from, to)` (−1 left … 1 right; the mixer clamps the sum with the `add` terms),
/// read like [`GainSegment`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PanSegment {
    pub from: Rational,
    pub to: Rational,
    pub pan: [f64; 2],
    pub interp: Interp,
    pub u: [f64; 2],
    /// The keyframed pans of the nested items the segment sounds through, innermost first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub add: Vec<CurveTerm>,
}

/// The audio plan of `timeline` over `[from, to)`. Errors: `INVALID_RANGE` (`from ≥ to`),
/// `NOT_FOUND` (the timeline), `TIME_OVERFLOW`, and `INTERNAL` should a value come out
/// non-finite.
pub fn eval_audio(
    project: &Project,
    timeline: &str,
    from: Rational,
    to: Rational,
) -> Result<AudioPlan, CoreError> {
    Ok(sounded(project, timeline, from, to)?.0)
}

/// What [`sounded`] finds beside the plan: of each audio-track transition whose window meets
/// the range on a track that sounds (`eval::range`'s inputs; the mixer reads no transition
/// param yet), the assets its params name and, for a kind this build does not mix (a pack's,
/// arch D47), the transition itself, once, in the order met.
#[derive(Default)]
pub(crate) struct Sounded {
    pub assets: BTreeSet<String>,
    pub transitions: Vec<RangeTransition>,
}

/// [`eval_audio`], with what its audio-track transitions bring ([`Sounded`]).
pub(crate) fn sounded(
    project: &Project,
    timeline: &str,
    from: Rational,
    to: Rational,
) -> Result<(AudioPlan, Sounded), CoreError> {
    if from >= to {
        return Err(
            CoreError::new("INVALID_RANGE", "the audio range must end after it starts")
                .with_details(json!({ "from": from.to_string(), "to": to.to_string() }))
                .with_fix("pass a range whose end is later than its start"),
        );
    }
    let tl = timeline_of(project, timeline)?;
    let mut mix = Mix {
        project,
        stack: Vec::new(),
        nested: 0,
        found: Sounded::default(),
    };
    let items = mix.items(tl, from, to, None)?;
    let plan = AudioPlan {
        timeline: tl.id.clone(),
        from,
        to,
        items,
    };
    check_audio(&plan)?;
    Ok((plan, mix.found))
}

/// One evaluation's walk through nested timelines.
struct Mix<'a> {
    project: &'a Project,
    /// The timelines being evaluated, outermost first.
    stack: Vec<&'a str>,
    /// Nested items sounded so far ([`MAX_NESTED_LAYERS`]).
    nested: usize,
    /// What the sounding audio-track transitions bring ([`Sounded`]).
    found: Sounded,
}

fn is_nested(item: &Item) -> bool {
    matches!(item.body, ItemBody::Nested { .. })
}

impl<'a> Mix<'a> {
    /// The items of `tl` sounding in `[from, to)`, in track then time order. `outer` is the
    /// span the enclosing nested items let `tl` sound in (`None` at the top): an item's origin
    /// is its extent start, or the span's start when that is later, and its curves' pieces lie
    /// within its extent and that span.
    fn items(
        &mut self,
        tl: &'a Timeline,
        from: Rational,
        to: Rational,
        outer: Option<Outside>,
    ) -> Result<Vec<AudioItem>, CoreError> {
        if self.stack.contains(&tl.id.as_str()) || self.stack.len() >= MAX_NESTING {
            return Err(nested_cycle(&self.stack, &tl.id));
        }
        self.stack.push(&tl.id);
        let sounds = |t: &&Track| t.kind == TrackKind::Audio || t.items.iter().any(is_nested);
        let solo = tl.tracks.iter().filter(sounds).any(|t| t.solo);
        let mut items = Vec::new();
        for track in tl.tracks.iter().filter(sounds) {
            if track.mute || (solo && !track.solo) {
                continue;
            }
            let index = TrackIndex::new(track)?;
            for i in index.candidates(from, to, false) {
                let item = &track.items[i];
                let (into, out) = index.roles(i);
                if track.kind == TrackKind::Audio {
                    let start = outer.map_or(from, |o| from.max(o.lo));
                    let meets = |w: &&Window| w.start < to && start < w.end;
                    for w in [into, out].into_iter().flatten().filter(meets) {
                        self.found_window(track, w);
                    }
                }
                // Under a transition this build does not mix (a pack's) the sound cuts at the
                // window's midpoint, as the picture does: no window, no crossfade side.
                let mixed = |w: &&Window| w.kind.builtin().is_some();
                let (into, out) = (into.filter(mixed), out.filter(mixed));
                if is_nested(item) {
                    let span = Span { from, to, outer };
                    self.nested(track, item, into, out, span, &mut items)?;
                } else if track.kind == TrackKind::Audio
                    && let Some(a) = audio_item(track, into, out, item, from, to, outer)?
                {
                    items.push(a);
                }
            }
        }
        self.stack.pop();
        Ok(items)
    }

    /// Audio-track transition window `w` of `track`, meeting the range: the assets its params
    /// name, and the transition itself once when this build does not mix its kind.
    fn found_window(&mut self, track: &Track, w: &Window) {
        let named = w.params.values().filter_map(ParamValue::asset);
        self.found.assets.extend(named.map(str::to_string));
        let listed = self.found.transitions.iter().any(|t| t.id == w.id);
        if w.kind.builtin().is_some() || listed {
            return;
        }
        self.found.transitions.push(RangeTransition {
            id: w.id.clone(),
            kind: w.kind.clone(),
            between: [
                track.items[w.out].id.clone(),
                track.items[w.into].id.clone(),
            ],
        });
    }

    /// The audio of nested item `item` (on `track`) over its extent within `[span.from,
    /// span.to)`.
    fn nested(
        &mut self,
        track: &Track,
        item: &Item,
        into: Option<&Window>,
        out: Option<&Window>,
        span: Span,
        items: &mut Vec<AudioItem>,
    ) -> Result<(), CoreError> {
        let Span { from, to, outer } = span;
        let ItemBody::Nested {
            timeline,
            source_in,
        } = &item.body
        else {
            return Ok(());
        };
        let (start, end) = extent(item, into, out)?;
        let (a, b) = (start.max(from), end.min(to));
        if a >= b {
            return Ok(());
        }
        let Ok(inner) = timeline_of(self.project, timeline) else {
            return Ok(());
        };
        self.nested += 1;
        if self.nested > MAX_NESTED_LAYERS {
            return Err(nested_too_large(&self.stack));
        }
        // Inner time = sourceIn + (outer − start): outer = inner + offset.
        let offset = item.start.checked_sub(*source_in)?;
        let own = Outer::new(track, item, into, out)?;
        let inner_from = a.checked_sub(offset)?;
        let inner_to = b.checked_sub(offset)?;
        // The full evaluation sounds the contents over the nested item's own extent (within
        // the enclosing ones').
        let (lo, hi) = outer.map_or((start, end), |o| (start.max(o.lo), end.min(o.hi)));
        let inner_outer = Outside {
            lo: lo.checked_sub(offset)?,
            hi: hi.checked_sub(offset)?,
        };
        for mut x in self.items(inner, inner_from, inner_to, Some(inner_outer))? {
            x.from = x.from.checked_add(offset)?;
            x.to = x.to.checked_add(offset)?;
            if let Some(p) = &mut x.pre_roll {
                p.shift(offset)?;
            }
            for s in &mut x.gain {
                s.from = s.from.checked_add(offset)?;
                s.to = s.to.checked_add(offset)?;
            }
            for s in &mut x.pan {
                s.from = s.from.checked_add(offset)?;
                s.to = s.to.checked_add(offset)?;
            }
            for s in x
                .effects
                .iter_mut()
                .flat_map(|e| e.numbers.values_mut().flatten())
            {
                s.from = s.from.checked_add(offset)?;
                s.to = s.to.checked_add(offset)?;
            }
            own.apply(&mut x);
            x.via.insert(0, item.id.clone());
            items.push(x);
        }
        Ok(())
    }
}

/// A range of a timeline and the span its enclosing nested items sound in ([`Mix::items`]).
#[derive(Clone, Copy)]
struct Span {
    from: Rational,
    to: Rational,
    outer: Option<Outside>,
}

/// The span `[lo, hi)` the enclosing nested items let a timeline sound in, in its own time.
#[derive(Clone, Copy)]
struct Outside {
    lo: Rational,
    hi: Rational,
}

/// The pieces `[p, q)` of `[lo, hi)` cut at `cuts` that meet `[a, b)`, in order.
pub(super) fn pieces_meeting(
    lo: Rational,
    hi: Rational,
    a: Rational,
    b: Rational,
    cuts: impl IntoIterator<Item = Rational>,
) -> Vec<(Rational, Rational)> {
    breakpoints(lo, hi, cuts)
        .windows(2)
        .map(|w| (w[0], w[1]))
        .filter(|&(p, q)| p < b && a < q)
        .collect()
}

/// A shape's window on the timeline.
pub(super) struct ShapeWindow {
    pub kind: ShapeKind,
    pub curve: Curve,
    pub start: Rational,
    pub end: Rational,
}

fn audio_item(
    track: &Track,
    into: Option<&Window>,
    out: Option<&Window>,
    item: &Item,
    from: Rational,
    to: Rational,
    outer: Option<Outside>,
) -> Result<Option<AudioItem>, CoreError> {
    let ItemBody::Clip {
        asset,
        source_in,
        speed,
    } = &item.body
    else {
        return Ok(None);
    };
    let (start, end) = extent(item, into, out)?;
    let (a, b) = (start.max(from), end.min(to));
    if a >= b {
        return Ok(None);
    }
    // The item's span in its whole evaluation: its curves are cut there, not at the range.
    let (origin, stop) = outer.map_or((start, end), |o| (start.max(o.lo), end.min(o.hi)));
    let pre = pre_roll(origin, a, *source_in, *speed, item.start)?;
    let params = item.common.audio.clone().unwrap_or_default();
    let shapes = shape_windows(&params, item, into, out)?;
    let kfs = |path: &str| {
        item.common
            .keyframes
            .get(path)
            .map_or(&[][..], Vec::as_slice)
    };
    let gain = NumberCurve::new(kfs("audio.gain"), params.gain, item.start)?;
    let pan = NumberCurve::new(kfs("audio.pan"), params.pan, item.start)?;

    let edges = shapes.iter().flat_map(|s| [s.start, s.end]);
    let cuts = gain.cuts().iter().copied().chain(edges);
    let mut gain_segments = Vec::new();
    for (p, q) in pieces_meeting(origin, stop, a, b, cuts) {
        let piece = gain.piece(p, q);
        gain_segments.push(GainSegment {
            from: p,
            to: q,
            db: [piece.v[0] + track.gain, piece.v[1] + track.gain],
            interp: piece.interp,
            u: piece.u,
            shapes: shapes_over(&shapes, p, q),
            add: Vec::new(),
        });
    }
    let cuts = pan.cuts().iter().copied();
    let pan_segments = pieces_meeting(origin, stop, a, b, cuts)
        .into_iter()
        .map(|(p, q)| {
            let piece = pan.piece(p, q);
            PanSegment {
                from: p,
                to: q,
                pan: piece.v,
                interp: piece.interp,
                u: piece.u,
                add: Vec::new(),
            }
        })
        .collect();
    Ok(Some(AudioItem {
        item: item.id.clone(),
        track: track.id.clone(),
        via: Vec::new(),
        asset: asset.clone(),
        from: a,
        to: b,
        source_from: clip_time(*source_in, *speed, a.checked_sub(item.start)?)?,
        speed: *speed,
        gain: gain_segments,
        pan: pan_segments,
        effects: effects_of(item, (origin, stop), pre.as_ref().map_or(a, |p| p.from), b)?,
        pre_roll: pre,
    }))
}

/// The fades (linear, from the item's own edges, each window placed past its edge by its
/// offset, [`AudioParams`]) and the crossfade sides. A side with a crossfade has no fade: the
/// crossfade shapes it already. A fade window that does not reach into the item shapes
/// nothing; one that reaches past an edge keeps the progress of the whole window.
pub(super) fn shape_windows(
    params: &AudioParams,
    item: &Item,
    into: Option<&Window>,
    out: Option<&Window>,
) -> Result<Vec<ShapeWindow>, CoreError> {
    let mut v = Vec::new();
    let mut push = |kind, curve, start, end| {
        v.push(ShapeWindow {
            kind,
            curve,
            start,
            end,
        })
    };
    if params.fade_in.is_positive() && into.is_none() {
        let s = item.start.checked_sub(params.fade_in_offset)?;
        let e = s.checked_add(params.fade_in)?;
        if e > item.start {
            push(ShapeKind::FadeIn, Curve::Linear, s, e);
        }
    }
    if params.fade_out.is_positive() && out.is_none() {
        let end = item.end()?;
        let e = end.checked_add(params.fade_out_offset)?;
        let s = e.checked_sub(params.fade_out)?;
        if s < end {
            push(ShapeKind::FadeOut, Curve::Linear, s, e);
        }
    }
    if let Some(w) = into {
        push(ShapeKind::CrossIn, w.curve, w.start, w.end);
    }
    if let Some(w) = out {
        push(ShapeKind::CrossOut, w.curve, w.start, w.end);
    }
    Ok(v)
}

/// The shapes whose window covers `[p, q)` (a window never starts or ends inside a piece).
pub(super) fn shapes_over(shapes: &[ShapeWindow], p: Rational, q: Rational) -> Vec<Shape> {
    use crate::eval::interp::progress;
    shapes
        .iter()
        .filter(|s| s.start < q && p < s.end)
        .map(|s| Shape {
            kind: s.kind,
            curve: s.curve,
            p: [progress(s.start, s.end, p), progress(s.start, s.end, q)],
        })
        .collect()
}
