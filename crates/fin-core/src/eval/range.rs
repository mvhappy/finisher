//! `references`: what a range of a timeline reaches (plan 6E Decision 8), for a render's
//! manifest, read grants and preflight. An interval walk, not a frame per frame: exact
//! rationals, and no frame is evaluated.
//!
//! - An item is in `[from, to)` when its extent with transitions (as [`TrackIndex`] resolves
//!   it for `eval_frame`) meets the range; drawn tracks are walked as `eval_frame` walks them
//!   (video and caption tracks, a muted one skipped). A muted video track an enabled track
//!   mask reads (arch D47) is walked too, only where the reading item is in the range: its
//!   items are the matte's, as `eval_frame` plans them in the instance's `mattes` (a drawn
//!   track's are walked already). Its items' own track masks are followed the same way.
//! - A nested item is walked into at its mapped source range, `sourceIn` + the part of its
//!   extent in range (a cycle, or more than [`MAX_NESTING`] timelines deep, is
//!   `NESTED_CYCLE`; a missing timeline reaches nothing). More than [`MAX_RANGE_VISITS`] items
//!   met inside nested timelines in all is `NESTED_TOO_LARGE`.
//! - Each item met brings its assets: a clip's, an image's or a graphic's own; every
//!   asset-valued effect parameter and graphic slot its keyframes reach in the range (a step
//!   value holds between keyframes, so the value at the range's start and at each keyframe
//!   inside it are all it takes); the mask's matte when the matte names an asset of the
//!   project (6D Task 4 adds `AssetKind::Matte`; before it a matte may be an artifact), and
//!   each enabled mask list entry's matte asset (arch D47).
//! - A drawn track's transition whose window meets the range brings the assets its params
//!   name (arch D47): in `assets`, not in an item's row. So does a sounding audio track's
//!   (the audio evaluator's range, mute and solo rules, through nested timelines).
//! - A caption block brings the faces its request names (`fonts`, sha256s) and is measured
//!   once with `m` (its request does not depend on the time); one that does not measure is in
//!   `unmeasured` with the reason and keys `eval_frame` would give (`noMeasurer` with no `m`).
//! - What the range sounds is `eval_audio`'s plan over it: its sources, asset-valued effect
//!   values, items and the nested items they sound through, so an audio track's clip (never
//!   drawn) is an input too.
//!
//! `items` lists each item once, in the order met (drawn first, then sounded), with the
//! assets it reaches itself (a nested item's are its own effects', not its timeline's) and its
//! enabled mask list entries; `mattes` each track a folded mask list reads, with the items it
//! holds under the reader, and `composites` the most track matte composites at once
//! ([`super::range_mattes`]).
//! `transitions` lists each transition of a kind this build does not draw or mix (a pack's,
//! arch D47) whose window meets the range, once: a drawn track's, then a sounding audio
//! track's (the audio evaluator's range, mute and solo rules, through nested timelines), so an
//! export preflight refuses it before the worker would skip or cut its sides.

use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::captions::{caption_request, measure_caption};
use crate::error::CoreError;
use crate::eval::audio::{AudioPlan, sounded};
use crate::eval::frame::{MAX_NESTING, kind_of, nested_cycle};
use crate::eval::plan::{ItemKind, PlanValue, Unmeasured, UnmeasuredReason};
use crate::eval::resolve::Resolver;
use crate::eval::timeline_of;
use crate::eval::transition::{TrackIndex, Window, extent};
use crate::layout::TextMeasurer;
use crate::model::{
    CaptionBlock, Item, ItemBody, ParamValue, Project, Resolution, Timeline, TrackKind,
    TransitionKindName,
};
use crate::time::Rational;

use super::range_mattes::{CompositeKey, Read, is_zero, peak};
pub use super::range_mattes::{MAX_MASKS, RangeMask, RangeMatte};
pub use super::range_raster::RangeRaster;
use super::range_raster::{scale_bound, scale_units};

/// How many items a range may meet inside nested timelines, at every level, in all: a timeline
/// nested many times over, each holding many items, cannot make the walk unbounded.
pub const MAX_RANGE_VISITS: usize = 1_000_000;

