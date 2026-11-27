//! The T2 corpus (6F Decision 20 (1), Task 18; spec §13.2 T2): the Lottie cases native thorvg
//! (`examples/t2_native.rs`) and the shipped dotlottie-web (`packages/preview/harness/specs/
//! t2.spec.ts`) both draw, compared per frame by `fin_media::quality::psnr_rgba8` over
//! premultiplied RGBA8 (at least 60 dB on every frame).
//!
//! **Generated in code** (MIT, ours): 24 templates ([`templates`]), each drawn at six frames
//! (first, last, the midpoint, a frame at a fractional time, two inside eased keyframes) and
//! three sizes ([`SIZES`]), covering every [`Feature`]: shapes and paths, linear and radial
//! gradients, strokes (dashes, caps, joins), trim paths, repeaters, alpha and luma mattes,
//! masks (add, subtract, intersect), precomps with time remap, an embedded PNG image layer, and
//! every slot type 6D applies (colour, number, vec2, image, and a text slot as an image), with
//! non-default slot values on a second pass. Every picture a template embeds is made here and
//! written as a PNG data URL by [`super::png_data_url`]; nothing is read or fetched.
//!
//! **What each side loads is what ships:** a pass's `json` is the template as the look's worker
//! and the browser's engine load it (`super::prepare`, and for text slots `instantiate` with the
//! slot's raster), and its `slots` is the document `super::slots_json` builds from the pass's
//! values over the template's own slot ids. The frame of each time is `super::frame_index`.
//!
//! **Its version** is [`T2_CORPUS_VERSION`], equal to `t2-corpus.json`'s (the file the pair-lock
//! gate `scripts/check-lottie-pair.mjs` reads; `tests/t2_corpus.rs` holds the two equal). Any
//! change to what a case draws bumps both, so the lock wants a new measurement.

mod composites;
mod templates;

use std::collections::BTreeMap;

use fin_core::{CoreError, Rational};
use fin_media::Size;

use super::{SlotImage, SlotValue, TextImage, frame_index, prepare, slots_json};

/// The corpus version (`t2-corpus.json`, `third_party/lottie-pair.json` `measured.corpusVersion`).
pub const T2_CORPUS_VERSION: u32 = 1;

/// The three raster sizes every frame is drawn at.
pub const SIZES: [Size; 3] = [
    Size::new(256, 256),
    Size::new(1080, 1920),
    Size::new(333, 777),
];

/// The corpus templates' timing: 30 fps, frames `0..60`, eased keyframes from frame 5 to 50.
pub const FR: i64 = 30;
pub const OP: u32 = 60;
pub const EASE_FROM: u32 = 5;
pub const EASE_TO: u32 = 50;

/// The six template times (seconds, exact) and what each is.
const TIMES: [(&str, i64, i64); 6] = [
    ("first", 0, 1),
    ("last", 2, 1),         // past the end: held at op − 1 = 59
    ("midpoint", 1, 1),     // 30
    ("fractional", 17, 40), // 12.75 → 13
    ("eased-early", 3, 10), // 9, inside 5…50
    ("eased-late", 22, 15), // 44, inside 5…50
];

/// What a template exercises (Decision 20 (1)).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Feature {
    Shapes,
    Paths,
    LinearGradient,
    RadialGradient,
    GradientStroke,
    StrokeDashes,
    StrokeCaps,
    StrokeJoins,
    TrimPath,
    Repeater,
    AlphaMatte,
    LumaMatte,
    InvertedMatte,
    MaskAdd,
    MaskSubtract,
    MaskIntersect,
    Precomp,
    TimeRemap,
    ImageLayer,
    ColourSlot,
    NumberSlot,
    Vec2Slot,
    ImageSlot,
    TextSlot,
    EasedKeyframes,
}

