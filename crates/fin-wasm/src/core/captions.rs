//! Caption layers in the browser compositor (6F Decision 16, #860): the plan's measured captions
//! drawn by `fin-captions` in the render worker, from the fonts it fetched and the request each
//! caption was measured with, exactly as `fin-workers`' `media/captions_src.rs` draws them for
//! `media.look`.
//!
//! - **The request** ([`requests`]): a raster needs the glyphs of the very request eval measured
//!   (`fin_core::captions::caption_request` over the drawn project, at the layer's timeline
//!   resolution: inside a nested group its timeline's, in a track matte its instance's, as the
//!   compositor walks them). The session holds the project on the main
//!   thread, the compositor runs in the render worker, so the session answers each frame's
//!   requests by item (`Session.captionRequestsJson(planJson)`) and the compositor takes them
//!   (`Compositor.setCaptions(json)`) before it draws that plan.
//! - **The picture** ([`Captions::picture`]): the block raster placed at its origin in frame px, a
//!   [`PartPicture`] whose base box is the frame (its display size the layer's timeline
//!   resolution), and its word quads ([`Captions::quad`]) at their words' scales; a layer the
//!   compositor may draw quads for ([`caption_quads`]) gets them, any other has its scaled words
//!   drawn into the block. A block that draws nothing is one transparent texel
//!   ([`CaptionRaster::shown`], the look worker's placement).
//! - **Scale** ([`raster_scale`], the look worker's rule: `fin_captions::raster_scale`): `out /
//!   frame` output px per frame px (the larger axis), times the layer's own scale when it
//!   enlarges (rounded up to the raster ladder's `1.1ⁿ` step), at most `MAX_SCALE`.
//! - **The cache**: a [`RasterCache`] of [`CACHE_BYTES`] (bitmaps, keys and bookkeeping counted),
//!   its rasters within [`MAX_RASTER_PIXELS`], half the look worker's: wasm memory never shrinks
//!   and a failed allocation aborts the worker, so a larger block is refused before anything is
//!   drawn (`MEDIA_LIMIT {limit: captionRaster}`, the layer's skip).
//! - **Issues.** A caption without a layout, or whose faces the worker's fonts lack, is
//!   `CAPTIONS_UNMEASURED {reason, keys, items}` (`keys` the files' SHA-256s here: the worker has
//!   no project to name their pins by); a caption whose request was not given is `LAYER_UNAVAILABLE
//!   {reason: notYet}` (the compositor's answer before this module); other raster errors keep
//!   their codes. `PLAN_MISMATCH` (the worker's shaping differs from the plan's layout) fails a
//!   look natively; here it is the layer's skip, so the player keeps playing and reports it.

use std::collections::BTreeMap;
use std::sync::Arc;

use fin_captions::{CaptionRaster, RasterCache, Scaled, Shaped};
use fin_compositor::{
    LayerIssue, PartPicture, Picture, RectF64, RgbaColour, RgbaPicture, caption_quads,
};
use fin_core::eval::{CaptionPlan, FramePlan, ItemKind, Layer};
use fin_core::layout::TextRequest;
use fin_core::{CoreError, ItemBody, Project, Resolution};
use fin_media::Size;
use fin_text::FontBytes;
use serde_json::{Value, json};

use crate::core::caption_limits as limits;
use crate::core::fonts::FetchedFonts;

/// The render worker's caption bitmaps: 32 MiB, half the look worker's (`fin_captions::
/// CACHE_BYTES`), since its heap also holds the frames and pictures of playback (a 1080p block
/// with a box is about 0.5 MiB, so a minute of captions stays warm).
pub const CACHE_BYTES: usize = 32 * 1024 * 1024;

/// The largest caption raster (the block and its quads together) drawn here, in pixels: 4 Mi px
/// (a full-width two-line block on a 4K output, 3840 × 1092), half the look worker's
/// `fin_captions::MAX_RASTER_PIXELS`. A raster then peaks at `20 B × 4 Mi + 16 MiB` = 96 MiB,
/// plus at most 64 MiB while one `COLR` glyph is painted (`fin_captions`' limits).
pub const MAX_RASTER_PIXELS: u64 = 4 * 1024 * 1024;

/// The request each measured caption layer of `plan` was measured with, by item: over
/// `project` (the session's drawn state the plan was evaluated from), at the layer's timeline
/// resolution. Every layer the compositor may draw is visited: the frame's, each nested group's
/// children (at its timeline's resolution) and each instance's track mattes (`FramePlan.mattes`,
/// `NestedPlan.mattes`, at the instance's). A caption without a layout has none (it is not
/// drawn).
pub fn requests(project: &Project, plan: &FramePlan) -> BTreeMap<String, TextRequest> {
    let mut out = BTreeMap::new();
    instance(
        project,
        &plan.layers,
        &plan.mattes,
        plan.resolution,
        &mut out,
    );
    out
}

