//! `.cube` LUTs (6D Task 10, Decision 7): the parser (`lut_cube`), and the `lut` stage in both
//! compositors: straight display-encoded colour mapped from the domain to `[0, size − 1]`,
//! trilinear over the 8 corners, mixed with the input by `intensity`, alpha kept.

mod common;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::Arc;

use common::chains::asset_effect;
use common::pictures::{Raster, Rasters, gradient, image_layer, opaque_ramp, plan, solid};
use fin_compositor::f16::f16_round;
use fin_compositor::lut_cube::parse_cube;
#[cfg(not(target_os = "wasi"))]
use fin_compositor::{AdapterChoice, Compositor, Gpu};
use fin_compositor::{LayerIssue, Lut3d, Picture, PictureProvider, RgbaColour, reference};
use fin_core::BlendMode;
use fin_core::eval::{FramePlan, Layer, PlanValue};
use fin_media::Size;
use serde_json::json;

/// The `.cube` text of the table `f(r, g, b)` at `size`, red fastest.
fn cube(size: u32, f: impl Fn(f64, f64, f64) -> [f64; 3]) -> String {
    let mut s = format!("LUT_3D_SIZE {size}\n");
    let n = f64::from(size - 1);
    for b in 0..size {
        for g in 0..size {
            for r in 0..size {
                let v = f(f64::from(r) / n, f64::from(g) / n, f64::from(b) / n);
                writeln!(s, "{:.6} {:.6} {:.6}", v[0], v[1], v[2]).unwrap();
            }
        }
    }
    s
}

fn identity(size: u32) -> String {
    cube(size, |r, g, b| [r, g, b])
}

/// The `LUT_INVALID` details of a refused `.cube`.
fn refused(text: &str) -> serde_json::Value {
    let e = parse_cube(text).expect_err("refused");
    assert_eq!(e.code, "LUT_INVALID", "{e:?}");
    e.details
}

#[test]
fn parse_identity_cube_17() {
    let lut = parse_cube(&identity(17)).unwrap();
    assert_eq!(lut.size, 17);
    assert_eq!(lut.domain, [[0.0; 3], [1.0; 3]]);
    assert_eq!(lut.table.len(), 17 * 17 * 17);
    // Red fastest, then green, then blue.
    let at = |r: usize, g: usize, b: usize| lut.table[r + g * 17 + b * 17 * 17];
    assert_eq!(at(0, 0, 0), [0.0; 3]);
    assert_eq!(at(16, 16, 16), [1.0; 3]);
    assert_eq!(at(16, 0, 0), [1.0, 0.0, 0.0]);
    assert_eq!(at(0, 16, 0), [0.0, 1.0, 0.0]);
    assert_eq!(at(0, 0, 16), [0.0, 0.0, 1.0]);
    assert_eq!(at(4, 8, 12), [0.25, 0.5, 0.75]);
    // Every value is rounded through `f16` at parse time.
    let third = lut.table[1][0];
    assert_eq!(third, f16_round(0.0625));
    assert!(
        lut.table
            .iter()
            .flatten()
            .all(|&v| f16_round(v).to_bits() == v.to_bits())
    );
    let odd = parse_cube(&("LUT_3D_SIZE 2\n".to_string() + &"0.1 0.2 0.3\n".repeat(8))).unwrap();
    assert_eq!(
        odd.table[0],
        [f16_round(0.1), f16_round(0.2), f16_round(0.3)]
    );
    assert_ne!(odd.table[0][0], 0.1);
}