/// What `[from, to)` of a timeline reaches (see the module doc).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RangeRefs {
    /// Every asset an item in the range draws or sounds, through nested timelines.
    pub assets: BTreeSet<String>,
    /// The sha256s of the faces the range's caption blocks are measured and drawn with.
    pub fonts: BTreeSet<String>,
    /// The caption blocks in the range that do not measure, in the order met.
    pub unmeasured: Vec<UnmeasuredCaption>,
    pub items: Vec<RangeItem>,
    /// The transitions of a kind this build does not draw or mix (a pack's, arch D47, until
    /// 8H) whose window meets the range on a drawn or a sounding track, through nested
    /// timelines, once each, in the order met; built-ins are left out. Omitted when empty, so a
    /// range without one keeps its bytes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub transitions: Vec<RangeTransition>,
    /// Each track a folded mask list reads, with the items it holds under the reader (arch
    /// D47); omitted when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mattes: Vec<RangeMatte>,
    /// The most track matte composites one instant of the range makes; omitted when 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub composites: u32,
}

/// A transition in the range that this build does not draw: its id, kind and cut.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RangeTransition {
    pub id: String,
    pub kind: TransitionKindName,
    /// The outgoing item, then the incoming one.
    pub between: [String; 2],
}

/// A caption block in the range without a layout: why, and the font keys concerned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UnmeasuredCaption {
    pub item: String,
    pub reason: UnmeasuredReason,
    pub keys: Vec<String>,
}

/// An item the range reaches, with the assets it reaches itself, sorted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RangeItem {
    pub item: String,
    pub kind: ItemKind,
    pub assets: Vec<String>,
    /// Its enabled mask list entries, in order (arch D47); omitted when none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub masks: Vec<RangeMask>,
    /// A Lottie graphic's raster bound over the range (6E Task 19, [`RangeRaster`]); omitted
    /// for every other kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raster: Option<RangeRaster>,
}

/// What `[from, to)` of `timeline` reaches; `m` measures caption blocks. Errors: `NOT_FOUND`
/// (the timeline), `INVALID_RANGE` (empty, inverted or starting before 0), `NESTED_CYCLE`,
/// `NESTED_TOO_LARGE`, `TIME_OVERFLOW`, and the measurer's refusal of a request.
pub fn references(
    p: &Project,
    timeline: &str,
    from: Rational,
    to: Rational,
    m: Option<&dyn TextMeasurer>,
) -> Result<RangeRefs, CoreError> {
    let tl = timeline_of(p, timeline)?;
    if from.is_negative() || to <= from {
        return Err(invalid_range(timeline, from, to));
    }
    let mut w = Walk {
        project: p,
        m,
        stack: Vec::new(),
        visits: 0,
        index: HashMap::new(),
        mattes: HashMap::new(),
        at: HashMap::new(),
        measured: BTreeSet::new(),
        path: Vec::new(),
        offset: Rational::zero(),
        spans: Vec::new(),
        refs: RangeRefs::default(),
    };
    w.walk(tl, from, to)?;
    w.refs.composites = peak(&w.spans);
    let (plan, found) = sounded(p, timeline, from, to)?;
    w.sounded(&plan);
    w.refs.assets.extend(found.assets);
    for t in found.transitions {
        if !w.refs.transitions.iter().any(|x| x.id == t.id) {
            w.refs.transitions.push(t);
        }
    }
    Ok(w.refs)
}

fn invalid_range(timeline: &str, from: Rational, to: Rational) -> CoreError {
    CoreError::new(
        "INVALID_RANGE",
        format!("the range {from} to {to} of timeline {timeline} is empty or starts before 0"),
    )
    .with_details(json!({ "from": from, "to": to, "timeline": timeline }))
    .with_fix("give a range whose end is after its start, starting at 0 or later")
}

fn too_large(stack: &[&str]) -> CoreError {
    CoreError::new(
        "NESTED_TOO_LARGE",
        format!("the range meets more than {MAX_RANGE_VISITS} items inside nested timelines"),
    )
    .with_details(json!({ "timelines": stack, "max": MAX_RANGE_VISITS }))
    .with_fix("render a shorter range, or nest fewer items")
}

