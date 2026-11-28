//! The size class each Lottie template of an export is checked at before the job is submitted
//! (6E Task 19; spec §11.1, #238): the class of the largest raster any of its layers can be
//! drawn at in this export, so the preflight's `checkSized` covers what the worker will draw.
//!
//! For a graphic item on timeline `T` the render facts carry `fit × S` ([`TemplateBound`]:
//! the base box's scale of the template's composition size in `T`'s frame, times the supremum
//! of its larger `|scale|` over the range, `eval::range_raster`) and `T`'s resolution. Here the
//! export's output is applied: `out` is the picture the compositor renders (the template's
//! frame fit around the timeline, `fit::fit_inside`); `T`'s target is `out` for the root
//! timeline, else (the bound's `nested`) the group target a nested timeline is drawn into
//! (`layer_box::target_size(T, root, out)`: **a nested group's own transform does not scale
//! it**, as the compositor draws it); `g = max(target.w / T.w, target.h / T.h)`
//! (`layer_box::out_scale`), the raster `raster::template_raster_size(intrinsic, fit × S × g)`
//! (the worker's and the browser's, `fin_graphics::lottie::plan::raster_size`),
//! its class `jobs::template_size_class`. The largest class over a template's items is its
//! check.
//!
//! **Residual:** the bound is a supremum over each keyframe segment that meets the range, not
//! over the frames drawn, so a peak between two frames, exactly at a class boundary, can ask
//! for one class more than any frame needs.

use std::collections::BTreeMap;

use fin_core::Resolution;
use fin_core::eval::range_raster::SCALE_UNIT;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::export::FormatTemplate;
use crate::export::facts::RenderFacts;
use crate::export::fit;
use crate::info::Size;
use crate::jobs::{TEMPLATE_CHECK_SIDE, template_size_class};
use crate::layer_box::{out_scale, target_size};
use crate::raster::template_raster_size;

/// A graphic item's raster bound in the render facts (see the module docs).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TemplateBound {
    pub item: String,
    /// The template asset.
    pub asset: String,
    /// The template's composition size (its `LottieInfo`; whole pixels, as the worker reads it).
    pub width: u32,
    pub height: u32,
    /// `fit × S` in `SCALE_UNIT`s (millionths), rounded up.
    pub scale: u64,
    /// The resolution of the timeline the item is on.
    pub resolution: Resolution,
    /// The item is on a nested timeline (its frame is a group target); omitted when false.
    #[serde(default, skip_serializing_if = "is_false")]
    pub nested: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// The size an item's frame is drawn at in an export rendered at `out` of a root timeline of
/// `root` resolution: `out` for the root timeline's items, the group target
/// (`layer_box::target_size`) for a nested timeline's, whatever its resolution (a nested timeline
/// of the root's resolution is still drawn at `⌈nested × out.w / root.w⌉`).
pub fn frame_target(b: &TemplateBound, root: Resolution, out: Size) -> Size {
    if b.nested {
        target_size(b.resolution, root, out)
    } else {
        out
    }
}

/// The class one template is checked at for an export: above the base check's side only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TemplateSide {
    pub asset: String,
    /// Its items in the range, in id order.
    pub items: Vec<String>,
    /// The size class ([`template_size_class`]).
    pub side: u32,
}

/// The size class of each template asset in `render` for an export to `template` (module
/// docs), in asset order; a template whose largest class is the base check's
/// ([`TEMPLATE_CHECK_SIDE`]) is listed too, with that side.
pub fn template_sides(render: &RenderFacts, template: &FormatTemplate) -> Vec<TemplateSide> {
    let root = render.resolution;
    let timeline = Size::new(root.width, root.height);
    let out = match fit::output_size(template, timeline) {
        Ok(frame) => fit::fit_inside(timeline, frame).picture(),
        // A template the preflight refuses anyway: the timeline's own size.
        Err(_) => timeline,
    };
    let mut by: BTreeMap<&str, TemplateSide> = BTreeMap::new();
    for b in &render.templates {
        let target = frame_target(b, root, out);
        let effective = b.scale as f64 / SCALE_UNIT as f64 * out_scale(b.resolution, target);
        let raster = template_raster_size(Size::new(b.width, b.height), effective);
        let side = template_size_class(raster);
        let e = by.entry(&b.asset).or_insert_with(|| TemplateSide {
            asset: b.asset.clone(),
            items: Vec::new(),
            side: TEMPLATE_CHECK_SIDE,
        });
        e.side = e.side.max(side);
        if !e.items.contains(&b.item) {
            e.items.push(b.item.clone());
            e.items.sort();
        }
    }
    by.into_values().collect()
}