/// One timeline instance's layers and track mattes, in its frame of `frame`.
fn instance(
    project: &Project,
    layers: &[Layer],
    mattes: &BTreeMap<String, Vec<Layer>>,
    frame: Resolution,
    out: &mut BTreeMap<String, TextRequest>,
) {
    for l in std::iter::once(layers)
        .chain(mattes.values().map(Vec::as_slice))
        .flatten()
    {
        if let (Some(nested), Some(children)) = (&l.nested, &l.children) {
            instance(project, children, &nested.mattes, nested.resolution, out);
        }
        let measured = l.caption.as_ref().is_some_and(|c| c.layout.is_some());
        if l.kind != ItemKind::Caption || !measured || out.contains_key(&l.item) {
            continue;
        }
        let Some((block, duration)) = project
            .timelines
            .iter()
            .flat_map(|t| &t.tracks)
            .flat_map(|t| &t.items)
            .find(|i| i.id == l.item)
            .and_then(|i| match &i.body {
                ItemBody::Caption { block } => Some((block, i.duration)),
                _ => None,
            })
        else {
            continue;
        };
        if let Ok(req) = fin_core::captions::caption_request(project, block, duration, frame) {
            out.insert(l.item.clone(), req);
        }
    }
}

/// `requests` as `Session.captionRequestsJson` answers them, read back: a JSON object of
/// `TextRequest`s by item (`INVALID_FORMAT {what: captionRequests, reason}` otherwise).
pub fn parse_requests(json: &str) -> Result<BTreeMap<String, TextRequest>, CoreError> {
    limits::check_bytes("requestsJson", json.len(), limits::MAX_REQUESTS_JSON_BYTES)?;
    let requests: BTreeMap<String, TextRequest> = serde_json::from_str(json).map_err(|e| {
        CoreError::new(
            "INVALID_FORMAT",
            format!("the caption requests do not decode: {e}"),
        )
        .with_details(json!({ "what": "captionRequests", "reason": e.to_string() }))
        .with_fix("pass Session.captionRequestsJson's answer for the plan drawn")
    })?;
    limits::check_requests(requests.iter())?;
    Ok(requests)
}

/// The output px per frame px caption layer `l` is drawn at in a frame of `frame` at `out`:
/// `fin_captions::raster_scale`, as the look's worker draws it.
pub fn raster_scale(frame: Resolution, out: Size, l: &Layer) -> f64 {
    let out = fin_captions::Size {
        width: out.width,
        height: out.height,
    };
    fin_captions::raster_scale(frame, out, l.transform.scale)
}

/// How scaled words of layer `l` are drawn: quads where the compositor may draw them.
pub fn mode(l: &Layer) -> Scaled {
    if caption_quads(l) {
        Scaled::Quads
    } else {
        Scaled::Inline
    }
}

/// One caption's raster, uncached: `request` shaped over `fonts`, drawn at `scale` as `scaled`
/// says, within [`MAX_RASTER_PIXELS`] (the cache serves exactly this raster). Errors as
/// [`Captions::picture`]'s issues.
pub fn raster(
    plan: &CaptionPlan,
    request: &TextRequest,
    fonts: &FetchedFonts,
    scale: f64,
    scaled: Scaled,
) -> Result<CaptionRaster, CoreError> {
    limits::check_caption("caption", plan)?;
    limits::check_request("caption", request)?;
    let m = fin_text::Measurer::new(Arc::new(fonts.clone()));
    let shaped = fin_captions::shaped_text(m.shape(request)?)?;
    fin_captions::raster_within(plan, &shaped, fonts, (scale, scaled), MAX_RASTER_PIXELS)
}

/// The caption layer drawn last: its quads are asked after its picture.
struct Last {
    item: String,
    raster: Arc<CaptionRaster>,
    /// Each word's scale, as the plan gives it (a quad is shown at its word's).
    scales: Vec<f64>,
    /// The frame (the base box's display size).
    frame: Size,
}

/// The worker's fonts and the measurer over them.
struct Faces {
    bytes: Arc<FetchedFonts>,
    measurer: fin_text::Measurer,
}

/// The compositor's caption pictures: the fonts, the frame's requests, the frame and output
/// size the walk is in, the bitmaps and the layer drawn last.
pub struct Captions {
    cache: RasterCache,
    faces: Faces,
    requests: BTreeMap<String, TextRequest>,
    frame: Resolution,
    out: Size,
    last: Option<Last>,
}