#[test]
fn parse_domain_and_title() {
    let text = "# made by hand\n\
                TITLE \"Warm # look\"\n\
                \n\
                DOMAIN_MIN -0.5 0 0.25\n\
                DOMAIN_MAX 1.5 1 0.75 # trailing comment\n\
                LUT_3D_SIZE 2\n\
                # the table\n"
        .to_string()
        + &"0 0.5 1\n".repeat(4)
        + "\n"
        + &"1 0.5 0\n".repeat(4);
    let lut = parse_cube(&text).unwrap();
    assert_eq!(lut.size, 2);
    assert_eq!(lut.domain, [[-0.5, 0.0, 0.25], [1.5, 1.0, 0.75]]);
    assert_eq!(lut.table[0], [0.0, 0.5, 1.0]);
    assert_eq!(lut.table[7], [1.0, 0.5, 0.0]);
    // Windows line ends and keywords after the size are fine too.
    let crlf = "LUT_3D_SIZE 2\r\nTITLE \"x\"\r\n".to_string() + &"0 0 0\r\n".repeat(8);
    assert_eq!(parse_cube(&crlf).unwrap().table.len(), 8);
    // A domain that is not ordered, or not finite, is refused on its line.
    let bad =
        "DOMAIN_MIN 0 0 0\nDOMAIN_MAX 1 0 1\nLUT_3D_SIZE 2\n".to_string() + &"0 0 0\n".repeat(8);
    assert_eq!(refused(&bad), json!({ "line": 2, "reason": "domain" }));
    let bad = "DOMAIN_MIN 0 nan 0\nLUT_3D_SIZE 2\n".to_string() + &"0 0 0\n".repeat(8);
    assert_eq!(refused(&bad), json!({ "line": 1, "reason": "domain" }));
    // An unquoted title, an unknown keyword or a short row is a syntax error on its line.
    let bad = "TITLE warm\nLUT_3D_SIZE 2\n".to_string() + &"0 0 0\n".repeat(8);
    assert_eq!(refused(&bad)["line"], 1);
    let bad = "LUT_3D_SIZE 2\nLUT_3D_BOGUS 0 1\n".to_string() + &"0 0 0\n".repeat(8);
    assert_eq!(
        refused(&bad),
        json!({ "line": 2, "reason": "keyword", "keyword": "LUT_3D_BOGUS" })
    );
    let bad = "LUT_3D_SIZE 2\n0 0\n".to_string() + &"0 0 0\n".repeat(7);
    assert_eq!(refused(&bad), json!({ "line": 2, "reason": "syntax" }));
}

#[test]
fn one_d_refused() {
    let text = "LUT_1D_SIZE 4\n".to_string() + &"0 0 0\n".repeat(4);
    assert_eq!(
        refused(&text),
        json!({ "line": 1, "reason": "oneDimensional" })
    );
}

#[test]
fn row_count_mismatch_line() {
    // One row too many: the extra row's line.
    let text = identity(2) + "0 0 0\n";
    assert_eq!(refused(&text), json!({ "line": 10, "reason": "rowCount" }));
    // One too few: the line after the last.
    let mut short: Vec<&str> = Vec::new();
    let full = identity(2);
    short.extend(full.lines().take(8));
    assert_eq!(
        refused(&short.join("\n")),
        json!({ "line": 9, "reason": "rowCount" })
    );
    // A table before its size, or no size at all.
    assert_eq!(
        refused("0 0 0\nLUT_3D_SIZE 2\n"),
        json!({ "line": 1, "reason": "noSize" })
    );
    assert_eq!(
        refused("TITLE \"t\"\n"),
        json!({ "line": 2, "reason": "noSize" })
    );
    assert_eq!(refused(""), json!({ "line": 1, "reason": "noSize" }));
}

#[test]
fn non_finite_refused() {
    for v in ["nan", "inf", "-inf", "1e40", "70000", "NaN", "infinity"] {
        let text = "LUT_3D_SIZE 2\n".to_string()
            + &"0 0 0\n".repeat(3)
            + &format!("0 {v} 0\n")
            + &"0 0 0\n".repeat(4);
        assert_eq!(
            refused(&text),
            json!({ "line": 5, "reason": "nonFinite" }),
            "{v}"
        );
    }
    let text = "LUT_3D_SIZE 2\n".to_string() + &"0 0 x\n".repeat(8);
    assert_eq!(refused(&text), json!({ "line": 2, "reason": "syntax" }));
}

#[test]
fn size_bounds() {
    for n in ["1", "66", "0", "-2", "2.5", "x", "100000000000"] {
        let text = format!("LUT_3D_SIZE {n}\n0 0 0\n");
        assert_eq!(
            refused(&text),
            json!({ "line": 1, "reason": "size" }),
            "{n}"
        );
    }
    assert_eq!(parse_cube(&identity(2)).unwrap().size, 2);
    let big = parse_cube(&identity(65)).unwrap();
    assert_eq!((big.size, big.table.len()), (65, 65 * 65 * 65));
    let twice = "LUT_3D_SIZE 2\nLUT_3D_SIZE 2\n".to_string() + &"0 0 0\n".repeat(8);
    assert_eq!(refused(&twice), json!({ "line": 2, "reason": "duplicate" }));
}

/// Image layers' pictures and the LUTs by asset id (an unknown one `LUT_INVALID {reason:
/// missing}`).
#[derive(Clone)]
struct Graded {
    rasters: Rasters,
    luts: BTreeMap<String, Arc<Lut3d>>,
}

