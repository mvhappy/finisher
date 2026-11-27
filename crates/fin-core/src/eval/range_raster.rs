//! A Lottie graphic's raster bound over a range (6E Task 19): the supremum `S` of its
//! transform's larger `|scale|` over the part of it the range shows, from its keyframes alone
//! (no frame is evaluated), with its `fit` and its timeline's resolution, so an export
//! preflight can check the template at the size class its raster can reach (the worker's
//! raster is `ladder_size(intrinsic, fit × S × out)`, `fin_media::layer_box`).
//!
//! `S` is the largest of: the static value when there are no keyframes; the first key's value
//! when the span starts at or before it, the last's when it ends after it (each holds); and
//! for each keyframe segment `a → b` that meets the span, the extremes of the value over the
//! whole segment: a hold contributes `a`; a linear segment its two ends; a `cubic-bezier`
//! segment `a + (b − a)·y(s)` at `s = 0`, `s = 1` and at each root of `y'(s) = 0` inside
//! (0, 1), since its `y1`/`y2` may overshoot (±100). A value that is not a `vec2` (or a
//! segment whose ends are not both one) is the static value, as `interpolate` resolves it.
//! A segment only partly in the span counts whole, so `S` is an upper bound.
//!
//! The bound is carried as an integer ([`SCALE_UNIT`] per unit, rounded up) so the facts keep
//! `Eq` and their digest.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::eval::interp::bezier_y_extremes;
use crate::model::{Fit, Interp, Item, ParamValue, Resolution};
use crate::time::Rational;

/// [`RangeRaster::scale`]'s unit: millionths.
pub const SCALE_UNIT: u64 = 1_000_000;

/// A graphic item's raster facts over the range (see the module docs).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RangeRaster {
    /// `S` in [`SCALE_UNIT`]s, rounded up: the largest `max(|sx|, |sy|)` of its transform's
    /// scale over the span, through every visit in the range.
    pub scale: u64,
    pub fit: Fit,
    /// The resolution of the timeline the item is on (its frame).
    pub resolution: Resolution,
    /// The item is on a nested timeline (drawn into a group's target, not the output);
    /// omitted when false.
    #[serde(default, skip_serializing_if = "is_false")]
    pub nested: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

impl RangeRaster {
    /// `S` as a number.
    pub fn scale(&self) -> f64 {
        self.scale as f64 / SCALE_UNIT as f64
    }
}

/// `s` in [`SCALE_UNIT`]s, rounded up (a value past `u64` is its maximum).
pub fn scale_units(s: f64) -> u64 {
    let units = (s * SCALE_UNIT as f64).ceil();
    if units.is_nan() || units <= 0.0 {
        0
    } else if units >= u64::MAX as f64 {
        u64::MAX
    } else {
        units as u64
    }
}

/// `S` of `item` over its local times `[la, lb)` (see the module docs).
pub fn scale_bound(item: &Item, la: Rational, lb: Rational) -> f64 {
    let base = item.common.transform.scale;
    let larger = |v: [f64; 2]| v[0].abs().max(v[1].abs());
    let Some(kfs) = item
        .common
        .keyframes
        .get("transform.scale")
        .filter(|k| !k.is_empty())
    else {
        return larger(base);
    };
    let mut kfs = kfs.clone();
    kfs.sort_by_key(|k| k.at);
    let value = |v: &ParamValue| match v {
        ParamValue::Vec2(v) => Some(*v),
        _ => None,
    };
    let resolved = |v: &ParamValue| value(v).unwrap_or(base);
    let mut s: f64 = 0.0;
    let (first, last) = (&kfs[0], &kfs[kfs.len() - 1]);
    if la <= first.at {
        s = s.max(larger(resolved(&first.value)));
    }
    if lb > last.at {
        s = s.max(larger(resolved(&last.value)));
    }
    for pair in kfs.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        if !(a.at < lb && b.at > la) {
            continue;
        }
        let (va, vb) = match (value(&a.value), value(&b.value)) {
            (Some(va), Some(vb)) => (va, vb),
            _ => {
                s = s.max(larger(resolved(&a.value)));
                continue;
            }
        };
        let ys: Vec<f64> = match a.interp {
            Interp::Hold => vec![0.0],
            Interp::Linear => vec![0.0, 1.0],
            Interp::Bezier { y1, y2, .. } => bezier_y_extremes(y1, y2),
        };
        for y in ys {
            let at = |k: usize| va[k] + (vb[k] - va[k]) * y;
            s = s.max(larger([at(0), at(1)]));
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Keyframe;

    fn item(kfs: Vec<Keyframe>) -> Item {
        let mut i = Item {
            id: "g1".into(),
            start: Rational::zero(),
            duration: Rational::from_int(4),
            body: crate::model::ItemBody::Graphic {
                asset: "t1".into(),
                slots: Default::default(),
                source_in: Rational::zero(),
            },
            common: crate::model::Common::default(),
        };
        i.common.keyframes.insert("transform.scale".into(), kfs);
        i
    }

    fn kf(at: i64, v: f64, interp: Interp) -> Keyframe {
        Keyframe {
            id: format!("k{at}"),
            at: Rational::from_int(at),
            value: ParamValue::Vec2([v, v]),
            interp,
        }
    }

    #[test]
    fn a_bezier_overshoot_is_its_peak_not_its_ends() {
        let ease = Interp::Bezier {
            x1: 0.3,
            y1: 3.0,
            x2: 0.7,
            y2: 1.0,
        };
        let i = item(vec![kf(0, 1.0, ease), kf(2, 2.0, Interp::Linear)]);
        let s = scale_bound(&i, Rational::zero(), Rational::from_int(4));
        // y(s) = 9s − 15s² + 7s³ peaks at s = 3/7 (y'(s) = 21s² − 30s + 9): y = 81/49, so
        // 1 + 81/49 = 130/49 ≈ 2.653, past both ends.
        assert!((s - 130.0 / 49.0).abs() < 1e-9, "{s}");
        assert!(s > 2.0);
        // A span after the segment sees only the last value held.
        let late = scale_bound(&i, Rational::from_int(3), Rational::from_int(4));
        assert_eq!(late, 2.0);
    }

    #[test]
    fn units_round_up() {
        assert_eq!(scale_units(1.0), SCALE_UNIT);
        assert_eq!(scale_units(1.000_000_1), SCALE_UNIT + 1);
        assert_eq!(scale_units(-1.0), 0);
    }
}
