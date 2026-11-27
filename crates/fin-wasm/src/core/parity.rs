//! The pictures of the in-page parity runs (6F Task 21, feature `parity`; test tooling, never in a
//! shipped build): [`Replay`] answers each layer with the picture a native provider recorded for
//! it while the native CPU reference rendered the same plan (`fin-compositor`'s `corpus_json`
//! example writes them), so the browser's GPU compositor and the CPU reference compiled to wasm
//! draw exactly the pictures the native reference drew. A recording is JSON (each answer under
//! its [`key`]) over one byte blob (`[offset, length]` spans of it).
//!
//! Keys, as the example makes them: `picture <item>@<local>`, `pair <item>@<local>`,
//! `matte <item>@<local> <matte>@<time>` and `lut <asset>`. A key the recording does not hold is
//! answered `LAYER_UNAVAILABLE {reason: notYet}` and listed in [`Replay::missed`]: a parity run
//! with any miss is not comparing like with like.

use std::collections::BTreeMap;
use std::sync::Arc;

use fin_compositor::{
    FramePair, LayerIssue, Lut3d, MattePicture, Picture, PictureProvider, RgbaColour, RgbaPicture,
    SourceFrame,
};
use fin_core::eval::{Layer, MaskPlan};
use fin_core::{CoreError, Rational};
use fin_media::{ColourTags, HdrInfo, PixelFormat, Range, Rotation, Size};
use serde::Deserialize;
use serde_json::{Value, json};

/// The key of `layer`'s answer of `kind` (`picture`, `pair`, `matte`).
pub fn key(kind: &str, layer: &Layer) -> String {
    format!("{kind} {}@{}", layer.item, layer.local)
}