impl Feature {
    pub const ALL: &'static [Feature] = &[
        Feature::Shapes,
        Feature::Paths,
        Feature::LinearGradient,
        Feature::RadialGradient,
        Feature::GradientStroke,
        Feature::StrokeDashes,
        Feature::StrokeCaps,
        Feature::StrokeJoins,
        Feature::TrimPath,
        Feature::Repeater,
        Feature::AlphaMatte,
        Feature::LumaMatte,
        Feature::InvertedMatte,
        Feature::MaskAdd,
        Feature::MaskSubtract,
        Feature::MaskIntersect,
        Feature::Precomp,
        Feature::TimeRemap,
        Feature::ImageLayer,
        Feature::ColourSlot,
        Feature::NumberSlot,
        Feature::Vec2Slot,
        Feature::ImageSlot,
        Feature::TextSlot,
        Feature::EasedKeyframes,
    ];
}

/// The slot types 6D applies (`super::SlotValue`, and text drawn into an image).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SlotKind {
    Colour,
    Number,
    Vec2,
    Image,
    Text,
}

impl SlotKind {
    pub const ALL: &'static [SlotKind] = &[
        SlotKind::Colour,
        SlotKind::Number,
        SlotKind::Vec2,
        SlotKind::Image,
        SlotKind::Text,
    ];
}

/// One way a template is drawn: the JSON both renderers load and the slot document applied
/// after (none: the template's own values).
#[derive(Debug, Clone, PartialEq)]
pub struct Pass {
    /// `default` (the template's own values) or `slots` (non-default values of `set`).
    pub name: &'static str,
    pub json: Vec<u8>,
    pub slots: Option<String>,
    pub set: Vec<SlotKind>,
}

/// One corpus template: its passes and the six frames drawn of each.
#[derive(Debug, Clone, PartialEq)]
pub struct Template {
    pub name: &'static str,
    pub features: Vec<Feature>,
    pub op: u32,
    /// `(label, frame)` of the six times ([`TIMES`]).
    pub frames: Vec<(&'static str, u32)>,
    pub passes: Vec<Pass>,
}

/// One measured frame: a template pass at a frame and size.
#[derive(Debug, Clone, Copy)]
pub struct Case<'a> {
    pub template: &'a Template,
    pub pass: &'a Pass,
    pub label: &'static str,
    pub frame: u32,
    pub size: Size,
}

impl Case<'_> {
    /// `<template>.<pass>.<label>.<w>x<h>`: the file stem both sides write.
    pub fn name(&self) -> String {
        format!(
            "{}.{}.{}.{}x{}",
            self.template.name, self.pass.name, self.label, self.size.width, self.size.height
        )
    }
}

/// What a template builder answers: the authored JSON, its features, and its slot passes.
pub(crate) struct Authored {
    pub name: &'static str,
    pub features: Vec<Feature>,
    pub json: String,
    /// Non-default slot values for a second pass (by slot id).
    pub values: BTreeMap<String, SlotValue>,
    /// A text slot's raster on each pass: `(slot, default pass, second pass)`.
    pub text: Option<(&'static str, TextImage, TextImage)>,
}

/// The 24 templates, prepared as the look's worker and the browser's engine load them.
pub fn templates() -> Result<Vec<Template>, CoreError> {
    let rate = Rational::new(FR, 1)?;
    let frames = TIMES
        .iter()
        .map(|&(label, n, d)| {
            let f = frame_index(Rational::new(n, d)?, rate, 0, i64::from(OP));
            Ok((label, f as u32))
        })
        .collect::<Result<Vec<_>, CoreError>>()?;
    templates::all()
        .into_iter()
        .map(|a| {
            let original = a.json.as_bytes();
            let p = prepare(original)?;
            let load = |text: Option<(&str, &TextImage)>| -> Result<Vec<u8>, CoreError> {
                let texts: Vec<(&str, &TextImage)> = text.into_iter().collect();
                Ok(p.instantiate(original, &texts)?.into_owned())
            };
            let mut passes = vec![Pass {
                name: "default",
                json: load(a.text.as_ref().map(|(id, d, _)| (*id, d)))?,
                slots: None,
                set: Vec::new(),
            }];
            let mut set: Vec<SlotKind> = a
                .values
                .values()
                .map(|v| match v {
                    SlotValue::Colour(_) => SlotKind::Colour,
                    SlotValue::Number(_) => SlotKind::Number,
                    SlotValue::Vec2(_) => SlotKind::Vec2,
                    SlotValue::Image(_) => SlotKind::Image,
                })
                .collect();
            if a.text.is_some() {
                set.push(SlotKind::Text);
            }
            set.sort();
            set.dedup();
            if !set.is_empty() {
                passes.push(Pass {
                    name: "slots",
                    json: load(a.text.as_ref().map(|(id, _, s)| (*id, s)))?,
                    slots: slots_json(&a.values, &p.slots)?,
                    set,
                });
            }
            Ok(Template {
                name: a.name,
                features: a.features,
                op: OP,
                frames: frames.clone(),
                passes,
            })
        })
        .collect()
}

/// Every case of `corpus`: each pass of each template at each frame and size.
pub fn cases(corpus: &[Template]) -> Vec<Case<'_>> {
    let mut out = Vec::new();
    for t in corpus {
        for p in &t.passes {
            for &(label, frame) in &t.frames {
                for size in SIZES {
                    out.push(Case {
                        template: t,
                        pass: p,
                        label,
                        frame,
                        size,
                    });
                }
            }
        }
    }
    out
}