fn value_asset(v: &PlanValue, out: &mut BTreeSet<String>) {
    if let PlanValue::Asset { asset } = v {
        out.insert(asset.clone());
    }
}

/// The local times at which `item`'s effect, slot and generator param values can differ
/// within `[la, lb)`: `la`, and every effect, slot or generator param keyframe strictly
/// inside. Asset values step, so between two of these times each holds.
fn param_times(item: &Item, la: Rational, lb: Rational) -> BTreeSet<Rational> {
    let mut out: BTreeSet<Rational> = item
        .common
        .keyframes
        .iter()
        .filter(|(path, _)| {
            ["effects.", "slots.", "params."]
                .iter()
                .any(|p| path.starts_with(p))
        })
        .flat_map(|(_, kfs)| kfs.iter().map(|k| k.at))
        .filter(|at| la < *at && *at < lb)
        .collect();
    out.insert(la);
    out
}

pub(super) struct Walk<'a> {
    project: &'a Project,
    m: Option<&'a dyn TextMeasurer>,
    /// The timelines being walked, outermost first.
    stack: Vec<&'a str>,
    /// Items met inside nested timelines ([`MAX_RANGE_VISITS`]).
    visits: usize,
    /// Each walked timeline's drawn tracks, indexed once.
    index: HashMap<&'a str, Rc<Vec<TrackIndex<'a>>>>,
    /// Each hidden matte track read, by timeline and track, indexed once.
    pub(super) mattes: HashMap<(&'a str, &'a str), Rc<TrackIndex<'a>>>,
    /// Where each item is in `refs.items`.
    at: HashMap<String, usize>,
    /// The caption items measured so far.
    measured: BTreeSet<String>,
    /// The nested items walked into, outermost first: the timeline instance being walked.
    pub(super) path: Vec<&'a str>,
    /// What an instance's time adds to be the range's timeline time.
    pub(super) offset: Rational,
    /// Each composite made, in the range's timeline time.
    pub(super) spans: Vec<(CompositeKey<'a>, Rational, Rational)>,
    pub(super) refs: RangeRefs,
}

