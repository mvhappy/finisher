//! Source pixels for a layer, and the layer walk both compositors share.

use fin_core::eval::{FramePlan, ItemKind, Layer};
use fin_core::{Rational, Resolution};
use fin_media::{ColourTags, HdrInfo, PixelFormat, Rotation, Size};
use serde_json::{Value, json};

use crate::adjust::{self, Adjustment};
use crate::output::Skipped;
use crate::picture::{Picture, PictureProvider, picture_readable};
use crate::placement::{axis_scale, never_placed, place};
use crate::stages::{ChainIssue, Part, Resources, StageChain, StageContext};
use crate::transition::{Close, Onto, schedule};

/// A decoded source picture as a compositor reads it: coded orientation, planes with strides
/// (in bytes).
///
/// - `I420` (dav1d): `planes` are Y, U and V, one byte per sample.
/// - `Nv12` (platform decoders): `planes[0]` is Y, `planes[1]` interleaved UV (U then V, one
///   byte each, so a row holds 2 × chroma width bytes); `planes[2]` is unused (empty, stride 0).
/// - `P010` (platform decoders): as `Nv12` in little-endian 16-bit words, the 10-bit value in
///   the high bits (`word >> 6`).
///
/// Strides are whole texels: a UV pair for interleaved chroma, a word for P010.
#[derive(Debug, Clone, Copy)]
pub struct SourceFrame<'a> {
    /// `I420`, `Nv12` or `P010`.
    pub format: PixelFormat,
    pub size: Size,
    pub planes: [&'a [u8]; 3],
    pub strides: [usize; 3],
    /// Resolved tags (the untagged rule applied).
    pub colour: ColourTags,
    /// The source's HDR metadata (`clli`, `mdcv`): a PQ source's peak for the tone mapping
    /// (spec §10.1); `None` for SDR and for HDR without it (1,000 nits).
    pub hdr: Option<HdrInfo>,
    pub rotation: Rotation,
    pub pixel_aspect: Rational,
    /// The size the base box is fitted from when it is not this picture's own
    /// (`display_size(size, rotation, pixel_aspect)`): a proxy's original's display size, so
    /// a layer lands where it does from the original under every `fit` (`none` included).
    /// Sampling (the mip level, texel lookups) still follows `size`.
    pub display: Option<Size>,
}

/// Why a layer has no source picture (`CODEC_UNAVAILABLE`, `ORIGINALS_MISSING`, …).
#[derive(Debug, Clone, PartialEq)]
pub struct LayerIssue {
    pub code: String,
    pub details: Value,
}

/// Gives each clip layer its source picture at the layer's source time (the nearest frame).
/// 6A's provider: every `SourceProvider` is a [`PictureProvider`](crate::PictureProvider).
pub trait SourceProvider {
    fn frame(&mut self, layer: &Layer) -> Result<SourceFrame<'_>, LayerIssue>;
}

/// Whether a compositor can read `src`: 4:2:0 as `I420`, `Nv12` or `P010` (see
/// [`SourceFrame`]), a non-empty picture, planes as long as their strides and rows say, strides
/// whole texels (an NV12 or P010 UV pair, a P010 word: the GPU copies texel rows). Otherwise the details of `UNSUPPORTED_PIXEL_FORMAT`.
pub(crate) fn readable(src: &SourceFrame) -> Result<(), Value> {
    let (w, h) = (src.size.width as usize, src.size.height as usize);
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    // A plane `k` of `ph` rows of `pw` bytes, its stride a multiple of `unit` bytes.
    let fits = |k: usize, pw: usize, ph: usize, unit: usize| {
        src.strides[k] >= pw
            && src.strides[k].is_multiple_of(unit)
            && ph
                .checked_mul(src.strides[k])
                .is_some_and(|n| src.planes[k].len() >= n)
    };
    let ok = match src.format {
        PixelFormat::I420 => fits(0, w, h, 1) && fits(1, cw, ch, 1) && fits(2, cw, ch, 1),
        PixelFormat::Nv12 => fits(0, w, h, 1) && fits(1, 2 * cw, ch, 2),
        PixelFormat::P010 => fits(0, 2 * w, h, 2) && fits(1, 4 * cw, ch, 4),
        _ => {
            return Err(json!({
                "format": src.format,
                "reason": "the compositor reads 4:2:0 as I420, NV12 or P010"
            }));
        }
    };
    if w == 0 || h == 0 || !ok {
        return Err(
            json!({ "format": src.format, "reason": "the planes are smaller than the picture" }),
        );
    }
    if src.display.is_some_and(|d| d.width == 0 || d.height == 0) {
        return Err(json!({ "format": src.format, "reason": "the display size is empty" }));
    }
    Ok(())
}

fn skipped(l: &Layer, code: &str, details: Value) -> Skipped {
    Skipped {
        item: l.item.clone(),
        kind: l.kind,
        code: code.to_string(),
        details,
        drawn: false,
    }
}

/// The skip of a part of a drawn layer its chain left out, `drawn: true` (the layer is in the
/// frame, without the part): `notYet` as 6A reported it (`{reason: notYet}` and the effect's
/// id and kind, or the mask's matte), any other issue with its own details and the part named.
fn part_skipped(l: &Layer, c: ChainIssue) -> Skipped {
    let not_yet = c.issue.code == "LAYER_UNAVAILABLE" && c.issue.details["reason"] == "notYet";
    let mut details = if not_yet {
        json!({ "reason": "notYet" })
    } else {
        c.issue.details
    };
    if !details.is_object() {
        details = json!({ "value": details });
    }
    match c.part {
        Part::Effect { id, kind } => {
            details["effect"] = json!(id);
            details["effectKind"] = json!(kind);
        }
        Part::Mask { matte } => details["mask"] = json!(matte),
    }
    Skipped {
        drawn: true,
        ..skipped(l, &c.issue.code, details)
    }
}