impl PictureProvider for Graded {
    fn picture(&mut self, l: &Layer) -> Result<Picture<'_>, LayerIssue> {
        self.rasters.picture(l)
    }

    fn lut(&mut self, asset: &str) -> Result<Arc<Lut3d>, LayerIssue> {
        self.luts.get(asset).cloned().ok_or_else(|| LayerIssue {
            code: "LUT_INVALID".into(),
            details: json!({ "reason": "missing" }),
        })
    }
}

fn graded(raster: Raster, luts: &[(&str, Lut3d)]) -> Graded {
    Graded {
        rasters: Rasters(BTreeMap::from([("g".into(), raster)])),
        luts: luts
            .iter()
            .map(|(k, l)| ((*k).into(), Arc::new(l.clone())))
            .collect(),
    }
}

/// A plan drawing image `g` at `w × h` with a `lut` of `asset` at `intensity` (absent: the
/// default 1).
fn lut_plan(w: u32, h: u32, asset: &str, intensity: Option<f64>) -> FramePlan {
    let mut l = image_layer("i1", "g", BlendMode::Normal, 1.0, 1.0, [0.0, 0.0]);
    let mut e = asset_effect("fx1", "lut", asset);
    if let Some(i) = intensity {
        e.params.insert("intensity".into(), PlanValue::Number(i));
    }
    l.effects = vec![e];
    plan(w, h, vec![l])
}

fn bare(p: &FramePlan) -> FramePlan {
    let mut p = p.clone();
    p.layers[0].effects.clear();
    p
}

/// An identity LUT of size 33 (values `k / 32`, exact in `f16`) changes no 8-bit value:
/// opaque, and with an alpha ramp (un-premultiplied, mapped, premultiplied again).
#[test]
fn identity_lut_bit_exact_through_f16() {
    let id = parse_cube(&identity(33)).unwrap();
    for raster in [gradient(64, 24, 3), opaque_ramp(48, 40)] {
        let (w, h) = (raster.size.width, raster.size.height);
        let src = graded(raster, &[("lut1", id.clone())]);
        let p = lut_plan(w, h, "lut1", None);
        let want = reference::render(&bare(&p), &mut src.clone(), Size::new(w, h));
        let got = reference::render(&p, &mut src.clone(), Size::new(w, h));
        assert!(got.skipped.is_empty(), "{:?}", got.skipped);
        assert_eq!(got.rgba8, want.rgba8);
    }
}

/// An inverting LUT at intensity 1 is `1 − c`; at ½ every channel is `½` (straight), and
/// alpha is kept: over the opaque black frame the output is `α·(1 − c)` and `α / 2`.
#[test]
fn invert_lut_and_intensity_half() {
    let invert = parse_cube(&cube(9, |r, g, b| [1.0 - r, 1.0 - g, 1.0 - b])).unwrap();
    let raster = gradient(40, 16, 7);
    let px: Vec<[u8; 4]> = raster
        .data
        .chunks(4)
        .map(|p| [p[0], p[1], p[2], p[3]])
        .collect();
    let src = graded(raster, &[("inv", invert)]);
    for (intensity, close) in [(None, 1.0f64), (Some(1.0), 1.0), (Some(0.5), 0.5)] {
        let p = lut_plan(40, 16, "inv", intensity);
        let r = reference::render(&p, &mut src.clone(), Size::new(40, 16));
        assert!(r.skipped.is_empty(), "{:?}", r.skipped);
        for (i, (got, s)) in r.rgba8.chunks(4).zip(&px).enumerate() {
            let a = f64::from(s[3]) / 255.0;
            for k in 0..3 {
                let c = if s[3] > 0 {
                    f64::from(s[k]) / f64::from(s[3])
                } else {
                    0.0
                };
                let v = c + ((1.0 - c) - c) * close;
                let want = (v * a * 255.0).round() as i32;
                assert!(
                    (i32::from(got[k]) - want).abs() <= 1,
                    "intensity {intensity:?} pixel {i} channel {k}: {} for {want}",
                    got[k]
                );
            }
            assert_eq!(got[3], 255, "the frame stays opaque");
        }
    }
    // Over a transparent start, alpha is the picture's own.
    let p = lut_plan(40, 16, "inv", Some(0.5));
    let r = reference::render_with(
        &p,
        &mut src.clone(),
        Size::new(40, 16),
        fin_compositor::Start::Transparent,
    );
    for (got, s) in r.rgba8.chunks(4).zip(&px) {
        assert_eq!(got[3], s[3]);
        if s[3] > 0 {
            for &c in &got[..3] {
                assert!((i32::from(c) - (i32::from(s[3]) + 1) / 2).abs() <= 1);
            }
        }
    }
}

