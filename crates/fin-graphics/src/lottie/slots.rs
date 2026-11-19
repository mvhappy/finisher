//! What a plan asks of a template, as thorvg slot JSON (6D Decision 16): the frame drawn at a
//! template time, and the slot document of the plan's values. Pure and safe; the FFI is in
//! `mod.rs`.
//!
//! **Values.** A colour `[r, g, b, a]` is the Lottie colour `[r, g, b]` (each clamped to 0…1;
//! thorvg 1.1.3 reads three components and drops a fourth, so the alpha is not drawn: a
//! template fades a fill through an opacity of its own, a number slot); a number is
//! `{"a": 0, "k": v}` (opacity in per cent, rotation in degrees, as the property takes it); a
//! vec2 is `{"a": 0, "k": [x, y]}`; an image is an image asset whose bytes are a PNG
//! Finisher encodes from pixels it decoded itself (so thorvg's PNG and JPEG loaders only ever
//! read `png`'s output, never a file's bytes). A text slot is drawn by `fin-captions` into such
//! an image ([`TextImage`]), written into the template by `Prepared::instantiate` rather than
//! set as a slot. Values of a kind no slot takes (a bool) are left out.
//!
//! **Drawn** (this task's tests): slots on shape properties (a fill's colour and opacity, a
//! rectangle's position), image assets and a layer's transform (`ks.p`), set before the first
//! render or between renders of the same frame (the shim rebuilds the frame after a slot
//! change; thorvg alone skips a frame it is on and kept the transform it had built).

use std::collections::BTreeMap;

use fin_core::eval::PlanValue;
use fin_core::{CoreError, Rational};
use fin_media::Size;
use serde_json::{Map, Value, json};

/// The frame of a template time: `round_half_even(time × rate)` frames after `ip`, clamped
/// to `[ip, op − 1]` (a template that has ended holds its last frame; one not yet started its
/// first). Exact: the product is taken in `i128` (each factor's numerator and denominator is
/// below 2⁶³ in magnitude, so each product is below 2¹²⁶ and the rounding's `2 × remainder`
/// below 2¹²⁷), whatever an `i64` rational could hold.
pub fn frame_index(time: Rational, rate: Rational, ip: i64, op: i64) -> i64 {
    let last = op.saturating_sub(1).max(ip);
    let num = i128::from(time.num()) * i128::from(rate.num());
    let den = i128::from(time.den()) * i128::from(rate.den());
    let n = if den > 0 {
        round_half_even(num, den)
    } else {
        round_half_even(-num, -den)
    };
    let f = i128::from(ip).saturating_add(n);
    f.clamp(i128::from(ip), i128::from(last)) as i64
}

/// `num / den` (den > 0) rounded to the nearest integer, ties to even.
fn round_half_even(num: i128, den: i128) -> i128 {
    let (q, r) = (num.div_euclid(den), num.rem_euclid(den));
    match (2 * r).cmp(&den) {
        std::cmp::Ordering::Less => q,
        std::cmp::Ordering::Greater => q + 1,
        std::cmp::Ordering::Equal => q + (q & 1),
    }
}

/// A premultiplied RGBA8 picture for an image slot.
#[derive(Debug, Clone, PartialEq)]
pub struct SlotImage {
    pub size: Size,
    /// `4 × width × height` bytes, premultiplied, row-major.
    pub rgba8: Vec<u8>,
}

/// One slot's value as thorvg takes it.
#[derive(Debug, Clone, PartialEq)]
pub enum SlotValue {
    Colour([f64; 4]),
    Number(f64),
    Vec2([f64; 2]),
    Image(SlotImage),
}

/// What a plan's slot value needs before it is a [`SlotValue`].
#[derive(Debug, Clone, PartialEq)]
pub enum PlanSlot {
    Value(SlotValue),
    /// A text slot's text: laid out by `fin-text`, drawn by `fin-captions`.
    Text(String),
    /// An image slot's asset id: decoded by the worker.
    Asset(String),
    /// A value no Lottie slot takes (a bool).
    Ignored,
}