/// A generated premultiplied picture of `size`: a diagonal colour ramp under a soft-edged disc,
/// its alpha falling off toward one corner (so the PNG holds partial alpha). `seed` varies the
/// hues.
pub(crate) fn picture(size: Size, seed: u32) -> SlotImage {
    let (w, h) = (size.width, size.height);
    let mut rgba8 = Vec::with_capacity((w * h * 4) as usize);
    let (cx, cy, r) = (w as f64 * 0.55, h as f64 * 0.45, w.min(h) as f64 * 0.3);
    for y in 0..h {
        for x in 0..w {
            let (u, v) = (x as f64 / w as f64, y as f64 / h as f64);
            let d = ((x as f64 + 0.5 - cx).hypot(y as f64 + 0.5 - cy) - r).clamp(-1.0, 1.0);
            let disc = (0.5 - d / 2.0).clamp(0.0, 1.0);
            let s = f64::from(seed % 7) / 7.0;
            let base = [u, (v + s) % 1.0, 1.0 - u * v];
            let c = base.map(|b| b * (1.0 - disc) + disc * (1.0 - s));
            let a = (1.0 - 0.7 * u * v).clamp(0.0, 1.0);
            let a8 = (a * 255.0).round() as u32;
            for ch in c {
                let c8 = (ch.clamp(0.0, 1.0) * 255.0).round() as u32;
                rgba8.push(((c8 * a8 + 127) / 255) as u8);
            }
            rgba8.push(a8 as u8);
        }
    }
    SlotImage { size, rgba8 }
}

/// A generated text-like raster (white strokes with anti-aliased edges on transparency): what a
/// text slot reaches thorvg as, an image `fin-captions` would draw. `bars` sets the "glyphs".
pub(crate) fn text_raster(size: Size, bars: &[(f64, f64, f64)]) -> SlotImage {
    let (w, h) = (size.width, size.height);
    let mut rgba8 = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
            let mut cover = 0f64;
            // Each bar is a slanted stroke `(x0, slant, width)` from top to bottom.
            for &(x0, slant, bw) in bars {
                let cxl = x0 + slant * (py / h as f64);
                let d = (px - cxl).abs() - bw / 2.0;
                cover = cover.max((0.5 - d).clamp(0.0, 1.0));
            }
            let a = (cover * 255.0).round() as u8;
            let i = ((y * w + x) * 4) as usize;
            rgba8[i..i + 4].copy_from_slice(&[a, a, a, a]);
        }
    }
    SlotImage { size, rgba8 }
}
