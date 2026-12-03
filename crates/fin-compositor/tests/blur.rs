//! `blur` (6D Task 11, Decision 8): a separable Gaussian with `σ = radius / 3` timeline pixels,
//! converted per axis to the stage input's pixels by `placement::axis_scale`, on premultiplied
//! values with the edge clamped; a half-width above 64 taps runs on a box mip of the input and
//! is sampled back by the layer pass. `radius = 0` is a pass-through, bit-exact. The GPU runs
//! the same taps (uniforms), within T1 of the reference.

use crate::common;

use std::collections::BTreeMap;

use common::chains::{effect, identity_cases};
use common::pictures::{Raster, Rasters, gradient, image_layer, plan, solid, square};
use fin_compositor::compare::{passes, t1};
use fin_compositor::placement::{axis_scale, place};
use fin_compositor::stages::blur::{MAX_HALF, axis_kernels, gauss};
use fin_compositor::stages::testing::BOXED;
use fin_compositor::stages::{PassOp, Resources, StageChain, StageContext};
use fin_compositor::{RgbaColour, reference};
use fin_core::eval::{EffectPlan, FramePlan, Layer, PlanValue};
use fin_core::{BlendMode, Resolution};
use fin_media::{Rotation, Size};

fn blur(radius: f64) -> EffectPlan {
    EffectPlan {
        params: BTreeMap::from([("radius".into(), PlanValue::Number(radius))]),
        ..effect("fxBlur", "blur")
    }
}

/// `plan` with a blur of `radius` after every layer's effects.
fn with_blur(p: &FramePlan, radius: f64) -> FramePlan {
    let mut p = p.clone();
    for l in &mut p.layers {
        l.effects.push(blur(radius));
    }
    p
}

