//! The raster ladder (6D plan Decisions 3 and 13): the size an SVG or Lottie picture is
//! rasterised at, quantised up to steps of 1.1× so a re-raster happens only when the effective
//! scale changes by more than 10 % (spec §11.2). One function shared by `fin-graphics` and the
//! worker, a pure function of the plan, so both compositors see the same size. A hashed render
//! path: transcendentals go through the pinned `libm`.

use crate::info::Size;

/// The largest raster side a Lottie template is drawn at (6D Decision 13): the one definition
/// the worker and the browser (`fin_graphics::lottie::plan`, which re-exports it) and the export
/// preflight's template bound (`export::template_sides`, 6E Task 19) share. (An SVG's is
/// `fin_graphics::svg::MAX_RASTER_SIDE`.)
pub const TEMPLATE_MAX_RASTER_SIDE: u32 = 8192;

/// The raster size of a Lottie template of `intrinsic` size drawn at `scale` (its effective
/// scale in the output, `layer_box::effective_scale`): the [`ladder_size`], at most
/// [`TEMPLATE_MAX_RASTER_SIDE`] a side. Re-exported as `fin_graphics::lottie::plan::raster_size`.
pub fn template_raster_size(intrinsic: Size, scale: f64) -> Size {
    ladder_size(intrinsic, scale, TEMPLATE_MAX_RASTER_SIDE)
}

/// The ladder's step.
const STEP: f64 = 1.1;

/// The raster size of a picture of `intrinsic` size drawn at `scale`: `n = ⌈log(scale) /
/// log(1.1)⌉` and `⌈intrinsic × 1.1ⁿ⌉` per axis, each between 1 and `max` (a `max` of 0
/// counts as 1). A `scale` that is not above 0 (or is NaN) has no step and gives 1 × 1.
pub fn ladder_size(intrinsic: Size, scale: f64, max: u32) -> Size {
    let max = f64::from(max.max(1));
    if scale.is_nan() || scale <= 0.0 {
        return Size::new(1, 1);
    }
    let n = (libm::log(scale) / libm::log(STEP)).ceil();
    let factor = libm::pow(STEP, n);
    // `max` before `min`: NaN (0 × ∞) becomes 1.
    let axis = |v: u32| (f64::from(v) * factor).ceil().max(1.0).min(max) as u32;
    Size::new(axis(intrinsic.width), axis(intrinsic.height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_one_keeps_the_intrinsic_size() {
        assert_eq!(
            ladder_size(Size::new(100, 50), 1.0, 4096),
            Size::new(100, 50)
        );
    }

    #[test]
    fn any_scale_in_one_step_gives_one_size() {
        let want = ladder_size(Size::new(100, 50), 1.1, 4096);
        for i in 1..=1000 {
            let scale = 1.0 + 0.1 * i as f64 / 1000.0;
            assert_eq!(
                ladder_size(Size::new(100, 50), scale, 4096),
                want,
                "scale {scale}"
            );
        }
        // One step up: ⌈100 × 1.1⌉ (110.00000000000001 in f64) and ⌈50 × 1.1⌉.
        assert_eq!(want, Size::new(111, 56));
        assert_ne!(ladder_size(Size::new(100, 50), 1.1001, 4096), want);
    }

    #[test]
    fn scales_below_one_step_down() {
        // n = ⌈log(0.5)/log(1.1)⌉ = ⌈−7.27⌉ = −7: 1.1⁻⁷ ≈ 0.5132.
        assert_eq!(
            ladder_size(Size::new(1000, 100), 0.5, 4096),
            Size::new(514, 52)
        );
        // Any scale in (1.1⁻¹, 1] is one step: the intrinsic size.
        assert_eq!(
            ladder_size(Size::new(100, 50), 0.95, 4096),
            Size::new(100, 50)
        );
    }

    #[test]
    fn sizes_stay_between_one_and_max() {
        assert_eq!(ladder_size(Size::new(100, 50), 1e-9, 4096), Size::new(1, 1));
        assert_eq!(
            ladder_size(Size::new(100, 50), 1e9, 4096),
            Size::new(4096, 4096)
        );
        assert_eq!(
            ladder_size(Size::new(100, 50), f64::INFINITY, 300),
            Size::new(300, 300)
        );
        assert_eq!(ladder_size(Size::new(0, 0), 1.0, 4096), Size::new(1, 1));
        assert_eq!(ladder_size(Size::new(100, 50), 1.0, 0), Size::new(1, 1));
    }

    #[test]
    fn scales_not_above_zero_give_one_pixel() {
        for scale in [0.0, -1.0, f64::NAN, f64::NEG_INFINITY] {
            assert_eq!(
                ladder_size(Size::new(100, 50), scale, 4096),
                Size::new(1, 1)
            );
        }
    }

    #[test]
    fn deterministic() {
        for i in 0..2000 {
            let scale = 0.01 + i as f64 * 0.0137;
            let a = ladder_size(Size::new(1920, 1080), scale, 8192);
            let b = ladder_size(Size::new(1920, 1080), scale, 8192);
            assert_eq!(a, b);
            // Monotonic in scale.
            let c = ladder_size(Size::new(1920, 1080), scale + 0.0137, 8192);
            assert!(c.width >= a.width && c.height >= a.height, "scale {scale}");
        }
    }
}