/// One colour between the corners of a 2³ LUT, by hand: with corners `(i, j, k)` →
/// `(i/2 + j/4, 3k/4, i·j)` the trilinear value is `(r/2 + g/4, 3b/4, r·g)` exactly, and a
/// domain of `[0.2, 0.6]` on red maps the input before.
#[test]
fn trilinear_matches_hand_value() {
    let table: Vec<[f32; 3]> = (0..8u32)
        .map(|n| {
            let (i, j, k) = ((n & 1) as f32, ((n >> 1) & 1) as f32, (n >> 2) as f32);
            [i * 0.5 + j * 0.25, k * 0.75, i * j]
        })
        .collect();
    let lut = Lut3d {
        size: 2,
        domain: [[0.0; 3], [1.0; 3]],
        table,
    };
    let texel = [102u8, 153, 51, 255];
    let src = graded(
        solid(4, 4, texel, RgbaColour::Rec709Encoded),
        &[("l", lut.clone())],
    );
    let r = reference::render(
        &lut_plan(4, 4, "l", None),
        &mut src.clone(),
        Size::new(4, 4),
    );
    let [cr, cg, cb] = [0.4, 0.6, 0.2];
    let want = [cr / 2.0 + cg / 4.0, 0.75 * cb, cr * cg].map(|v: f64| (v * 255.0).round() as u8);
    assert_eq!(want, [89, 38, 61]);
    for p in r.rgba8.chunks(4) {
        assert_eq!(p, [want[0], want[1], want[2], 255]);
    }
    // Red's domain `[0.2, 0.6]`: 0.4 is the middle (`0.5`), clamped outside it (green 150,
    // so no value lands on a rounding tie).
    let mut narrow = lut;
    narrow.domain[0][0] = 0.2;
    narrow.domain[1][0] = 0.6;
    for (red, at) in [(102u8, 0.5f64), (20, 0.0), (250, 1.0)] {
        let src = graded(
            solid(4, 4, [red, 150, 51, 255], RgbaColour::Rec709Encoded),
            &[("l", narrow.clone())],
        );
        let r = reference::render(
            &lut_plan(4, 4, "l", None),
            &mut src.clone(),
            Size::new(4, 4),
        );
        let cg = 150.0 / 255.0;
        let want = [at / 2.0 + cg / 4.0, 0.75 * cb, at * cg].map(|v| (v * 255.0).round() as u8);
        assert_eq!(&r.rgba8[..3], &want, "red {red}");
    }
}

/// A `lut` whose asset the provider cannot give, or with no asset at all, is left out: the
/// layer is drawn as without it and skipped `LUT_INVALID {reason: missing}` with `drawn`.
#[test]
fn missing_lut_asset_skip() {
    let raster = gradient(24, 12, 5);
    let src = graded(raster, &[]);
    let p = lut_plan(24, 12, "gone", Some(0.7));
    let want = reference::render(&bare(&p), &mut src.clone(), Size::new(24, 12));
    let mut no_asset = p.clone();
    no_asset.layers[0].effects[0].params.remove("asset");
    for p in [p, no_asset] {
        let got = reference::render(&p, &mut src.clone(), Size::new(24, 12));
        assert_eq!(got.rgba8, want.rgba8);
        let skips: Vec<_> = got
            .skipped
            .iter()
            .map(|s| (s.item.as_str(), s.code.as_str(), &s.details, s.drawn))
            .collect();
        assert_eq!(
            skips,
            [(
                "i1",
                "LUT_INVALID",
                &json!({ "reason": "missing", "effect": "fx1", "effectKind": "lut" }),
                true
            )]
        );
    }
}

#[cfg(not(target_os = "wasi"))]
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

