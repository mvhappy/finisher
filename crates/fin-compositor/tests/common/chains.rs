//! Stage-chain cases (6D Task 3) both compositors' tests render: the no-op stage on every
//! layer, and layers at every kind of sampling level.

use std::collections::BTreeMap;

use fin_compositor::stages::IDENTITY;
use fin_core::BlendMode;
use fin_core::eval::{EffectPlan, FramePlan};
use fin_media::Size;

use super::pictures::{Rasters, gradient, image_layer, plan};

pub fn effect(id: &str, kind: &str) -> EffectPlan {
    EffectPlan {
        id: id.into(),
        kind: kind.into(),
        params: BTreeMap::new(),
    }
}

/// `plan` with the identity stage after every layer's effects.
pub fn with_identity(plan: &FramePlan) -> FramePlan {
    let mut p = plan.clone();
    for l in &mut p.layers {
        l.effects.push(effect("fxId", IDENTITY));
    }
    p
}

/// Scale and rotation cases for the identity check: magnified, `L` in 0…1, `L` = 1 exactly,
/// fractional `L` above 1, `L` past the chain's end, rotated and non-uniform.
pub fn identity_cases() -> Vec<(String, FramePlan, Rasters, Size)> {
    let raster = gradient(61, 37, 5);
    let rasters = Rasters(BTreeMap::from([("g".into(), raster)]));
    let mut out = Vec::new();
    for (k, scale) in [2.3, 0.8, 0.5, 0.3, 0.13, 0.01].into_iter().enumerate() {
        let mut l = image_layer("i1", "g", BlendMode::Normal, 0.9, scale, [1.7, -2.2]);
        if k % 2 == 1 {
            l.transform.rotation = 23.0;
            l.transform.scale = [scale, scale * 0.6];
        }
        let p = plan(64, 40, vec![l]);
        out.push((
            format!("scale-{scale}"),
            p,
            rasters.clone(),
            Size::new(96, 60),
        ));
    }
    let mut multiply = image_layer("i2", "g", BlendMode::Multiply, 1.0, 0.4, [0.0, 0.0]);
    multiply.transform.rotation = -41.0;
    let base = image_layer("i1", "g", BlendMode::Normal, 1.0, 1.0, [0.0, 0.0]);
    out.push((
        "multiply-over".into(),
        plan(64, 40, vec![base, multiply]),
        rasters,
        Size::new(64, 40),
    ));
    out
}
