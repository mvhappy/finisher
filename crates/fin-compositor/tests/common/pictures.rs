//! Premultiplied RGBA pictures (6D Task 2) for both compositors' tests: generated rasters, a
//! provider that hands them to image layers, and the picture cases with T0 hashes in
//! `golden/pictures.json` (a `colorAdjust` case among them, 6D Task 9).

use std::collections::BTreeMap;

use fin_compositor::{LayerIssue, Picture, PictureProvider, RgbaColour, RgbaPicture, Start};
use fin_core::eval::{FramePlan, Layer};
use fin_core::{BlendMode, Fit};
use fin_media::Size;
use serde_json::json;

/// One raster: premultiplied RGBA8, row-major, tight.
#[derive(Debug, Clone)]
pub struct Raster {
    pub size: Size,
    pub data: Vec<u8>,
    pub colour: RgbaColour,
}

/// Image layers' pictures by asset id.
#[derive(Debug, Clone, Default)]
pub struct Rasters(pub BTreeMap<String, Raster>);

impl PictureProvider for Rasters {
    fn picture(&mut self, l: &Layer) -> Result<Picture<'_>, LayerIssue> {
        let asset = &l.source.as_ref().expect("image layers have a source").asset;
        let Some(r) = self.0.get(asset) else {
            return Err(LayerIssue {
                code: "ORIGINALS_MISSING".into(),
                details: json!({ "asset": asset }),
            });
        };
        Ok(Picture::Rgba(RgbaPicture {
            size: r.size,
            data: &r.data,
            colour: r.colour,
            display: r.size,
        }))
    }
}

/// Premultiplies a straight 8-bit colour by an 8-bit alpha, rounded to nearest.
pub fn premultiply(c: u8, a: u8) -> u8 {
    ((u32::from(c) * u32::from(a) + 127) / 255) as u8
}

/// A raster of one premultiplied texel everywhere.
pub fn solid(w: u32, h: u32, texel: [u8; 4], colour: RgbaColour) -> Raster {
    Raster {
        size: Size::new(w, h),
        data: texel.repeat((w * h) as usize),
        colour,
    }
}

/// A square of `texel` (premultiplied) from `lo` to `hi` (both axes) in a transparent raster.
pub fn square(w: u32, lo: u32, hi: u32, texel: [u8; 4]) -> Raster {
    let mut data = Vec::with_capacity((w * w * 4) as usize);
    for y in 0..w {
        for x in 0..w {
            let inside = (lo..hi).contains(&x) && (lo..hi).contains(&y);
            data.extend_from_slice(if inside { &texel } else { &[0, 0, 0, 0] });
        }
    }
    Raster {
        size: Size::new(w, w),
        data,
        colour: RgbaColour::Rec709Encoded,
    }
}

/// An opaque raster whose colour varies along both axes (red with x, green with y).
pub fn opaque_ramp(w: u32, h: u32) -> Raster {
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            data.extend([
                (x * 255 / (w - 1).max(1)) as u8,
                (y * 255 / (h - 1).max(1)) as u8,
                96,
                255,
            ]);
        }
    }
    Raster {
        size: Size::new(w, h),
        data,
        colour: RgbaColour::Rec709Encoded,
    }
}

/// A colour gradient with an alpha ramp (straight colour from `seed`, premultiplied), whose
/// first column is fully transparent and whose last is opaque.
pub fn gradient(w: u32, h: u32, seed: u32) -> Raster {
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let a = (x * 255 / (w - 1).max(1)) as u8;
            let c = [
                ((x * 7 + seed * 31) % 256) as u8,
                ((y * 5 + seed * 17) % 256) as u8,
                (((x + y) * 3 + seed * 11) % 256) as u8,
            ];
            data.extend(c.map(|c| premultiply(c, a)));
            data.push(a);
        }
    }
    Raster {
        size: Size::new(w, h),
        data,
        colour: RgbaColour::Rec709Encoded,
    }
}

/// An image layer of `asset` scaled by `scale` about the centre, moved by `position` frame px.
pub fn image_layer(
    item: &str,
    asset: &str,
    blend: BlendMode,
    opacity: f64,
    scale: f64,
    position: [f64; 2],
) -> Layer {
    serde_json::from_value(json!({
        "item": item,
        "kind": "image",
        "track": "V1",
        "local": "0",
        "source": { "asset": asset, "time": "0" },
        "transform": {
            "position": position,
            "scale": [scale, scale],
            "rotation": 0,
            "anchor": [0.5, 0.5]
        },
        "crop": { "left": 0, "right": 0, "top": 0, "bottom": 0 },
        "opacity": opacity,
        "blend": blend
    }))
    .unwrap()
}

/// A plan at `w × h` drawing `layers`.
pub fn plan(w: u32, h: u32, layers: Vec<Layer>) -> FramePlan {
    let mut p: FramePlan = serde_json::from_value(json!({
        "timeline": "tl1",
        "t": "0",
        "resolution": { "width": w, "height": h },
        "layers": []
    }))
    .unwrap();
    p.layers = layers;
    p
}

/// A picture case: a plan, its rasters, the output size and where the accumulation starts.
pub struct PictureCase {
    pub name: String,
    pub plan: FramePlan,
    pub rasters: Rasters,
    pub out: Size,
    pub start: Start,
}

pub const MODES: [BlendMode; 7] = [
    BlendMode::Normal,
    BlendMode::Multiply,
    BlendMode::Screen,
    BlendMode::Overlay,
    BlendMode::Add,
    BlendMode::Darken,
    BlendMode::Lighten,
];

fn mode_name(m: BlendMode) -> String {
    serde_json::to_value(m)
        .unwrap()
        .as_str()
        .unwrap()
        .to_string()
}

