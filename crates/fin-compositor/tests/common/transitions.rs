//! Clip transitions (spec §5.1 step 8; 6D Decisions 4 and 10, owner answer 2026-11-14): two
//! opaque full-frame solid clips, A going out and B coming in over the opaque black frame, and
//! the frame the mirrored weights give. The outgoing clip is weighted by `1 − p` (linear) or
//! `√(1 − p)` (equal power), the incoming one by `p` or `√p`; each is mixed with what is below
//! it, `crossfade` in display-encoded values and `dissolve` in linear light.

use fin_compositor::RgbaColour;
use fin_core::BlendMode;
use fin_core::eval::{FramePlan, ItemKind, Layer, TransitionState};
use fin_media::Size;
use fin_media::colour::convert::{from_linear, to_linear};
use serde_json::json;

use super::pictures::{Rasters, image_layer, plan, solid};

/// Clip A's colour (opaque, Rec.709 encoded).
pub const A: [u8; 4] = [200, 60, 20, 255];
/// Clip B's colour.
pub const B: [u8; 4] = [30, 120, 220, 255];
/// The frame and output size.
pub const SIZE: Size = Size {
    width: 16,
    height: 16,
};
pub const KINDS: [&str; 2] = ["crossfade", "dissolve"];
pub const CURVES: [&str; 2] = ["linear", "equalPower"];
/// Progress values strictly inside the window.
pub const MID: [f64; 3] = [0.25, 0.5, 0.75];
/// Just before the window's end (eval's progress is below 1).
pub const END: f64 = 1.0 - 1e-6;

pub fn transition(kind: &str, curve: &str, progress: f64, role: &str) -> TransitionState {
    serde_json::from_value(json!({
        "id": "tr1",
        "kind": kind,
        "curve": curve,
        "progress": progress,
        "role": role
    }))
    .unwrap()
}

/// A full-frame clip of `asset` (a solid raster through the picture provider), in `t`.
pub fn clip(item: &str, asset: &str, t: Option<TransitionState>) -> Layer {
    let mut l = image_layer(item, asset, BlendMode::Normal, 1.0, 1.0, [0.0, 0.0]);
    l.kind = ItemKind::Clip;
    l.transition = t;
    l
}

/// The solid rasters `a` and `b`.
pub fn rasters() -> Rasters {
    let s = |c| solid(SIZE.width, SIZE.height, c, RgbaColour::Rec709Encoded);
    Rasters([("a".to_string(), s(A)), ("b".to_string(), s(B))].into())
}

/// Clip A going out and clip B coming in, at `p`.
pub fn a_to_b(kind: &str, curve: &str, p: f64) -> FramePlan {
    plan(
        SIZE.width,
        SIZE.height,
        vec![
            clip("c1", "a", Some(transition(kind, curve, p, "out"))),
            clip("c2", "b", Some(transition(kind, curve, p, "in"))),
        ],
    )
}

/// One clip alone, no transition.
pub fn only(asset: &str) -> FramePlan {
    plan(SIZE.width, SIZE.height, vec![clip("c1", asset, None)])
}

/// The owner's weights at `p`: (outgoing, incoming).
pub fn weights(curve: &str, p: f64) -> (f64, f64) {
    match curve {
        "linear" => (1.0 - p, p),
        "equalPower" => ((1.0 - p).sqrt(), p.sqrt()),
        _ => unreachable!("{curve}"),
    }
}

/// The texel A → B gives at `p` over the opaque black frame: A mixed with black by `wo`, then
/// B mixed with that by `wi`, so `(1 − wi)·wo·A + wi·B`, display-encoded for `crossfade`, in
/// linear light for `dissolve`.
pub fn expected(kind: &str, curve: &str, p: f64) -> [u8; 4] {
    let (wo, wi) = weights(curve, p);
    let [r, g, b] = [0, 1, 2].map(|k| {
        let (a, b) = (f64::from(A[k]) / 255.0, f64::from(B[k]) / 255.0);
        let v = match kind {
            "crossfade" => (1.0 - wi) * wo * a + wi * b,
            "dissolve" => {
                let (a, b) = (
                    f64::from(to_linear(a as f32)),
                    f64::from(to_linear(b as f32)),
                );
                f64::from(from_linear(((1.0 - wi) * wo * a + wi * b) as f32))
            }
            _ => unreachable!("{kind}"),
        };
        (v.clamp(0.0, 1.0) * 255.0).round() as u8
    });
    [r, g, b, 255]
}

/// Whether every pixel of `rgba8` is within `tol` of `want` on each channel; the first pixel
/// that is not, otherwise.
pub fn every_pixel(rgba8: &[u8], want: [u8; 4], tol: u8) -> Result<(), [u8; 4]> {
    for p in rgba8.chunks(4) {
        if (0..4).any(|k| p[k].abs_diff(want[k]) > tol) {
            return Err([p[0], p[1], p[2], p[3]]);
        }
    }
    Ok(())
}
