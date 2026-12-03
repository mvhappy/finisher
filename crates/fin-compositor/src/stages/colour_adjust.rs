//! `colorAdjust` (6D Decision 6, Task 9): on straight display-encoded Rec.709 colour `c`,
//! `lin = bt1886_to_linear(c)` (γ 2.4), then in linear light **exposure** `lin × 2^exposure`,
//! **temperature** and **tint** as white-balance gains `r × (1 + 0.1·temperature + 0.05·tint)`,
//! `g × (1 − 0.1·tint)`, `b × (1 − 0.1·temperature + 0.05·tint)`, **saturation** about Rec.709
//! luminance `Y = 0.2126 r + 0.7152 g + 0.0722 b`: `Y + (c − Y)·saturation`, negatives clamped
//! to 0; re-encoded (values above 1 kept for the next stage); then **contrast** in encoded
//! space about mid-grey, `max((c − 0.5)·(1 + contrast) + 0.5, 0)` (values above 1 kept).
//! Alpha is unchanged: the pass un-premultiplies (guarded, `a > 0 ? c / a : 0`) and
//! re-premultiplies.
//!
//! One definition for both compositors: the values come from the plan's params by name,
//! clamped to the registry's ranges (a non-finite one, like an absent one, is the default; 4C's
//! `ParamSpec`s), and become the pass's uniforms
//! ([`ColourAdjust::uniforms`]); `colour_adjust.wgsl` and `reference/colour_adjust.rs` apply
//! them in the same order. The defaults build a stage of no pass, so they render exactly what
//! no effect renders (the arithmetic is no exact identity in `f32`: γ there and back). A
//! function of each texel alone, the stage is pl §10.4's effect ABI.

use fin_core::eval::{EffectPlan, PlanValue};
use fin_core::params::{DefaultValue, ParamType, ScopeOf, find};

use super::{Resources, Stage, StageContext, StageKind, StagePass, StageShader};
use crate::source::LayerIssue;

/// The effect kind.
pub const KIND: &str = "colorAdjust";

/// The stage's one pass.
pub const SHADER: StageShader = StageShader {
    module: "stage colour adjust",
    source: include_str!("../shaders/colour_adjust.wgsl"),
    entry: "fs_colour_adjust",
};

/// The resolved `colorAdjust` values (4C's ranges: exposure −4…4 EV, contrast −1…1, saturation
/// 0…2, temperature −1…1, tint −1…1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColourAdjust {
    pub exposure: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub temperature: f32,
    pub tint: f32,
}

impl ColourAdjust {
    /// 4C's defaults (the registry's; a test checks they agree): no change.
    pub const DEFAULT: ColourAdjust = ColourAdjust {
        exposure: 0.0,
        contrast: 0.0,
        saturation: 1.0,
        temperature: 0.0,
        tint: 0.0,
    };

    /// The values of `e`'s params by name, each clamped to the registry's range (a keyframe
    /// bézier can overshoot it); absent, not a number or not finite, the registry's default.
    pub fn of(e: &EffectPlan) -> ColourAdjust {
        let v = |name: &str| -> f32 {
            let (lo, hi, default) = spec(name);
            match e.params.get(name) {
                Some(PlanValue::Number(n)) if n.is_finite() => n.clamp(lo, hi) as f32,
                _ => default as f32,
            }
        };
        ColourAdjust {
            exposure: v("exposure"),
            contrast: v("contrast"),
            saturation: v("saturation"),
            temperature: v("temperature"),
            tint: v("tint"),
        }
    }

    /// Whether these are the defaults (compared as numbers, so `-0.0` is `0.0`), which change
    /// nothing.
    pub fn is_identity(&self) -> bool {
        *self == ColourAdjust::DEFAULT
    }

    /// The pass's uniforms, as `colour_adjust.wgsl`'s block reads them: `[2^exposure, gain r,
    /// gain g, gain b]`, `[saturation, 1 + contrast, 0, 0]`.
    pub fn uniforms(&self) -> Vec<f32> {
        let (t, n) = (self.temperature, self.tint);
        vec![
            libm::exp2f(self.exposure),
            1.0 + 0.1 * t + 0.05 * n,
            1.0 - 0.1 * n,
            1.0 - 0.1 * t + 0.05 * n,
            self.saturation,
            1.0 + self.contrast,
            0.0,
            0.0,
        ]
    }
}

/// The registry's range and default of `colorAdjust.<name>`: `(min, max, default)`.
fn spec(name: &str) -> (f64, f64, f64) {
    match find(&ScopeOf::Effect { kind: KIND }, name).map(|s| (&s.ty, &s.default)) {
        Ok((ParamType::Number { min, max }, DefaultValue::Number(n))) => (*min, *max, *n),
        other => unreachable!("colorAdjust.{name} is a number with a default: {other:?}"),
    }
}

pub(crate) fn build(e: &EffectPlan, _: &StageContext, _: &Resources) -> Result<Stage, LayerIssue> {
    let v = ColourAdjust::of(e);
    let passes = if v.is_identity() {
        Vec::new()
    } else {
        vec![StagePass::new(SHADER, v.uniforms())]
    };
    Ok(Stage {
        kind: StageKind::ColourAdjust,
        passes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The defaults here are the registry's, and their uniforms change nothing.
    #[test]
    fn defaults_are_the_registry_s() {
        let e = EffectPlan {
            id: "fx1".into(),
            kind: KIND.into(),
            params: Default::default(),
        };
        assert_eq!(ColourAdjust::of(&e), ColourAdjust::DEFAULT);
        assert!(ColourAdjust::DEFAULT.is_identity());
        assert_eq!(
            ColourAdjust::DEFAULT.uniforms(),
            [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0]
        );
    }

    /// `-0.0` is the default too: the values compare as numbers.
    #[test]
    fn negative_zero_is_identity() {
        let v = ColourAdjust {
            exposure: -0.0,
            contrast: -0.0,
            temperature: -0.0,
            tint: -0.0,
            ..ColourAdjust::DEFAULT
        };
        assert!(v.is_identity());
        assert!(
            !ColourAdjust {
                contrast: 0.5,
                ..ColourAdjust::DEFAULT
            }
            .is_identity()
        );
    }
}