/// The picture cases: premultiplied edges under minification, a Display P3 picture, alpha-0
/// texels, and each blend mode and both transitions over a half-transparent backdrop in a
/// transparent start.
pub fn picture_cases() -> Vec<PictureCase> {
    let mut out = Vec::new();
    let half_red = square(64, 16, 48, [128, 0, 0, 128]);
    for (name, start) in [
        ("rgba-edges-transparent", Start::Transparent),
        ("rgba-edges-over-black", Start::OpaqueBlack),
    ] {
        out.push(PictureCase {
            name: name.into(),
            plan: plan(
                64,
                64,
                vec![image_layer(
                    "i1",
                    "red",
                    BlendMode::Normal,
                    1.0,
                    0.37,
                    [3.3, -2.1],
                )],
            ),
            rasters: Rasters(BTreeMap::from([("red".into(), half_red.clone())])),
            out: Size::new(64, 64),
            start,
        });
    }
    let mut p3 = gradient(48, 32, 3);
    p3.colour = RgbaColour::DisplayP3Encoded;
    out.push(PictureCase {
        name: "rgba-display-p3".into(),
        plan: plan(
            96,
            64,
            vec![image_layer(
                "i1",
                "p3",
                BlendMode::Normal,
                1.0,
                1.0,
                [0.0, 0.0],
            )],
        ),
        rasters: Rasters(BTreeMap::from([("p3".into(), p3)])),
        out: Size::new(96, 64),
        start: Start::OpaqueBlack,
    });
    // Alpha 0 with colour left in (not valid premultiplied data), wide gamut: the guard.
    let mut zero = solid(8, 8, [255, 90, 30, 0], RgbaColour::DisplayP3Encoded);
    zero.data[..4].copy_from_slice(&[0, 0, 0, 0]);
    out.push(PictureCase {
        name: "rgba-alpha-zero".into(),
        plan: plan(
            16,
            16,
            vec![image_layer(
                "i1",
                "z",
                BlendMode::Normal,
                1.0,
                1.0,
                [0.0, 0.0],
            )],
        ),
        rasters: Rasters(BTreeMap::from([("z".into(), zero)])),
        out: Size::new(16, 16),
        start: Start::Transparent,
    });
    for m in MODES {
        let base = image_layer("base", "base", BlendMode::Normal, 0.5, 0.6, [-9.0, 4.0]);
        let top = image_layer("top", "top", m, 0.9, 0.8, [7.0, -3.0]);
        out.push(PictureCase {
            name: format!("transparent-backdrop-{}", mode_name(m)),
            plan: plan(80, 60, vec![base, top]),
            rasters: Rasters(BTreeMap::from([
                ("base".into(), gradient(40, 30, 1)),
                ("top".into(), gradient(50, 36, 2)),
            ])),
            out: Size::new(80, 60),
            start: Start::Transparent,
        });
    }
    // A transition over a non-opaque backdrop: the half-transparent outgoing layer and the
    // partly transparent incoming one, each over the same transparent start (a group's), mixed
    // at progress 0.4 by the crossfade or the dissolve.
    for kind in ["dissolve", "crossfade"] {
        let transition = |role: &str| {
            serde_json::from_value(json!({
                "id": "tr1",
                "kind": kind,
                "curve": "linear",
                "progress": 0.4,
                "role": role
            }))
            .unwrap()
        };
        let mut base = image_layer("base", "base", BlendMode::Normal, 0.5, 0.6, [-9.0, 4.0]);
        base.transition = Some(transition("out"));
        let mut top = image_layer("top", "top", BlendMode::Normal, 0.9, 0.8, [7.0, -3.0]);
        top.transition = Some(transition("in"));
        out.push(PictureCase {
            name: format!("transparent-backdrop-{kind}"),
            plan: plan(80, 60, vec![base, top]),
            rasters: Rasters(BTreeMap::from([
                ("base".into(), gradient(40, 30, 1)),
                ("top".into(), gradient(50, 36, 2)),
            ])),
            out: Size::new(80, 60),
            start: Start::Transparent,
        });
    }
    // 6D Task 8: a 4:3 picture in a 9:16 frame under each `fit`, from a transparent start so
    // the output's alpha shows what the picture covers.
    for fit in [Fit::Cover, Fit::None] {
        let mut l = image_layer("i1", "ramp", BlendMode::Normal, 1.0, 1.0, [0.0, 0.0]);
        l.fit = fit;
        out.push(PictureCase {
            name: format!("fit-{}", if fit == Fit::Cover { "cover" } else { "none" }),
            plan: plan(36, 64, vec![l]),
            rasters: Rasters(BTreeMap::from([("ramp".into(), opaque_ramp(48, 36))])),
            out: Size::new(36, 64),
            start: Start::Transparent,
        });
    }
    // 6D Task 9: every `colorAdjust` param off its default on the alpha-ramped gradient over a
    // transparent start (contrast's clamp at 0 and the un-premultiply under the T0 hash).
    let mut l = image_layer("i1", "g", BlendMode::Normal, 1.0, 1.0, [0.0, 0.0]);
    l.effects = vec![
        serde_json::from_value(json!({
            "id": "fx1",
            "kind": "colorAdjust",
            "params": {
                "exposure": 0.6,
                "contrast": 0.8,
                "saturation": 1.4,
                "temperature": -0.3,
                "tint": 0.2
            }
        }))
        .unwrap(),
    ];
    out.push(PictureCase {
        name: "colour-adjust-gradient".into(),
        plan: plan(32, 32, vec![l]),
        rasters: Rasters(BTreeMap::from([("g".into(), gradient(32, 32, 7))])),
        out: Size::new(32, 32),
        start: Start::Transparent,
    });
    out
}