/// What `l`'s stages are built for: its picture's processed level and size and the axis
/// scale (6D Decision 5); level 0 at the picture's size when the layer has no stage to build
/// (no effect, no mask: not placed twice). `None` when a layer with stages lands nowhere: it
/// is not drawn, so it has no chain and no part of it is reported.
fn context(l: &Layer, pic: &Picture, frame: Resolution, out: Size) -> Option<StageContext> {
    let coded = pic.size();
    if l.effects.is_empty() && l.mask.is_none() {
        return Some(StageContext {
            level: 0,
            processed: coded,
            axis_scale: [1.0, 1.0],
            input_level: 0,
        });
    }
    let p = place(l, coded, pic.display(), pic.rotation(), frame, out)?;
    let (level, processed) = StageChain::processed_size(coded, p.level);
    Some(StageContext {
        level,
        processed,
        axis_scale: axis_scale(&p, processed),
        input_level: 0,
    })
}

/// What the walk hands a compositor to draw, bottom layer first.
pub(crate) enum Draw<'a, 'p> {
    /// A clip or image layer with a readable picture and its stage chain, onto the
    /// accumulations [`Onto`] names.
    Layer(&'a Layer, &'a Picture<'p>, &'a StageChain, Onto),
    /// An adjustment layer's effects on the accumulation so far (6D Decision 10).
    Adjust(&'a Adjustment, Onto),
    /// A transition opens: a second accumulation starts as a copy of the frame's (`below`,
    /// [`crate::transition`]).
    Open,
    /// It closes: the frame's accumulation (the lower side's composite) mixed with the second
    /// (the upper side's), which is dropped.
    Close(Close),
}

/// The layer walk both compositors share (spec §2.7): bottom layer first, `draw` is called for
/// each clip and image layer with a readable picture and its stage chain (effects, then the
/// mask, 6D Decision 5), and for each adjustment layer that changes something
/// ([`adjust::build`], built for the accumulation's frame and size: inside a group, the
/// group's); everything left out is returned in order. Transitions follow
/// [`crate::transition::schedule`]: `Open` before a transition's lower layer, `Close` after its
/// upper one (whether or not either is drawn), each layer onto the accumulations its step
/// names, and a side whose weight is 0 not drawn (its picture is still fetched and its skips
/// reported). Layers this build cannot draw (other kinds, nested `children`) are
/// `LAYER_UNAVAILABLE` (`reason: notYet`); a layer without a source is `noSource`; the
/// provider's issues keep their codes; unreadable pictures are `UNSUPPORTED_PIXEL_FORMAT`. A
/// layer that is not drawn gets exactly one skip, `drawn` false; the effects and mask the
/// chain of a drawn layer leaves out (kinds whose stage has not landed: `notYet` with the
/// effect's kind) are each reported with `drawn: true`. A layer that lands nowhere (its
/// placement is `None`) is not drawn and has no skip at all: it is not in the frame, and its
/// LUTs and matte are not fetched when that is known before its picture (a provider's issue
/// with its picture is still its one skip).
pub(crate) fn walk<E>(
    plan: &FramePlan,
    src: &mut dyn PictureProvider,
    out: Size,
    mut draw: impl FnMut(Draw<'_, '_>) -> Result<(), E>,
) -> Result<Vec<Skipped>, E> {
    let mut skips = Vec::new();
    for (l, step) in plan.layers.iter().zip(schedule(&plan.layers)) {
        if step.open {
            draw(Draw::Open)?;
        }
        'layer: {
            if l.kind == ItemKind::Adjustment {
                let res = Resources::fetch(l, src);
                let (adjustment, issues) = adjust::build(l, plan.resolution, out, &res);
                // Drawn (if invisibly): its parts left out are reported.
                skips.extend(issues.into_iter().map(|c| part_skipped(l, c)));
                if let (Some(a), Some(onto)) = (adjustment, step.onto) {
                    draw(Draw::Adjust(&a, onto))?;
                }
                break 'layer;
            }
            let drawable = matches!(l.kind, ItemKind::Clip | ItemKind::Image);
            if !drawable || l.children.is_some() {
                skips.push(skipped(
                    l,
                    "LAYER_UNAVAILABLE",
                    json!({ "reason": "notYet" }),
                ));
                break 'layer;
            }
            if l.source.is_none() {
                skips.push(skipped(
                    l,
                    "LAYER_UNAVAILABLE",
                    json!({ "reason": "noSource" }),
                ));
                break 'layer;
            }
            // Before the picture, which holds the provider; none for a layer that lands
            // nowhere (its picture's issues are still reported).
            let res = if never_placed(l) {
                Resources::default()
            } else {
                Resources::fetch(l, src)
            };
            let pic = match src.picture(l) {
                Ok(pic) => pic,
                Err(issue) => {
                    skips.push(skipped(l, &issue.code, issue.details));
                    break 'layer;
                }
            };
            if let Err(details) = picture_readable(&pic) {
                skips.push(skipped(l, "UNSUPPORTED_PIXEL_FORMAT", details));
                break 'layer;
            }
            let Some(context) = context(l, &pic, plan.resolution, out) else {
                break 'layer;
            };
            let (chain, issues) = StageChain::build(l, context, &res);
            // Only a drawn layer reports what of it is left out.
            skips.extend(issues.into_iter().map(|c| part_skipped(l, c)));
            if let Some(onto) = step.onto {
                draw(Draw::Layer(l, &pic, &chain, onto))?;
            }
        }
        if let Some(c) = step.close {
            draw(Draw::Close(c))?;
        }
    }
    Ok(skips)
}