fn rasters(pairs: Vec<(&str, Raster)>) -> Rasters {
    Rasters(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

fn layer(asset: &str) -> Layer {
    image_layer("i1", asset, BlendMode::Normal, 1.0, 1.0, [0.0, 0.0])
}

fn ctx(processed: Size, axis_scale: [f64; 2], input_level: u32) -> StageContext {
    StageContext {
        level: 0,
        processed,
        axis_scale,
        input_level,
        rotation: fin_media::Rotation::R0,
        part: None,
        frame: None,
    }
}

/// The chain the walk builds for `l` (its only picture `pic`) in `frame` at `out`.
fn chain_for(l: &Layer, pic: Size, frame: Resolution, out: Size) -> StageChain {
    let p = place(l, pic, pic, Rotation::R0, frame, out).unwrap();
    let (level, processed) = StageChain::processed_size(pic, p.level);
    let c = StageContext {
        level,
        processed,
        axis_scale: axis_scale(&p, processed),
        input_level: 0,
        rotation: fin_media::Rotation::R0,
        part: None,
        frame: None,
    };
    let (chain, issues) = StageChain::build(l, c, &Resources::default());
    assert!(issues.is_empty(), "{issues:?}");
    chain
}

fn taps_of(u: &[f32]) -> &[f32] {
    &u[4..4 + u[0] as usize]
}

/// The blur's cases both compositors render: a sharp gradient at two output sizes, a
/// non-uniformly scaled picture, a large radius (a box mip), an alpha square over white, a
/// blur after a stage one level down, and rotated layers at every kind of level.
fn blur_cases() -> Vec<(String, FramePlan, Rasters, Size)> {
    let mut out = Vec::new();
    let g = rasters(vec![("g", gradient(192, 108, 4))]);
    let scaled = with_blur(&plan(192, 108, vec![layer("g")]), 18.0);
    for o in [Size::new(192, 108), Size::new(96, 54)] {
        out.push((
            format!("gradient-{}", o.width),
            scaled.clone(),
            g.clone(),
            o,
        ));
    }
    let mut aniso = layer("s");
    aniso.transform.scale = [1.0, 0.5];
    aniso.effects = vec![blur(24.0)];
    out.push((
        "anisotropic".into(),
        plan(128, 128, vec![aniso]),
        rasters(vec![("s", square(32, 10, 20, [230, 140, 30, 255]))]),
        Size::new(128, 128),
    ));
    out.push((
        "large-radius".into(),
        with_blur(&plan(160, 160, vec![layer("b")]), 200.0),
        rasters(vec![("b", checker(160, 40))]),
        Size::new(160, 160),
    ));
    let mut top = layer("sq");
    top.effects = vec![blur(12.0)];
    out.push((
        "alpha-over-white".into(),
        plan(64, 64, vec![layer("w"), top]),
        rasters(vec![
            ("w", solid(64, 64, [255; 4], RgbaColour::Rec709Encoded)),
            ("sq", square(64, 20, 44, [255; 4])),
        ]),
        Size::new(64, 64),
    ));
    let mut boxed = layer("g");
    boxed.effects = vec![effect("fxBox", BOXED), blur(9.0), blur(150.0)];
    out.push((
        "after-box".into(),
        plan(192, 108, vec![boxed]),
        g,
        Size::new(192, 108),
    ));
    for (name, p, r, o) in identity_cases() {
        out.push((format!("blur-{name}"), with_blur(&p, 10.0), r, o));
    }
    out
}

/// An opaque checker of `cell`-pixel cells (two colours) on a `w × w` raster.
fn checker(w: u32, cell: u32) -> Raster {
    let mut data = Vec::with_capacity((w * w * 4) as usize);
    for y in 0..w {
        for x in 0..w {
            let on = (x / cell + y / cell).is_multiple_of(2);
            data.extend(if on {
                [240, 200, 20, 255]
            } else {
                [20, 60, 180, 255]
            });
        }
    }
    Raster {
        size: Size::new(w, w),
        data,
        colour: RgbaColour::Rec709Encoded,
    }
}

/// `radius = 0` builds no pass, and every case renders exactly what it renders without the
/// blur (skips included).
#[test]
fn radius_zero_bit_exact() {
    let frame = Resolution {
        width: 64,
        height: 64,
    };
    let mut l = layer("x");
    l.effects = vec![blur(0.0)];
    let chain = chain_for(&l, Size::new(64, 64), frame, Size::new(64, 64));
    assert!(chain.stages.iter().all(|s| s.passes.is_empty()));
    assert_eq!(chain.level_delta(), 0);
    for (name, p, r, o) in blur_cases() {
        let mut plain = p.clone();
        for l in &mut plain.layers {
            l.effects.retain(|e| e.kind != "blur");
        }
        let zero = with_blur(&plain, 0.0);
        let want = reference::render(&plain, &mut r.clone(), o);
        let got = reference::render(&zero, &mut r.clone(), o);
        assert_eq!(got.skipped, want.skipped, "{name}");
        assert!(got.rgba8 == want.rgba8, "{name}: radius 0 changes nothing");
    }
}

/// The taps (centre first) sum to 1 over both sides, fall away from the centre, are never
/// more than 65, and blur a mirror-symmetric picture into a mirror-symmetric one.
#[test]
fn kernel_sums_to_one_and_symmetric() {
    for sigma in [0.2, 0.4, 1.0, 2.5, 10.0, 21.3, 21.4, 40.0, 66.7, 300.0] {
        let k = gauss(sigma);
        assert!(k.taps.len() <= MAX_HALF as usize + 1, "{sigma}");
        let sum: f64 =
            f64::from(k.taps[0]) + k.taps[1..].iter().map(|&t| 2.0 * f64::from(t)).sum::<f64>();
        assert!((sum - 1.0).abs() < 1e-6, "{sigma}: {sum}");
        assert!(k.taps.windows(2).all(|w| w[1] <= w[0]), "{sigma}");
        assert!(k.taps.iter().all(|&t| t >= 0.0), "{sigma}");
    }
    let p = with_blur(&plan(33, 33, vec![layer("s")]), 9.0);
    let r = rasters(vec![("s", square(33, 10, 23, [250, 90, 10, 255]))]);
    let got = reference::render(&p, &mut r.clone(), Size::new(33, 33)).rgba8;
    let px = |x: usize, y: usize| &got[(y * 33 + x) * 4..(y * 33 + x) * 4 + 4];
    for y in 0..33 {
        for x in 0..33 {
            assert_eq!(px(x, y), px(32 - x, y), "({x}, {y}) mirrored in x");
            assert_eq!(px(x, y), px(x, 32 - y), "({x}, {y}) mirrored in y");
        }
    }
    assert!(
        px(16, 10)[0] < 250 && px(16, 10)[0] > 100,
        "{:?}",
        px(16, 10)
    );
}

/// `σ = radius / 3` timeline pixels, divided per axis by the axis scale (and by `2^input_level`
/// below `ℓ`); the weights are `exp(−x²/2σ²)` normalised, carried in the passes' uniforms.
#[test]
fn sigma_is_radius_over_three() {
    let size = Size::new(200, 200);
    let [x, y] = axis_kernels(30.0, &ctx(size, [1.0, 1.0], 0)).unwrap();
    assert_eq!(x, gauss(10.0));
    assert_eq!(y, gauss(10.0));
    assert_eq!(x.taps.len(), 31);
    for (i, &t) in x.taps.iter().enumerate() {
        let want = libm::exp(-((i * i) as f64) / 200.0);
        let got = f64::from(t) / f64::from(x.taps[0]);
        assert!((got - want).abs() < 1e-5, "{i}: {got} {want}");
    }
    let [x, y] = axis_kernels(30.0, &ctx(size, [2.0, 0.5], 0)).unwrap();
    assert_eq!((x, y), (gauss(5.0), gauss(20.0)));
    let [x, y] = axis_kernels(30.0, &ctx(size, [1.0, 1.0], 1)).unwrap();
    assert_eq!((x, y), (gauss(5.0), gauss(5.0)));
    assert!(axis_kernels(0.0, &ctx(size, [1.0, 1.0], 0)).is_none());
    assert!(axis_kernels(-3.0, &ctx(size, [1.0, 1.0], 0)).is_none());
    // Through the stage table: one horizontal and one vertical pass with those taps.
    let frame = Resolution {
        width: 200,
        height: 200,
    };
    let mut l = layer("x");
    l.effects = vec![blur(30.0)];
    let chain = chain_for(&l, size, frame, Size::new(200, 200));
    let passes = &chain.stages[0].passes;
    assert_eq!(passes.len(), 2);
    let entries: Vec<_> = passes.iter().map(|p| p.shader().unwrap().entry).collect();
    assert_eq!(entries, ["fs_blur_h", "fs_blur_v"]);
    for p in passes {
        assert_eq!(taps_of(&p.uniforms), &gauss(10.0).taps[..]);
        assert_eq!(p.uniforms.len() % 4, 0);
    }
}

/// The same plan at full and half output size: the half-size render (processed one level
/// down, σ halved in its pixels) equals the full render's 2 × 2 box within T1.
#[test]
fn blur_scales_with_output() {
    let p = with_blur(&plan(192, 108, vec![layer("g")]), 18.0);
    let r = rasters(vec![("g", gradient(192, 108, 4))]);
    let full = reference::render(&p, &mut r.clone(), Size::new(192, 108)).rgba8;
    let half = reference::render(&p, &mut r.clone(), Size::new(96, 54)).rgba8;
    let mut boxed = Vec::with_capacity(half.len());
    for y in 0..54 {
        for x in 0..96 {
            for k in 0..4 {
                let at = |dx: usize, dy: usize| {
                    u32::from(full[((2 * y + dy) * 192 + 2 * x + dx) * 4 + k])
                };
                boxed.push(((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8);
            }
        }
    }
    let m = t1(&boxed, &half);
    eprintln!("half vs boxed full: {m:?}");
    assert!(passes(&m), "{m:?}");
    let unblurred = reference::render(
        &plan(192, 108, vec![layer("g")]),
        &mut r.clone(),
        Size::new(192, 108),
    );
    assert!(!passes(&t1(&unblurred.rgba8, &full)), "the blur shows");
}

/// The width (in output pixels) of the 10 %–90 % ramp of `line` (red channel, rising or
/// falling).
fn ramp_width(line: &[u8]) -> usize {
    let (lo, hi) = (
        line.iter().min().copied().unwrap(),
        line.iter().max().copied().unwrap(),
    );
    let span = f64::from(hi - lo);
    line.iter()
        .filter(|&&v| {
            let t = f64::from(v - lo) / span;
            t > 0.1 && t < 0.9
        })
        .count()
}

/// A 32 × 32 picture contained in a 128 × 128 frame (4 frame pixels a texel), scaled
/// `[1, 0.5]`: by hand, `axis_scale` is `[4, 2]`, so radius 24 (σ 8 timeline px) is σ 2 texels
/// along x and 4 along y, and an edge blurs to the same width on screen along both axes.
#[test]
fn blur_anisotropic_under_nonuniform_scale() {
    let frame = Resolution {
        width: 128,
        height: 128,
    };
    let (pic, out) = (Size::new(32, 32), Size::new(128, 128));
    let mut l = layer("s");
    l.transform.scale = [1.0, 0.5];
    l.effects = vec![blur(24.0)];
    let p = place(&l, pic, pic, Rotation::R0, frame, out).unwrap();
    let [sx, sy] = axis_scale(&p, pic);
    assert!(
        (sx - 4.0).abs() < 1e-9 && (sy - 2.0).abs() < 1e-9,
        "{sx} {sy}"
    );
    let chain = chain_for(&l, pic, frame, out);
    let passes = &chain.stages[0].passes;
    assert_eq!(taps_of(&passes[0].uniforms), &gauss(2.0).taps[..]);
    assert_eq!(taps_of(&passes[1].uniforms), &gauss(4.0).taps[..]);
    assert_eq!((gauss(2.0).taps.len(), gauss(4.0).taps.len()), (7, 13));
    // An edge across x (left half white) and one across y (top half white).
    let half = |vertical: bool| {
        let mut data = Vec::new();
        for y in 0..32u32 {
            for x in 0..32u32 {
                let on = if vertical { x < 16 } else { y < 16 };
                data.extend(if on { [255; 4] } else { [0, 0, 0, 255] });
            }
        }
        Raster {
            size: pic,
            data,
            colour: RgbaColour::Rec709Encoded,
        }
    };
    let mut widths = Vec::new();
    for vertical in [true, false] {
        let r = rasters(vec![("s", half(vertical))]);
        let img = reference::render(&plan(128, 128, vec![l.clone()]), &mut r.clone(), out).rgba8;
        let red = |x: usize, y: usize| img[(y * 128 + x) * 4];
        let line: Vec<u8> = if vertical {
            (0..128).map(|x| red(x, 64)).collect()
        } else {
            (32..96).map(|y| red(64, y)).collect()
        };
        widths.push(ramp_width(&line) as f64);
    }
    // 10 %–90 % of a Gaussian edge is 2.56σ: σ 8 output px on both axes, about 20 px.
    assert!(
        (widths[0] - widths[1]).abs() <= 0.15 * widths[0],
        "{widths:?}"
    );
    assert!((15.0..=26.0).contains(&widths[0]), "{widths:?}");
}

/// A separable Gaussian of `img` (`w × h` premultiplied RGBA in `f64`) with `σ` and half-width
/// `⌈3σ⌉`, the edge clamped: the brute-force full-resolution blur.
fn brute_blur(img: &[[f64; 4]], w: usize, h: usize, sigma: f64) -> Vec<[f64; 4]> {
    let half = (3.0 * sigma).ceil() as isize;
    let wts: Vec<f64> = (-half..=half)
        .map(|x| libm::exp(-((x * x) as f64) / (2.0 * sigma * sigma)))
        .collect();
    let sum: f64 = wts.iter().sum();
    let pass = |src: &[[f64; 4]], dx: isize, dy: isize| {
        let mut out = vec![[0.0; 4]; w * h];
        for y in 0..h as isize {
            for x in 0..w as isize {
                let mut acc = [0.0; 4];
                for (i, wt) in (-half..=half).zip(&wts) {
                    let sx = (x + i * dx).clamp(0, w as isize - 1) as usize;
                    let sy = (y + i * dy).clamp(0, h as isize - 1) as usize;
                    for k in 0..4 {
                        acc[k] += src[sy * w + sx][k] * wt / sum;
                    }
                }
                out[y as usize * w + x as usize] = acc;
            }
        }
        out
    };
    pass(&pass(img, 1, 0), 0, 1)
}

/// Radius 200 at 4K is σ 66.7 px, half-width 201: run at level 2 (two box-downs, 65 taps at
/// most), and the chain ends two levels down. Rendered, it is within a looser bound than T1
/// of the brute-force full-resolution Gaussian (PSNR ≥ 40 dB: the box mip and the bilinear
/// sample back are not a Gaussian).
#[test]
fn large_radius_uses_mip_level() {
    let uhd = Size::new(3840, 2160);
    let [x, y] = axis_kernels(200.0, &ctx(uhd, [1.0, 1.0], 0)).unwrap();
    assert!(x.level >= 2 && x.level == y.level, "{x:?}");
    assert!(x.taps.len() <= MAX_HALF as usize + 1);
    assert_eq!(gauss(200.0 / 3.0).level, 2);
    let frame = Resolution {
        width: 3840,
        height: 2160,
    };
    let mut l = layer("x");
    l.effects = vec![blur(200.0)];
    let chain = chain_for(&l, uhd, frame, uhd);
    let ops: Vec<_> = chain.stages[0].passes.iter().map(|p| p.op).collect();
    assert!(
        matches!(
            ops[..],
            [
                PassOp::BoxDown,
                PassOp::BoxDown,
                PassOp::Shader(_),
                PassOp::Shader(_)
            ]
        ),
        "{ops:?}"
    );
    assert_eq!(chain.level_delta(), 2);
    // Rendered small: 160 × 160 at 1:1, the same σ, so the same level 2.
    let n = 160usize;
    let pic = checker(n as u32, 40);
    let p = with_blur(&plan(160, 160, vec![layer("b")]), 200.0);
    let got = reference::render(
        &p,
        &mut rasters(vec![("b", pic.clone())]),
        Size::new(160, 160),
    );
    assert!(got.skipped.is_empty());
    let img: Vec<[f64; 4]> = pic
        .data
        .chunks(4)
        .map(|c| [0, 1, 2, 3].map(|k| f64::from(c[k]) / 255.0))
        .collect();
    let want: Vec<u8> = brute_blur(&img, n, n, 200.0 / 3.0)
        .iter()
        .flat_map(|p| [p[0], p[1], p[2], 1.0].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8))
        .collect();
    let m = t1(&want, &got.rgba8);
    eprintln!("level 2 vs brute force: {m:?}");
    assert!(m.psnr >= 40.0, "{m:?}");
}

/// On premultiplied values with the edge clamped: an opaque picture filling the frame stays
/// its colour up to the edge, and a white square fading into transparency over white stays
/// white (straight colour blurred with transparent black would darken it).
#[test]
fn edge_clamped_not_darkened() {
    let colour = [200, 120, 40, 255];
    let p = with_blur(&plan(48, 32, vec![layer("c")]), 30.0);
    let r = rasters(vec![(
        "c",
        solid(48, 32, colour, RgbaColour::Rec709Encoded),
    )]);
    let got = reference::render(&p, &mut r.clone(), Size::new(48, 32)).rgba8;
    let want = reference::render(
        &plan(48, 32, vec![layer("c")]),
        &mut r.clone(),
        Size::new(48, 32),
    )
    .rgba8;
    assert!(
        got.iter().zip(&want).all(|(a, b)| a.abs_diff(*b) <= 1),
        "opaque edges kept"
    );
    let mut top = layer("sq");
    top.effects = vec![blur(12.0)];
    let r = rasters(vec![
        ("w", solid(64, 64, [255; 4], RgbaColour::Rec709Encoded)),
        ("sq", square(64, 20, 44, [255; 4])),
    ]);
    let got = reference::render(
        &plan(64, 64, vec![layer("w"), top.clone()]),
        &mut r.clone(),
        Size::new(64, 64),
    )
    .rgba8;
    assert!(got.iter().all(|&v| v >= 254), "not darkened");
    let alone =
        reference::render(&plan(64, 64, vec![top]), &mut r.clone(), Size::new(64, 64)).rgba8;
    let soft = alone
        .chunks(4)
        .filter(|p| (10..245).contains(&p[0]))
        .count();
    assert!(
        soft > 200,
        "the square's edge is blurred ({soft} soft pixels)"
    );
}

#[cfg(not(target_os = "wasi"))]
mod gpu {
    use super::*;
    use fin_compositor::{AdapterChoice, Compositor, Gpu, Stage};

    fn gpu() -> Option<Gpu> {
        let choice = AdapterChoice::from_env().expect("FIN_GPU");
        match Gpu::new(choice) {
            Ok(g) => Some(g),
            Err(e) => {
                assert!(
                    std::env::var("FIN_REQUIRE_GPU").as_deref() != Ok("1"),
                    "FIN_REQUIRE_GPU=1 but there is no adapter for {choice:?}: {e}"
                );
                eprintln!("notice: no GPU adapter for {choice:?}, skipping ({e})");
                None
            }
        }
    }

    /// Every blur case on the GPU is within T1 of the reference, and `radius = 0` renders
    /// exactly what no blur renders there too.
    #[test]
    fn blur_within_t1() {
        let Some(gpu) = gpu() else { return };
        let mut c = Compositor::new(&gpu);
        let mut failed = Vec::new();
        for (name, p, r, o) in blur_cases() {
            let want = reference::render(&p, &mut r.clone(), o);
            let got = c.render(&gpu, &p, &mut r.clone(), o).unwrap();
            assert_eq!(got.skipped, want.skipped, "{name}");
            let m = t1(&want.rgba8, &got.rgba8);
            eprintln!("{name}: {m:?}");
            if !passes(&m) {
                failed.push((name.clone(), m));
            }
            let mut plain = p.clone();
            for l in &mut plain.layers {
                l.effects.retain(|e| e.kind != "blur");
            }
            let a = c.render(&gpu, &plain, &mut r.clone(), o).unwrap();
            let b = c
                .render(&gpu, &with_blur(&plain, 0.0), &mut r.clone(), o)
                .unwrap();
            assert!(
                a.rgba8 == b.rgba8,
                "{name}: radius 0 changes nothing on the GPU"
            );
        }
        assert!(
            failed.is_empty(),
            "outside T1 on {:?}: {failed:?}",
            gpu.info()
        );
        let stages = c.pipeline_stages();
        for entry in ["fs_blur_h", "fs_blur_v"] {
            assert!(
                stages
                    .iter()
                    .any(|s| matches!(s, Stage::Effect(sh) if sh.entry == entry)),
                "{entry} in {stages:?}"
            );
        }
    }
}