/// The GPU's `lut` stage (8 explicit `textureLoad`s, no hardware filtering) against the
/// reference within T1: a smooth grade, an inverting LUT at ½, a wide domain, and scaled
/// layers (processed at other levels).
#[cfg(not(target_os = "wasi"))]
#[test]
fn lut_within_t1() {
    use fin_compositor::compare::{passes, t1};
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    let grade = parse_cube(&cube(17, |r, g, b| {
        [
            (r * 0.9 + g * 0.1).powf(0.8),
            g * g,
            (1.0 - b) * 0.5 + r * 0.25,
        ]
    }))
    .unwrap();
    let invert = parse_cube(&cube(5, |r, g, b| [1.0 - r, 1.0 - g, 1.0 - b])).unwrap();
    let mut wide = grade.clone();
    wide.domain = [[-0.25, 0.1, 0.0], [1.25, 0.9, 2.0]];
    let raster = gradient(96, 64, 11);
    let src = graded(raster, &[("grade", grade), ("inv", invert), ("wide", wide)]);
    for (asset, intensity, scale) in [
        ("grade", None, 1.0),
        ("inv", Some(0.5), 1.0),
        ("wide", Some(0.8), 1.0),
        ("grade", None, 0.37),
        ("inv", None, 1.7),
    ] {
        let mut p = lut_plan(96, 64, asset, intensity);
        p.layers[0].transform.scale = [scale, scale];
        for _ in 0..2 {
            let want = reference::render(&p, &mut src.clone(), Size::new(96, 64));
            let got = c
                .render(&gpu, &p, &mut src.clone(), Size::new(96, 64))
                .unwrap();
            assert!(want.skipped.is_empty(), "{:?}", want.skipped);
            assert_eq!(got.skipped, want.skipped);
            let m = t1(&want.rgba8, &got.rgba8);
            eprintln!(
                "{asset} {intensity:?} ×{scale}: psnr {:.2} dB  max {}  over2 {:.5}",
                m.psnr, m.max_abs, m.over_2
            );
            assert!(
                passes(&m),
                "{asset} {intensity:?} ×{scale}: outside T1 on {:?}: {m:?}",
                gpu.info()
            );
        }
    }
    assert!(
        c.pipeline_stages()
            .iter()
            .any(|s| matches!(s, fin_compositor::Stage::Effect(sh) if sh.entry == "fs_lut"))
    );
}

fn body() -> String {
    "0 0 0\n".repeat(8)
}

/// A domain whose `(size − 1) / span` overflows `f32` would make a pixel at `min` NaN
/// (0 · inf): refused as `domain`.
#[test]
fn tiny_domain_refused() {
    let text = format!(
        "LUT_3D_SIZE 2\nDOMAIN_MIN 0 0 0\nDOMAIN_MAX 1e-40 1 1\n{}",
        body()
    );
    assert_eq!(refused(&text), json!({ "line": 3, "reason": "domain" }));
    let ok = format!(
        "LUT_3D_SIZE 2\nDOMAIN_MIN 0 0 0\nDOMAIN_MAX 1e-3 1 1\n{}",
        body()
    );
    assert!(parse_cube(&ok).is_ok());
}

#[test]
fn keyword_detail_is_bounded() {
    let key = "K".repeat(1 << 20);
    let e = parse_cube(&format!("{key} 1\n")).expect_err("refused");
    assert_eq!(e.details["reason"], "keyword");
    assert_eq!(e.details["keyword"].as_str().unwrap().chars().count(), 64);
    // A char boundary: 3-byte characters are cut whole.
    let key = "€".repeat(1000);
    let e = parse_cube(&format!("{key} 1\n")).expect_err("refused");
    assert_eq!(e.details["keyword"].as_str().unwrap(), "€".repeat(64));
}

#[test]
fn resolve_input_range_is_the_domain() {
    let text = format!("LUT_3D_SIZE 2\nLUT_3D_INPUT_RANGE -0.5 1.5\n{}", body());
    let lut = parse_cube(&text).unwrap();
    assert_eq!(lut.domain, [[-0.5; 3], [1.5; 3]]);
    for head in [
        "LUT_3D_INPUT_RANGE 0 1\nDOMAIN_MIN 0 0 0\n",
        "DOMAIN_MAX 1 1 1\nLUT_3D_INPUT_RANGE 0 1\n",
        "LUT_3D_INPUT_RANGE 0 1\nLUT_3D_INPUT_RANGE 0 1\n",
    ] {
        let e = refused(&format!("LUT_3D_SIZE 2\n{head}{}", body()));
        assert_eq!(e["reason"], "duplicate", "{head}");
    }
    for head in ["LUT_3D_INPUT_RANGE 0\n", "LUT_3D_INPUT_RANGE a b\n"] {
        let e = refused(&format!("LUT_3D_SIZE 2\n{head}{}", body()));
        assert_eq!(e["reason"], "syntax", "{head}");
    }
    let e = refused(&format!(
        "LUT_3D_SIZE 2\nLUT_3D_INPUT_RANGE 1 1\n{}",
        body()
    ));
    assert_eq!(e["reason"], "domain");
}

#[test]
fn bom_and_lone_cr() {
    let bom = format!("\u{feff}LUT_3D_SIZE 2\n{}", body());
    assert_eq!(parse_cube(&bom).unwrap().table.len(), 8);
    let cr = format!("LUT_3D_SIZE 2\r{}", "0 0 0\r".repeat(8));
    assert_eq!(parse_cube(&cr).unwrap().table.len(), 8);
}