/// `[offset, length]` in the blob.
type Span = [usize; 2];

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireYuv {
    format: PixelFormat,
    size: Size,
    strides: [usize; 3],
    colour: ColourTags,
    hdr: Option<HdrInfo>,
    rotation: Rotation,
    pixel_aspect: Rational,
    display: Option<Size>,
    planes: [Span; 3],
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireRgba {
    size: Size,
    colour: String,
    display: Size,
    data: Span,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
enum WirePicture {
    Yuv(WireYuv),
    Rgba(WireRgba),
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Wire {
    Yuv(WireYuv),
    Rgba(WireRgba),
    Pair {
        a: WirePicture,
        b: WirePicture,
        w: f32,
    },
    Matte {
        size: Size,
        range: Range,
        luma: Span,
    },
    Lut {
        size: u32,
        domain: [[f32; 3]; 2],
        table: Vec<[f32; 3]>,
    },
    Issue {
        code: String,
        details: Value,
    },
}

/// One picture, owned.
#[derive(Debug, Clone)]
enum Held {
    Yuv {
        format: PixelFormat,
        size: Size,
        planes: [Vec<u8>; 3],
        strides: [usize; 3],
        colour: ColourTags,
        hdr: Option<HdrInfo>,
        rotation: Rotation,
        pixel_aspect: Rational,
        display: Option<Size>,
    },
    Rgba {
        size: Size,
        data: Vec<u8>,
        colour: RgbaColour,
        display: Size,
    },
}

impl Held {
    fn picture(&self) -> Picture<'_> {
        match self {
            Held::Yuv {
                format,
                size,
                planes,
                strides,
                colour,
                hdr,
                rotation,
                pixel_aspect,
                display,
            } => Picture::Yuv(SourceFrame {
                format: *format,
                size: *size,
                planes: [&planes[0], &planes[1], &planes[2]],
                strides: *strides,
                colour: *colour,
                hdr: *hdr,
                rotation: *rotation,
                pixel_aspect: *pixel_aspect,
                display: *display,
            }),
            Held::Rgba {
                size,
                data,
                colour,
                display,
            } => Picture::Rgba(RgbaPicture {
                size: *size,
                data,
                colour: *colour,
                display: *display,
            }),
        }
    }
}

/// One recorded answer.
#[derive(Debug, Clone)]
enum Answer {
    Picture(Held),
    Pair(Held, Held, f32),
    Matte(Arc<MattePicture>),
    Lut(Arc<Lut3d>),
    Issue(LayerIssue),
}

/// The recorded answers of one case.
#[derive(Debug, Default)]
pub struct Replay {
    answers: BTreeMap<String, Answer>,
    missed: Vec<String>,
}

fn invalid(what: &str, why: impl std::fmt::Display) -> CoreError {
    CoreError::new(
        "INVALID_ARGUMENT",
        format!("the parity recording's {what} is not readable: {why}"),
    )
    .with_details(json!({ "field": what }))
}

fn bytes(blob: &[u8], [off, len]: Span, what: &str) -> Result<Vec<u8>, CoreError> {
    off.checked_add(len)
        .and_then(|end| blob.get(off..end))
        .map(<[u8]>::to_vec)
        .ok_or_else(|| {
            invalid(
                what,
                format!("[{off}, {len}] is outside the blob of {} bytes", blob.len()),
            )
        })
}

fn rgba_colour(s: &str) -> Result<RgbaColour, CoreError> {
    match s {
        "rec709" => Ok(RgbaColour::Rec709Encoded),
        "displayP3" => Ok(RgbaColour::DisplayP3Encoded),
        other => Err(invalid(
            "colour",
            format!("{other:?} is not rec709 or displayP3"),
        )),
    }
}

fn yuv(blob: &[u8], y: WireYuv) -> Result<Held, CoreError> {
    let [a, b, c] = y.planes;
    Ok(Held::Yuv {
        format: y.format,
        size: y.size,
        planes: [
            bytes(blob, a, "planes")?,
            bytes(blob, b, "planes")?,
            bytes(blob, c, "planes")?,
        ],
        strides: y.strides,
        colour: y.colour,
        hdr: y.hdr,
        rotation: y.rotation,
        pixel_aspect: y.pixel_aspect,
        display: y.display,
    })
}

fn rgba(blob: &[u8], r: WireRgba) -> Result<Held, CoreError> {
    Ok(Held::Rgba {
        size: r.size,
        data: bytes(blob, r.data, "data")?,
        colour: rgba_colour(&r.colour)?,
        display: r.display,
    })
}

fn held(blob: &[u8], p: WirePicture) -> Result<Held, CoreError> {
    match p {
        WirePicture::Yuv(y) => yuv(blob, y),
        WirePicture::Rgba(r) => rgba(blob, r),
    }
}

impl Replay {
    /// Reads a recording: `pictures_json` (key → answer) over `blob`.
    pub fn new(pictures_json: &str, blob: &[u8]) -> Result<Replay, CoreError> {
        let wire: BTreeMap<String, Wire> =
            serde_json::from_str(pictures_json).map_err(|e| invalid("pictures", e))?;
        let mut answers = BTreeMap::new();
        for (k, w) in wire {
            let a = match w {
                Wire::Yuv(y) => Answer::Picture(yuv(blob, y)?),
                Wire::Rgba(r) => Answer::Picture(rgba(blob, r)?),
                Wire::Pair { a, b, w } => Answer::Pair(held(blob, a)?, held(blob, b)?, w),
                Wire::Matte { size, range, luma } => Answer::Matte(Arc::new(MattePicture {
                    size,
                    luma: bytes(blob, luma, "luma")?,
                    range,
                })),
                Wire::Lut {
                    size,
                    domain,
                    table,
                } => Answer::Lut(Arc::new(Lut3d {
                    size,
                    domain,
                    table,
                })),
                Wire::Issue { code, details } => Answer::Issue(LayerIssue { code, details }),
            };
            answers.insert(k, a);
        }
        Ok(Replay {
            answers,
            missed: Vec::new(),
        })
    }

    /// The keys asked for that the recording does not hold, in the order asked.
    pub fn missed(&self) -> &[String] {
        &self.missed
    }

    /// Forgets the misses (before the next render).
    pub fn clear_missed(&mut self) {
        self.missed.clear();
    }

    /// The answer under `k` when `want` accepts it (or it is a recorded issue); otherwise the key
    /// is a miss.
    fn answer(&mut self, k: String, want: fn(&Answer) -> bool) -> Result<&Answer, LayerIssue> {
        let ok = self
            .answers
            .get(&k)
            .is_some_and(|a| want(a) || matches!(a, Answer::Issue(_)));
        if !ok {
            self.missed.push(k);
            return Err(not_held());
        }
        match &self.answers[&k] {
            Answer::Issue(e) => Err(e.clone()),
            a => Ok(a),
        }
    }
}

fn not_held() -> LayerIssue {
    LayerIssue {
        code: "LAYER_UNAVAILABLE".into(),
        details: json!({ "reason": "notYet" }),
    }
}

impl PictureProvider for Replay {
    fn picture(&mut self, l: &Layer) -> Result<Picture<'_>, LayerIssue> {
        match self.answer(key("picture", l), |a| matches!(a, Answer::Picture(_)))? {
            Answer::Picture(h) => Ok(h.picture()),
            _ => unreachable!("checked by answer"),
        }
    }

    fn frame_pair(&mut self, l: &Layer) -> Result<FramePair<'_>, LayerIssue> {
        match self.answer(key("pair", l), |a| matches!(a, Answer::Pair(..)))? {
            Answer::Pair(a, b, w) => Ok(FramePair {
                a: a.picture(),
                b: b.picture(),
                w: *w,
            }),
            _ => unreachable!("checked by answer"),
        }
    }

    fn matte(&mut self, l: &Layer, mask: &MaskPlan) -> Result<Arc<MattePicture>, LayerIssue> {
        let k = format!("{} {}@{}", key("matte", l), mask.matte, mask.time);
        match self.answer(k, |a| matches!(a, Answer::Matte(_)))? {
            Answer::Matte(m) => Ok(Arc::clone(m)),
            _ => unreachable!("checked by answer"),
        }
    }

    fn lut(&mut self, asset: &str) -> Result<Arc<Lut3d>, LayerIssue> {
        match self.answer(format!("lut {asset}"), |a| matches!(a, Answer::Lut(_)))? {
            Answer::Lut(t) => Ok(Arc::clone(t)),
            _ => unreachable!("checked by answer"),
        }
    }
}