impl<'a> Walk<'a> {
    pub(super) fn tracks(
        &mut self,
        tl: &'a Timeline,
    ) -> Result<Rc<Vec<TrackIndex<'a>>>, CoreError> {
        if let Some(i) = self.index.get(tl.id.as_str()) {
            return Ok(Rc::clone(i));
        }
        let built: Vec<TrackIndex<'a>> = tl
            .tracks
            .iter()
            .filter(|t| t.kind != TrackKind::Audio && !t.mute)
            .map(TrackIndex::new)
            .collect::<Result<_, _>>()?;
        let built = Rc::new(built);
        self.index.insert(&tl.id, Rc::clone(&built));
        Ok(built)
    }

    /// The items of `tl` whose extent meets `[lo, hi)` (`tl`'s own times).
    fn walk(&mut self, tl: &'a Timeline, lo: Rational, hi: Rational) -> Result<(), CoreError> {
        if self.stack.contains(&tl.id.as_str()) || self.stack.len() >= MAX_NESTING {
            return Err(nested_cycle(&self.stack, &tl.id));
        }
        let nested = !self.stack.is_empty();
        self.stack.push(&tl.id);
        let mut reads = Vec::new();
        for index in self.tracks(tl)?.iter() {
            self.track_range(index, tl, lo, hi, nested, true, &mut reads, None)?;
        }
        self.mattes(tl, nested, reads)?;
        self.stack.pop();
        Ok(())
    }

    /// The items of `index`'s track on `tl` whose extent meets `[lo, hi)` (their ids into
    /// `met`); the tracks their enabled track masks read are added to `reads` with the part of
    /// the range the reader is shown over, `live` when the composite is made.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn track_range(
        &mut self,
        index: &TrackIndex<'a>,
        tl: &'a Timeline,
        lo: Rational,
        hi: Rational,
        nested: bool,
        live: bool,
        reads: &mut Vec<Read<'a>>,
        mut met: Option<&mut Vec<&'a str>>,
    ) -> Result<(), CoreError> {
        for i in index.candidates(lo, hi, false) {
            let item = &index.track.items[i];
            let (into, out) = index.roles(i);
            for w in [into, out].into_iter().flatten() {
                self.transition(index, w, lo, hi);
            }
            let (start, end) = extent(item, into, out)?;
            let (a, b) = (start.max(lo), end.min(hi));
            if a >= b {
                continue;
            }
            if nested {
                self.visits += 1;
                if self.visits > MAX_RANGE_VISITS {
                    return Err(too_large(&self.stack));
                }
            }
            if let Some(met) = met.as_deref_mut() {
                met.push(&item.id);
            }
            let (la, lb) = (a.checked_sub(item.start)?, b.checked_sub(item.start)?);
            self.item(item, tl.resolution, la, lb)?;
            // A nested item whose timeline is missing draws no layer, so reads no matte.
            let drawn = match &item.body {
                ItemBody::Nested { timeline, .. } => timeline_of(self.project, timeline).is_ok(),
                _ => true,
            };
            let enabled = item.common.masks.iter().filter(|m| m.enabled && drawn);
            // A list past the fold's limit is left out: its tracks make no composite.
            let live = live && enabled.clone().count() <= MAX_MASKS;
            for m in enabled {
                if let Some(track) = m.source.track() {
                    let (reader, mask) = (item.id.as_str(), m.id.as_str());
                    reads.push(Read {
                        track,
                        a,
                        b,
                        reader,
                        mask,
                        live,
                    });
                }
            }
        }
        Ok(())
    }

    /// `item` shown over its local times `[la, lb)` on a timeline of `resolution`.
    fn item(
        &mut self,
        item: &'a Item,
        resolution: Resolution,
        la: Rational,
        lb: Rational,
    ) -> Result<(), CoreError> {
        let mut assets = BTreeSet::new();
        for local in param_times(item, la, lb) {
            let r = Resolver { item, local };
            for e in r.effects() {
                e.params.values().for_each(|v| value_asset(v, &mut assets));
            }
            if let ItemBody::Graphic { asset, slots, .. } = &item.body {
                let template = self
                    .project
                    .assets
                    .get(asset)
                    .and_then(|a| a.lottie.as_ref());
                let slots = r.slots(slots, template);
                slots.values().for_each(|v| value_asset(v, &mut assets));
            }
            // A generator reads no asset of its own; its asset-typed params (8H), stored or
            // keyframed, are inputs.
            if let ItemBody::Generator { params, .. } = &item.body {
                let params = r.generator_params(params);
                params.values().for_each(|v| value_asset(v, &mut assets));
            }
        }
        if let Some(mask) = &item.common.mask
            && self.project.assets.contains_key(&mask.matte)
        {
            assets.insert(mask.matte.clone());
        }
        // An enabled mask list entry's matte (arch D47); a track matte's items are the matte
        // track's own, walked with it (`track_range`).
        let mut masks = Vec::new();
        for m in item.common.masks.iter().filter(|m| m.enabled) {
            let (mut matte, track) = (None, m.source.track().map(str::to_string));
            if let crate::model::MaskSource::Matte { matte: id } = &m.source {
                assets.insert(id.clone());
                matte = Some(id.clone());
            }
            let mask = m.id.clone();
            masks.push(RangeMask { mask, matte, track });
        }
        match &item.body {
            ItemBody::Clip { asset, .. }
            | ItemBody::Image { asset }
            | ItemBody::Graphic { asset, .. } => {
                assets.insert(asset.clone());
            }
            ItemBody::Caption { .. }
            | ItemBody::Adjustment {}
            | ItemBody::Nested { .. }
            | ItemBody::Generator { .. } => {}
        }
        let row = self.record(&item.id, kind_of(&item.body), assets);
        if self.refs.items[row].masks.is_empty() {
            self.refs.items[row].masks = masks;
        }
        // A graphic's raster bound, the largest over its visits (6E Task 19).
        if let ItemBody::Graphic { .. } = &item.body {
            let scale = scale_units(scale_bound(item, la, lb));
            let row = &mut self.refs.items[row];
            let (was, nested) = row.raster.map_or((0, false), |r| (r.scale, r.nested));
            row.raster = Some(RangeRaster {
                scale: scale.max(was),
                fit: item.common.fit,
                resolution,
                nested: nested || !self.path.is_empty(),
            });
        }
        match &item.body {
            ItemBody::Caption { block } => self.caption(item, block, resolution),
            ItemBody::Nested {
                timeline,
                source_in,
            } => match timeline_of(self.project, timeline) {
                Ok(tl) => {
                    // The nested instance's times are the outer ones minus the item's start,
                    // plus its source in.
                    let outer = self.offset;
                    self.offset = outer.checked_add(item.start)?.checked_sub(*source_in)?;
                    self.path.push(&item.id);
                    let walked =
                        self.walk(tl, source_in.checked_add(la)?, source_in.checked_add(lb)?);
                    self.path.pop();
                    self.offset = outer;
                    walked
                }
                Err(_) => Ok(()),
            },
            _ => Ok(()),
        }
    }

    /// A caption block's faces, and its measurement once.
    fn caption(
        &mut self,
        item: &Item,
        block: &CaptionBlock,
        resolution: Resolution,
    ) -> Result<(), CoreError> {
        if !self.measured.insert(item.id.clone()) {
            return Ok(());
        }
        let p = self.project;
        if let Ok(req) = caption_request(p, block, item.duration, resolution) {
            let fonts = req.faces.into_iter().map(|f| f.sha256);
            self.refs.fonts.extend(fonts);
        }
        let why = match self.m {
            Some(m) => measure_caption(p, block, item.duration, resolution, m)?.err(),
            None => Some(Unmeasured {
                reason: UnmeasuredReason::NoMeasurer,
                keys: Vec::new(),
            }),
        };
        if let Some(Unmeasured { reason, keys }) = why {
            self.refs.unmeasured.push(UnmeasuredCaption {
                item: item.id.clone(),
                reason,
                keys,
            });
        }
        Ok(())
    }

    /// What the range sounds: each audio item's source and asset-valued effect values, and the
    /// nested items it sounds through.
    fn sounded(&mut self, plan: &AudioPlan) {
        for a in &plan.items {
            for via in &a.via {
                self.record(via, ItemKind::Nested, BTreeSet::new());
            }
            let mut assets = BTreeSet::from([a.asset.clone()]);
            for e in &a.effects {
                e.values.values().for_each(|v| value_asset(v, &mut assets));
            }
            self.record(&a.item, ItemKind::Clip, assets);
        }
    }

    /// A transition window of `index`'s track that meets `[lo, hi)`: the assets its params
    /// name are the range's, and it is listed once when this build does not draw its kind.
    fn transition(&mut self, index: &TrackIndex<'a>, w: &Window, lo: Rational, hi: Rational) {
        if w.end <= lo || hi <= w.start {
            return;
        }
        let assets = w.params.values().filter_map(ParamValue::asset);
        self.refs.assets.extend(assets.map(str::to_string));
        let listed = self.refs.transitions.iter().any(|t| t.id == w.id);
        if w.kind.builtin().is_some() || listed {
            return;
        }
        let items = &index.track.items;
        self.refs.transitions.push(RangeTransition {
            id: w.id.clone(),
            kind: w.kind.clone(),
            between: [items[w.out].id.clone(), items[w.into].id.clone()],
        });
    }

    /// `id` reaches `assets`: added to the range's, and to the item's row (made on first sight,
    /// its index answered).
    fn record(&mut self, id: &str, kind: ItemKind, assets: BTreeSet<String>) -> usize {
        let row = match self.at.get(id) {
            Some(&row) => row,
            None => {
                self.at.insert(id.to_string(), self.refs.items.len());
                self.refs.items.push(RangeItem {
                    item: id.to_string(),
                    kind,
                    assets: Vec::new(),
                    masks: Vec::new(),
                    raster: None,
                });
                self.refs.items.len() - 1
            }
        };
        let at = row;
        let row = &mut self.refs.items[row];
        let mut merged: BTreeSet<String> = row.assets.drain(..).collect();
        merged.extend(assets.iter().cloned());
        row.assets = merged.into_iter().collect();
        self.refs.assets.extend(assets);
        at
    }
}