impl Default for Captions {
    fn default() -> Captions {
        Captions::new(CACHE_BYTES)
    }
}

fn faces(fonts: FetchedFonts) -> Faces {
    let bytes = Arc::new(fonts);
    let measurer = fin_text::Measurer::new(Arc::clone(&bytes) as Arc<dyn FontBytes>);
    Faces { bytes, measurer }
}

fn issue(code: &str, details: Value) -> LayerIssue {
    LayerIssue {
        code: code.into(),
        details,
    }
}

fn unmeasured(l: &Layer, reason: &Value, keys: &Value) -> LayerIssue {
    issue(
        "CAPTIONS_UNMEASURED",
        json!({ "reason": reason, "keys": keys, "items": [l.item] }),
    )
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

impl Captions {
    /// No fonts, no requests, bitmaps within `budget` bytes.
    pub fn new(budget: usize) -> Captions {
        Captions {
            cache: RasterCache::within(budget, MAX_RASTER_PIXELS),
            faces: faces(FetchedFonts::new()),
            requests: BTreeMap::new(),
            frame: Resolution {
                width: 1,
                height: 1,
            },
            out: Size::new(1, 1),
            last: None,
        }
    }

    /// The pinned files captions are shaped and drawn with from now on (the render worker's).
    pub fn set_fonts(&mut self, fonts: FetchedFonts) {
        self.faces = faces(fonts);
        self.last = None;
    }

    /// The requests of the plan drawn next ([`requests`]), replacing the last plan's (and the
    /// layer drawn last: its quads belong to that plan).
    pub fn set_requests(&mut self, requests: BTreeMap<String, TextRequest>) {
        self.requests = requests;
        self.last = None;
    }

    /// The layers that follow are drawn in a frame of `frame` at `out` (the root's before a
    /// draw; a nested group's while the walk is in it).
    pub fn nest(&mut self, frame: Resolution, out: Size) {
        self.frame = frame;
        self.out = out;
    }

    /// The bytes the bitmaps hold (within the budget).
    pub fn cache_bytes(&self) -> usize {
        self.cache.bytes()
    }

    /// The block raster of `l` and its scale, or the layer's issue.
    fn draw(
        &mut self,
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
            return Err(unmeasured(l, &reason, &keys));
        }
        limits::check_caption(&l.item, caption).map_err(|e| issue(&e.code, e.details))?;
        let Some(req) = self.requests.get(&l.item) else {
            return Err(issue(
                "LAYER_UNAVAILABLE",
                json!({ "reason": "notYet", "why": "noCaptionRequest" }),
            ));
        };
        let shaped = match self.faces.measurer.shape(req) {
            Ok(Shaped::Text(t)) => t,
            Ok(Shaped::Unavailable { missing }) => {
                return Err(unmeasured(l, &json!("fontMissing"), &json!(missing)));
            }
            Err(e) => return Err(issue(&e.code, e.details)),
        };
        let scale = raster_scale(self.frame, self.out, l);
        match self
            .cache
            .get_with(caption, &shaped, &*self.faces.bytes, scale, mode(l))
        {
            Ok(r) => Ok((r, scale)),
            Err(e) if e.code == "CAPTIONS_UNMEASURED" => {
                Err(unmeasured(l, &e.details["reason"], &e.details["keys"]))
            }
            Err(e) => Err(issue(&e.code, e.details)),
        }
    }

    /// Caption layer `l`'s picture: its block at its origin in a base box that is the frame.
    pub fn picture(&mut self, l: &Layer) -> Result<Picture<'_>, LayerIssue> {
        self.last = None;
        let Some(caption) = l.caption.as_ref() else {
            return Err(issue("LAYER_UNAVAILABLE", json!({ "reason": "noSource" })));
        };
        let (raster, scale) = self.draw(l, caption)?;
        let frame = Size::new(self.frame.width, self.frame.height);
        let last = self.last.insert(Last {
            item: l.item.clone(),
            raster,
            scales: caption.words.iter().map(|w| w.scale).collect(),
            frame,
        });
        let (size, data, rect) = last.raster.shown(scale);
        Ok(part(Size::new(size.width, size.height), data, frame, rect))
    }

    /// The `index`-th word quad of caption layer `l`, whose picture was asked last.
    pub fn quad(&self, l: &Layer, index: usize) -> Option<Picture<'_>> {
        let last = self.last.as_ref().filter(|s| s.item == l.item)?;
        let q = last.raster.quads.get(index)?;
        let scale = last.scales.get(q.word).copied().unwrap_or(1.0);
        let size = Size::new(q.size.width, q.size.height);
        Some(part(size, &q.rgba8, last.frame, q.placed(scale)))
    }
}
