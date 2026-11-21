//! Caption layers' bitmaps for `media.look` (6D Task 20, plan Decisions 18 and 19): the plan's
//! caption is shaped again by the worker's measurer from the same request eval measured
//! (`fin_core::captions::caption_request` over the job's snapshot, at the layer's timeline
//! resolution), drawn by `fin_captions::raster_with` and cached in [`State`]'s
//! `fin_captions::RasterCache` (its budget counts bitmaps, keys and bookkeeping).
//!
//! **The picture** is the block raster placed at its origin in frame px: a
//! [`fin_compositor::PartPicture`] whose base box is the frame itself (its display size the
//! layer's timeline resolution), so the caption's transform moves it about the frame centre and
//! its crop cuts the frame. Its word quads ([`quad`]) are the raster's `WordQuad`s, each placed
//! at its word's scale ([`fin_captions::WordQuad::placed`]); a layer the compositor may draw
//! quads for ([`caption_quads`]) gets them, any other has its scaled words drawn into the block.
//! A block that draws nothing (every word faded out or in a quad) is one transparent texel.
//!
//! **Scale.** The raster is drawn at `out / frame` output px per frame px (the larger axis),
//! times the layer's own scale when it enlarges (the largest axis, rounded up to the raster
//! ladder's `1.1ⁿ` step, so a zoom reuses a few rasters), at most `fin_captions::MAX_SCALE`.
//!
//! **Issues.** An unmeasured caption (no layout in the plan, or fonts this worker cannot shape
//! with) is the layer's skip `CAPTIONS_UNMEASURED {reason, keys, items}` (fix: `fin fonts
//! fetch`); `PLAN_MISMATCH` from the raster (the worker's shaping differs from the plan's
//! layout) is not a skip: it is kept as the frame's fatal error ([`State::take_fatal`]) and
//! fails the look (`look.rs` adds `at`). Other raster errors (`MEDIA_LIMIT`, `INVALID_RANGE`)
//! are the layer's skip.

use std::sync::Arc;

use fin_captions::{CACHE_BYTES, CaptionRaster, MAX_SCALE, RasterCache, Scaled, Shaped};
use fin_compositor::{
    LayerIssue, PartPicture, Picture, RectF64, RgbaColour, RgbaPicture, caption_quads,
};
use fin_core::eval::{CaptionPlan, Layer};
use fin_core::{CaptionBlock, CoreError, ItemBody, Project, Rational};
use fin_media::Size;
use serde_json::{Value, json};

use super::pictures::Ctx;

/// One transparent texel: the picture of a block that draws nothing.
static CLEAR: [u8; 4] = [0; 4];

/// The caption layer drawn last: its quads are asked after its picture.
struct Last {
    item: String,
    raster: Arc<CaptionRaster>,
    /// Each word's scale, as the plan gives it (a quad is shown at its word's).
    scales: Vec<f64>,
    /// The frame (the base box's display size).
    frame: Size,
}

/// What this source keeps between frames and jobs: the bitmaps, the layer drawn last, and a
/// `PLAN_MISMATCH` met in the frame.
pub(crate) struct State {
    cache: RasterCache,
    last: Option<Last>,
    fatal: Option<CoreError>,
}

impl Default for State {
    fn default() -> State {
        State {
            cache: RasterCache::new(CACHE_BYTES),
            last: None,
            fatal: None,
        }
    }
}

impl State {
    /// The `PLAN_MISMATCH` a caption of the frame met, if any (taken: the next frame starts
    /// clean).
    pub(crate) fn take_fatal(&mut self) -> Option<CoreError> {
        self.last = None;
        self.fatal.take()
    }
}

fn issue(code: &str, details: Value) -> LayerIssue {
    LayerIssue {
        code: code.into(),
        details,
    }
}

/// `CAPTIONS_UNMEASURED {reason, keys, items}` for layer `l`.
fn unmeasured(l: &Layer, reason: Value, keys: Value) -> LayerIssue {
    issue(
        "CAPTIONS_UNMEASURED",
        json!({
            "reason": reason,
            "keys": keys,
            "items": [l.item],
        }),
    )
}

/// The project's pin keys of the font files `missing` (SHA-256s), or the SHA-256s when no
/// pin names them (as eval reports them).
fn pin_keys(project: &Project, missing: &[String]) -> Vec<String> {
    let keys: Vec<String> = project
        .fonts
        .pins
        .iter()
        .filter(|(_, p)| missing.contains(&p.sha256))
        .map(|(k, _)| k.clone())
        .collect();
    if keys.is_empty() {
        missing.to_vec()
    } else {
        keys
    }
}

/// The output px per frame px a caption layer's raster is drawn at (see the module docs).
fn raster_scale(ctx: &Ctx<'_>, l: &Layer) -> f64 {
    let (fw, fh) = (
        f64::from(ctx.frame.width.max(1)),
        f64::from(ctx.frame.height.max(1)),
    );
    let base = (f64::from(ctx.out.width) / fw).max(f64::from(ctx.out.height) / fh);
    let own = l.transform.scale[0].abs().max(l.transform.scale[1].abs());
    let mut step = 1.0;
    // The ladder's steps by repeated products (exact and the same everywhere), bounded.
    while step < own && base * step < MAX_SCALE {
        step *= 1.1;
    }
    (base * step).min(MAX_SCALE)
}