/// What `v` asks of its slot.
pub fn plan_slot(v: &PlanValue) -> PlanSlot {
    match v {
        PlanValue::Color(c) => PlanSlot::Value(SlotValue::Colour(*c)),
        PlanValue::Number(n) => PlanSlot::Value(SlotValue::Number(*n)),
        PlanValue::Vec2(p) => PlanSlot::Value(SlotValue::Vec2(*p)),
        PlanValue::Text(t) => PlanSlot::Text(t.clone()),
        PlanValue::Asset { asset } => PlanSlot::Asset(asset.clone()),
        PlanValue::Bool(_) => PlanSlot::Ignored,
    }
}

/// A text slot's raster and where it goes: `image` (drawn at `scale` image px per template
/// unit) has its top-left corner at `at` in the text layer's space.
#[derive(Debug, Clone, PartialEq)]
pub struct TextImage {
    pub image: SlotImage,
    pub at: [f64; 2],
    pub scale: f64,
}

fn finite(v: f64) -> f64 {
    if v.is_finite() { v } else { 0.0 }
}

fn static_value(k: Value) -> Value {
    json!({ "p": { "a": 0, "k": k } })
}

/// A PNG data URL of `img`, un-premultiplied (`round(c × 255 / a)`; a pixel with `a = 0` is
/// transparent black), so premultiplying it again as the image decoder does gives back the
/// same bytes.
pub fn png_data_url(img: &SlotImage) -> Result<String, CoreError> {
    let (w, h) = (img.size.width, img.size.height);
    let n = (w as usize) * (h as usize) * 4;
    if w == 0 || h == 0 || img.rgba8.len() != n {
        return Err(CoreError::new(
            "INVALID_RANGE",
            format!(
                "a slot image of {w} × {h} needs {n} bytes, it has {}",
                img.rgba8.len()
            ),
        )
        .with_details(json!({ "path": "slotImage" })));
    }
    let mut straight = img.rgba8.clone();
    for px in straight.as_chunks_mut::<4>().0 {
        let a = u32::from(px[3]);
        for c in &mut px[..3] {
            *c = (u32::from(*c) * 255 + a / 2)
                .checked_div(a)
                .map_or(0, |v| v.min(255) as u8);
        }
    }
    let mut png = Vec::with_capacity(n / 4 + 64);
    {
        let mut enc = png::Encoder::new(&mut png, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let encoded = enc
            .write_header()
            .and_then(|mut wr| wr.write_image_data(&straight));
        encoded.map_err(|e| CoreError::new("INTERNAL", format!("slot image PNG: {e}")))?;
    }
    Ok(format!("data:image/png;base64,{}", base64(&png)))
}

/// Standard base64 with padding.
fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if i <= c.len() {
                out.push(ABC[(n >> shift & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// An image slot's document: the asset `id`, its size and its pixels as a PNG.
fn image_value(id: &str, img: &SlotImage) -> Result<Value, CoreError> {
    Ok(json!({ "p": {
        "id": id, "w": img.size.width, "h": img.size.height, "e": 1, "u": "",
        "p": png_data_url(img)?,
    } }))
}

/// One slot document for thorvg (`fin_tvg_set_slots`): every value of `values` whose id is a
/// slot of the template (`known`). Values for ids the template does not declare are left out,
/// since thorvg refuses a document naming none of its slots. `None` when nothing is left.
pub fn slots_json(
    values: &BTreeMap<String, SlotValue>,
    known: &[String],
) -> Result<Option<String>, CoreError> {
    let mut doc = Map::new();
    for (id, v) in values {
        if !known.iter().any(|k| k == id) {
            continue;
        }
        let value = match v {
            SlotValue::Colour(c) => {
                static_value(json!([0, 1, 2].map(|i| finite(c[i]).clamp(0.0, 1.0))))
            }
            SlotValue::Number(n) => static_value(json!(finite(*n))),
            SlotValue::Vec2(p) => static_value(json!([finite(p[0]), finite(p[1])])),
            SlotValue::Image(img) => image_value(id, img)?,
        };
        doc.insert(id.clone(), value);
    }
    Ok((!doc.is_empty()).then(|| Value::Object(doc).to_string()))
}