/// The item's caption block and duration, from the job's snapshot.
fn block<'p>(project: &'p Project, item: &str) -> Option<(&'p CaptionBlock, Rational)> {
    let i = project
        .timelines
        .iter()
        .flat_map(|t| &t.tracks)
        .flat_map(|t| &t.items)
        .find(|i| i.id == item)?;
    match &i.body {
        ItemBody::Caption { block } => Some((block, i.duration)),
        _ => None,
    }
}

/// The block raster of `l` and the scale it is drawn at, or the layer's issue.
fn draw(
    state: &mut State,
    ctx: &Ctx<'_>,
    l: &Layer,
    caption: &CaptionPlan,
) -> Result<(Arc<CaptionRaster>, f64), LayerIssue> {
    if caption.layout.is_none() {
        let (reason, keys) = caption
            .unmeasured
            .as_ref()
            .map_or((json!(null), json!([])), |u| {
                (json!(u.reason), json!(u.keys))
            });
        return Err(unmeasured(l, reason, keys));
    }
    let Some((block, duration)) = block(ctx.project, &l.item) else {
        return Err(issue("LAYER_UNAVAILABLE", json!({ "reason": "noSource" })));
    };
    let req = fin_core::captions::caption_request(ctx.project, block, duration, ctx.frame)
        .map_err(|u| unmeasured(l, json!(u.reason), json!(u.keys)))?;
    let shaped = match ctx.fonts.measurer().shape(&req) {
        Ok(Shaped::Text(t)) => test_glyphs(t),
        Ok(Shaped::Unavailable { missing }) => {
            let keys = pin_keys(ctx.project, &missing);
            return Err(unmeasured(l, json!("fontMissing"), json!(keys)));
        }
        Err(e) => return Err(issue(&e.code, e.details)),
    };
    let scale = raster_scale(ctx, l);
    let mode = if caption_quads(l) {
        Scaled::Quads
    } else {
        Scaled::Inline
    };
    match state
        .cache
        .get_with(caption, &shaped, ctx.fonts.bytes(), scale, mode)
    {
        Ok(r) => Ok((r, scale)),
        Err(e) if e.code == "PLAN_MISMATCH" => {
            let i = issue(&e.code, e.details.clone());
            state.fatal.get_or_insert(e);
            Err(i)
        }
        Err(e) if e.code == "CAPTIONS_UNMEASURED" => {
            let keys = e.details["keys"].clone();
            Err(unmeasured(l, e.details["reason"].clone(), keys))
        }
        Err(e) => Err(issue(&e.code, e.details)),
    }
}

/// Test builds only: `FIN_TEST_CAPTION_GLYPHS_SHIFT=1` moves every shaped word box 1/64 px
/// right after shaping, as a shaper that disagrees with the one the plan was measured by would
/// (the plan, measured before, keeps its hash), so the raster's own `PLAN_MISMATCH {reason:
/// glyphs, word}` is reached.
#[cfg(feature = "test-hooks")]
fn test_glyphs(mut t: fin_captions::ShapedText) -> fin_captions::ShapedText {
    if std::env::var("FIN_TEST_CAPTION_GLYPHS_SHIFT").is_ok_and(|v| v == "1") {
        for w in &mut t.words {
            w.word_box.x += 1;
        }
    }
    t
}

#[cfg(not(feature = "test-hooks"))]
fn test_glyphs(t: fin_captions::ShapedText) -> fin_captions::ShapedText {
    t
}

fn part(size: Size, data: &[u8], frame: Size, rect: [f64; 4]) -> Picture<'_> {
    let [x, y, width, height] = rect;
    Picture::Part(PartPicture {
        raster: RgbaPicture {
            size,
            data,
            colour: RgbaColour::Rec709Encoded,
            display: frame,
        },
        rect: RectF64 {
            x,
            y,
            width,
            height,
        },
    })
}

/// Caption layer `l`'s picture: its block at its origin in a base box that is the frame.
pub(super) fn picture<'a>(
    state: &'a mut State,
    ctx: &Ctx<'_>,
    l: &Layer,
) -> Result<Picture<'a>, LayerIssue> {
    state.last = None;
    let Some(caption) = l.caption.as_ref() else {
        return Err(issue("LAYER_UNAVAILABLE", json!({ "reason": "noSource" })));
    };
    let (raster, scale) = draw(state, ctx, l, caption)?;
    let frame = Size::new(ctx.frame.width, ctx.frame.height);
    let last = state.last.insert(Last {
        item: l.item.clone(),
        raster,
        scales: caption.words.iter().map(|w| w.scale).collect(),
        frame,
    });
    let r = &last.raster;
    let [ox, oy] = r.origin;
    if r.size.width == 0 || r.size.height == 0 {
        let one = 1.0 / scale;
        return Ok(part(Size::new(1, 1), &CLEAR, frame, [ox, oy, one, one]));
    }
    let size = Size::new(r.size.width, r.size.height);
    let rect = [
        ox,
        oy,
        f64::from(r.size.width) / scale,
        f64::from(r.size.height) / scale,
    ];
    Ok(part(size, &r.rgba8, frame, rect))
}

/// The `index`-th word quad of caption layer `l`, whose picture was asked last.
pub(super) fn quad<'a>(state: &'a State, l: &Layer, index: usize) -> Option<Picture<'a>> {
    let last = state.last.as_ref().filter(|s| s.item == l.item)?;
    let q = last.raster.quads.get(index)?;
    let scale = last.scales.get(q.word).copied().unwrap_or(1.0);
    let size = Size::new(q.size.width, q.size.height);
    Some(part(size, &q.rgba8, last.frame, q.placed(scale)))
}
