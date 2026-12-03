//! The layer stage chain (6D Task 3, Decision 5): effects and masks run in the layer's source
//! space, in a scratch picture at mip level `⌊L⌋`, then the layer pass samples the processed
//! picture's own chain at `L − ⌊L⌋`. Lengths in timeline pixels convert to processed pixels by
//! `placement::axis_scale`. Kinds whose stage has not landed stay skipped.

use crate::common;

use std::collections::BTreeMap;

use common::cases;
use common::chains::{effect, identity_cases, inputs_case, multi_size_case, with_identity};
use common::corpus::{Corpus, seed, tint_lut};
use common::pictures::{Rasters, gradient, image_layer, picture_cases, plan};
use fin_compositor::placement::{axis_scale, place};
use fin_compositor::stages::testing::{BOXED, IDENTITY, INPUTS, NEAREST, ORIGINAL};
use fin_compositor::stages::{Resources, StageChain, StageContext};
use fin_compositor::{Picture, PictureProvider, Skipped, reference};
use fin_core::eval::{ItemKind, Layer, eval_frame};
use fin_core::{BlendMode, Rational, Resolution, upcast_snapshot};
use fin_media::jobs::LookSkipped;
use fin_media::{Rotation, Size};
use serde_json::json;

/// A chain of one no-op stage renders exactly what no chain renders: every corpus case and
/// every picture case, and scaled, rotated and blended layers at every kind of level.
#[test]
fn identity_stage_bit_exact() {
    for c in cases() {
        let want = reference::render(&c.plan, &mut c.patterns(), c.size());
        let got = reference::render(&with_identity(&c.plan), &mut c.patterns(), c.size());
        assert_eq!(got.rgba8, want.rgba8, "{}", c.name);
        assert_eq!(
            got.skipped, want.skipped,
            "{}: no skip for the identity",
            c.name
        );
    }
    for c in picture_cases() {
        let want = reference::render_with(&c.plan, &mut c.rasters.clone(), c.out, c.start);
        let got = reference::render_with(
            &with_identity(&c.plan),
            &mut c.rasters.clone(),
            c.out,
            c.start,
        );
        assert_eq!(got.rgba8, want.rgba8, "{}", c.name);
    }
    for (name, p, rasters, out) in identity_cases() {
        let want = reference::render(&p, &mut rasters.clone(), out);
        let got = reference::render(&with_identity(&p), &mut rasters.clone(), out);
        assert!(want.skipped.is_empty() && got.skipped.is_empty(), "{name}");
        assert_eq!(got.rgba8, want.rgba8, "{name}");
    }
}

fn layer_at(scale: [f64; 2], rotation: f64) -> Layer {
    let mut l = image_layer("i1", "x", BlendMode::Normal, 1.0, 1.0, [0.0, 0.0]);
    l.transform.scale = scale;
    l.transform.rotation = rotation;
    l
}

/// A 4K picture on a 1080p output is processed at mip level 1, 1920 × 1080; below `L` = 1 at
/// level 0; the level is `⌊L⌋` and stops at 1 × 1.
#[test]
fn processed_at_floor_level() {
    let uhd = Size::new(3840, 2160);
    let frame = Resolution {
        width: 1920,
        height: 1080,
    };
    let p = place(
        &layer_at([1.0, 1.0], 0.0),
        uhd,
        uhd,
        Rotation::R0,
        frame,
        Size::new(1920, 1080),
    )
    .unwrap();
    assert_eq!(p.level, 1.0);
    assert_eq!(
        StageChain::processed_size(uhd, p.level),
        (1, Size::new(1920, 1080))
    );
    assert_eq!(StageChain::processed_size(uhd, 0.0), (0, uhd));
    assert_eq!(StageChain::processed_size(uhd, 0.99), (0, uhd));
    assert_eq!(
        StageChain::processed_size(uhd, 2.7),
        (2, Size::new(960, 540))
    );
    // Odd sizes round up, as the mip chain does.
    assert_eq!(
        StageChain::processed_size(Size::new(5, 3), 1.5),
        (1, Size::new(3, 2))
    );
    // Past 1 × 1 the chain has no more levels.
    assert_eq!(
        StageChain::processed_size(Size::new(4, 2), 9.0),
        (2, Size::new(1, 1))
    );
    // A 61 × 37 picture at scale 0.003 is sampled at `L` ≈ 7.7, past its chain's 1 × 1 level
    // 6: it is processed there.
    let pic = Size::new(61, 37);
    let p = place(
        &layer_at([0.003, 0.003], 0.0),
        pic,
        pic,
        Rotation::R0,
        Resolution {
            width: 64,
            height: 40,
        },
        Size::new(96, 60),
    )
    .unwrap();
    assert!(p.level > 7.0, "{}", p.level);
    assert_eq!(
        StageChain::processed_size(pic, p.level),
        (6, Size::new(1, 1))
    );
}

/// Processed pixels to timeline pixels per picture axis: a 960 × 540 picture whose base box is
/// the 1920 × 1080 frame, scaled `[2, 0.5]` and rotated 30°, drawn at 960 × 540 output, is
/// sampled at `L` = 1 (output px per source px `[2, 0.5]`), processed at 480 × 270, and each
/// processed pixel spans `[2 × 1920 / 480, 0.5 × 1080 / 270]` = `[8, 2]` timeline pixels; the
/// rotation does not change them.
#[test]
fn axis_scale_rotated_nonuniform() {
    let pic = Size::new(960, 540);
    let frame = Resolution {
        width: 1920,
        height: 1080,
    };
    let out = Size::new(960, 540);
    for rotation in [0.0, 30.0] {
        let p = place(
            &layer_at([2.0, 0.5], rotation),
            pic,
            pic,
            Rotation::R0,
            frame,
            out,
        )
        .unwrap();
        assert!((p.level - 1.0).abs() < 1e-12, "{}", p.level);
        let (level, processed) = StageChain::processed_size(pic, p.level);
        assert_eq!((level, processed), (1, Size::new(480, 270)));
        let [sx, sy] = axis_scale(&p, processed);
        assert!((sx - 8.0).abs() < 1e-9, "{rotation}: {sx}");
        assert!((sy - 2.0).abs() < 1e-9, "{rotation}: {sy}");
    }
    // A coded picture shown rotated 90°: its coded x axis runs down the frame.
    let coded = Size::new(540, 960);
    let p = place(
        &layer_at([1.0, 1.0], 0.0),
        coded,
        Size::new(960, 540),
        Rotation::R90,
        frame,
        Size::new(1920, 1080),
    )
    .unwrap();
    let [sx, sy] = axis_scale(&p, coded);
    assert!(
        (sx - 2.0).abs() < 1e-9 && (sy - 2.0).abs() < 1e-9,
        "{sx}, {sy}"
    );
    // The same picture scaled `[2, 0.5]` (frame axes): its coded x axis runs along the frame's
    // y, so it takes the 0.5 (540 texels over 1080 × 0.5 = 540 frame px: 1 a texel) and its y
    // axis the 2 (960 texels over 1920 × 2 = 3840: 4 a texel). Magnified at 1920 × 1080
    // output: processed at level 0.
    let p = place(
        &layer_at([2.0, 0.5], 0.0),
        coded,
        Size::new(960, 540),
        Rotation::R90,
        frame,
        Size::new(1920, 1080),
    )
    .unwrap();
    let (level, processed) = StageChain::processed_size(coded, p.level);
    assert_eq!((level, processed), (0, coded));
    let [sx, sy] = axis_scale(&p, processed);
    assert!(
        (sx - 1.0).abs() < 1e-9 && (sy - 4.0).abs() < 1e-9,
        "{sx}, {sy}"
    );
}

/// Effects whose stage has not landed and kinds no stage knows are skipped `LAYER_UNAVAILABLE
/// {reason: notYet, effect, effectKind}` (a `colorAdjust` at its defaults draws as no effect
/// and is not skipped), the layer itself is drawn as without them, and the skips say the layer
/// is in the frame (`drawn: true`). A layer that is not drawn has one skip, `drawn` absent,
/// and none for its parts.
#[test]
fn unknown_effect_kind_still_skipped() {
    let rasters = Rasters(BTreeMap::from([("g".into(), gradient(32, 32, 9))]));
    let bare = plan(
        32,
        32,
        vec![image_layer(
            "i1",
            "g",
            BlendMode::Normal,
            1.0,
            0.7,
            [0.0, 0.0],
        )],
    );
    let mut fx = bare.clone();
    fx.layers[0].effects = vec![
        effect("fx1", "glow"),
        effect("fx2", "colorAdjust"),
        effect("fx3", IDENTITY),
        effect("fx4", "@acme/looks:glow"),
    ];
    let want = reference::render(&bare, &mut rasters.clone(), Size::new(32, 32));
    let got = reference::render(&fx, &mut rasters.clone(), Size::new(32, 32));
    assert_eq!(got.rgba8, want.rgba8);
    let skips: Vec<_> = got
        .skipped
        .iter()
        .map(|s| (s.code.as_str(), &s.details, s.drawn))
        .collect();
    let not_yet =
        |id: &str, kind: &str| json!({ "reason": "notYet", "effect": id, "effectKind": kind });
    assert_eq!(
        skips,
        [
            ("LAYER_UNAVAILABLE", &not_yet("fx1", "glow"), true),
            (
                "LAYER_UNAVAILABLE",
                &not_yet("fx4", "@acme/looks:glow"),
                true
            ),
        ]
    );
    // The same layer without its picture: one skip, not drawn.
    let got = reference::render(&fx, &mut Rasters::default(), Size::new(32, 32));
    assert_eq!(got.skipped.len(), 1, "{:?}", got.skipped);
    assert_eq!(
        (got.skipped[0].code.as_str(), got.skipped[0].drawn),
        ("ORIGINALS_MISSING", false)
    );
    let v = serde_json::to_value(&got.skipped[0]).unwrap();
    assert!(v.get("drawn").is_none(), "{v}");
}

/// `drawn` is absent when false, so a 6A look result keeps its bytes; `drawn: true` round
/// trips.
#[test]
fn skip_drawn_flag_serialisation() {
    let six_a = r#"{"item":"c1","kind":"clip","code":"LAYER_UNAVAILABLE","details":{"effect":"fx1","effectKind":"colorAdjust","reason":"notYet"}}"#;
    let s: Skipped = serde_json::from_str(six_a).unwrap();
    assert!(!s.drawn);
    assert_eq!(serde_json::to_string(&s).unwrap(), six_a);
    let drawn = Skipped { drawn: true, ..s };
    let v = serde_json::to_value(&drawn).unwrap();
    assert_eq!(v["drawn"], json!(true));
    assert_eq!(serde_json::from_value::<Skipped>(v).unwrap(), drawn);

    let look = r#"{"at":"1/2","item":"c1","kind":"clip","code":"LAYER_UNAVAILABLE","details":{"reason":"notYet"}}"#;
    let l: LookSkipped = serde_json::from_str(look).unwrap();
    assert!(!l.drawn);
    assert_eq!(serde_json::to_string(&l).unwrap(), look);
    let drawn = LookSkipped { drawn: true, ..l };
    let v = serde_json::to_value(&drawn).unwrap();
    assert_eq!(v["drawn"], json!(true));
    assert_eq!(serde_json::from_value::<LookSkipped>(v).unwrap(), drawn);
    assert_eq!(drawn.kind, ItemKind::Clip);
}

const MIXED_REEL: &str =
    include_str!("../../fin-core/tests/eval_corpus/projects/20-mixed-reel.json");

/// The corpus provider gives the same pictures, mattes and LUTs for the same project every
/// time (fresh providers, every frame of the mixed reel through the reference), a picture for
/// every media and still asset, and the frame-id pattern `frame_at` chooses.
#[test]
fn corpus_provider_deterministic() {
    let case: serde_json::Value = serde_json::from_str(MIXED_REEL).unwrap();
    let project = upcast_snapshot(case["project"].clone()).unwrap();
    let timeline = case["timeline"].as_str().unwrap();
    let frames: Vec<Rational> = serde_json::from_value(case["frames"].clone()).unwrap();
    let mut drawn = 0;
    for t in frames {
        let plan = eval_frame(&project, timeline, t, None).unwrap();
        let out = Size::new(160, 90);
        let a = reference::render(&plan, &mut Corpus::new(&project), out);
        let b = reference::render(&plan, &mut Corpus::new(&project), out);
        assert_eq!(a, b, "{t}");
        drawn += plan.layers.len() - a.skipped.iter().filter(|s| !s.drawn).count();
    }
    assert!(drawn > 0, "some layer of the reel is drawn");

    let mut c = Corpus::new(&project);
    for (id, a) in c.assets.clone() {
        let mut l = image_layer("x", &id, BlendMode::Normal, 1.0, 1.0, [0.0, 0.0]);
        match a.kind {
            fin_core::AssetKind::Media => {
                l.kind = ItemKind::Clip;
                l.source.as_mut().unwrap().time = Rational::new(1, 3).unwrap();
                let Ok(Picture::Yuv(f)) = c.picture(&l) else {
                    panic!("{id}: a pattern")
                };
                assert_eq!(f.size, a.size);
                let want = fin_media::testing::pattern(10, a.size.width, a.size.height, seed(&id));
                if a.rate == Rational::from_int(30) {
                    assert_eq!(f.planes[0], &want.y[..], "{id}: frame 10 at 1/3 s");
                }
            }
            fin_core::AssetKind::Image
            | fin_core::AssetKind::Svg
            | fin_core::AssetKind::LottieTemplate => {
                let Ok(Picture::Rgba(r)) = c.picture(&l) else {
                    panic!("{id}: a raster")
                };
                assert_eq!(r.data.len(), (4 * r.size.width * r.size.height) as usize);
            }
            fin_core::AssetKind::Lut => {
                let lut = c.lut(&id).unwrap();
                assert_eq!(*lut, tint_lut());
                assert_eq!(lut.table.len(), 125);
            }
            _ => {}
        }
    }
    let missing = c.lut("missing").unwrap_err();
    assert_eq!(
        (missing.code.as_str(), &missing.details),
        ("LUT_INVALID", &json!({ "reason": "missing" }))
    );
}

/// The stage inputs (a 3D LUT and a matte) reach a stage at bindings 2 and 3 and are read the
/// same way by the reference: the inputs stage writes `src × lut[x mod 3, y mod 3, (x + y) mod
/// 3] × m` with the matte stretched (nearest) to the picture. The mask's own stage (6D Task 16)
/// then multiplies by the mask, as the layer with the mask alone shows it.
#[test]
fn stage_inputs_reach_the_stage() {
    let (plan, src, out, want) = inputs_case();
    let r = reference::render(&plan, &mut src.clone(), out);
    let mut mask_only = plan.clone();
    mask_only.layers[0].effects.clear();
    let masked = reference::render(&mask_only, &mut src.clone(), out);
    assert!(masked.skipped.is_empty(), "{:?}", masked.skipped);
    for (i, ((px, w), m)) in r
        .rgba8
        .chunks(4)
        .zip(&want)
        .zip(masked.rgba8.chunks(4))
        .enumerate()
    {
        for k in 0..3 {
            let v = (w[k] * f32::from(m[k])).round() as i32;
            assert!(
                (i32::from(px[k]) - v).abs() <= 2,
                "pixel {i} channel {k}: {} for {v}",
                px[k]
            );
        }
    }
    assert!(r.skipped.is_empty(), "{:?}", r.skipped);
    // Without the LUT the stage is left out, with the provider's issue, and the picture is
    // drawn as it is (white), masked.
    let mut no_lut = plan.clone();
    no_lut.layers[0].effects[0].params.insert(
        "asset".into(),
        fin_core::eval::PlanValue::Asset {
            asset: "nope".into(),
        },
    );
    let r = reference::render(&no_lut, &mut src.clone(), out);
    assert_eq!(r.rgba8, masked.rgba8);
    assert_eq!(r.skipped.len(), 1, "{:?}", r.skipped);
    assert_eq!(
        (
            r.skipped[0].code.as_str(),
            &r.skipped[0].details,
            r.skipped[0].drawn
        ),
        (
            "LUT_INVALID",
            &json!({ "reason": "missing", "effect": "fx1", "effectKind": INPUTS }),
            true
        )
    );
}

/// The chain of a layer with `kinds`, built as the walk builds it.
fn chain_of(kinds: &[&str]) -> StageChain {
    let (plan, _, _, _) = multi_size_case(kinds, 1.0);
    let context = StageContext {
        level: 0,
        processed: Size::new(32, 20),
        axis_scale: [1.0, 1.0],
        input_level: 0,
        rotation: fin_media::Rotation::R0,
        part: None,
        frame: None,
    };
    let (chain, issues) = StageChain::build(&plan.layers[0], context, &Resources::default());
    assert!(issues.is_empty(), "{issues:?}");
    chain
}

/// Passes of other sizes (6D Decision 8's large-radius blur): a box-down pass inside a stage
/// and a pass rendering at `Level(1)` leave the chain one level below `ℓ` (`level_delta` 1),
/// and the layer pass samples the processed picture at `L − ℓ − 1`: a 2 × 2-block picture
/// boxed (or decimated) once renders bit-exactly as its box drawn plainly, magnified or at
/// `L` ≈ 0.5. A pass reading the chain's original picture brings the chain back to `ℓ`.
#[test]
fn downsample_then_identity_equals_plain_mip() {
    assert_eq!(chain_of(&[BOXED]).level_delta(), 1);
    assert_eq!(chain_of(&[NEAREST]).level_delta(), 1);
    assert_eq!(chain_of(&[BOXED, BOXED]).level_delta(), 2);
    assert_eq!(chain_of(&[BOXED, ORIGINAL]).level_delta(), 0);
    assert_eq!(chain_of(&[IDENTITY]).level_delta(), 0);
    for scale in [1.3, 0.35] {
        for kinds in [&[BOXED][..], &[NEAREST], &[IDENTITY, BOXED]] {
            let (staged, plain, rasters, out) = multi_size_case(kinds, scale);
            let want = reference::render(&plain, &mut rasters.clone(), out);
            let got = reference::render(&staged, &mut rasters.clone(), out);
            assert!(got.skipped.is_empty(), "{kinds:?}: {:?}", got.skipped);
            assert_eq!(got.rgba8, want.rgba8, "{kinds:?} at {scale}");
            assert!(want.rgba8.chunks(4).any(|p| p[0] > 40), "{kinds:?}: drawn");
        }
        // Back at `ℓ`: the picture itself.
        let (staged, _, rasters, out) = multi_size_case(&[BOXED, ORIGINAL], scale);
        let (bare, _, _, _) = multi_size_case(&[], scale);
        let want = reference::render(&bare, &mut rasters.clone(), out);
        let got = reference::render(&staged, &mut rasters.clone(), out);
        assert_eq!(got.rgba8, want.rgba8, "{scale}");
        let boxed = reference::render(
            &multi_size_case(&[BOXED], scale).0,
            &mut rasters.clone(),
            out,
        );
        assert_ne!(
            got.rgba8, boxed.rgba8,
            "the original is not the boxed picture"
        );
    }
}

/// A provider that counts the LUTs and mattes it is asked for.
struct Counting(common::chains::Staged, usize);

impl PictureProvider for Counting {
    fn picture(&mut self, l: &Layer) -> Result<Picture<'_>, fin_compositor::LayerIssue> {
        self.0.picture(l)
    }

    fn matte(
        &mut self,
        l: &Layer,
        m: &fin_core::eval::MaskPlan,
    ) -> Result<std::sync::Arc<fin_compositor::MattePicture>, fin_compositor::LayerIssue> {
        self.1 += 1;
        self.0.matte(l, m)
    }

    fn lut(
        &mut self,
        asset: &str,
    ) -> Result<std::sync::Arc<fin_compositor::Lut3d>, fin_compositor::LayerIssue> {
        self.1 += 1;
        self.0.lut(asset)
    }
}

/// A layer that lands nowhere (scaled to 0, or cropped to nothing) is not in the frame: none
/// of its parts is reported `drawn: true`, and its LUT and matte are never asked for.
#[test]
fn unplaced_layer_has_no_part_skips() {
    let (base, src, out, _) = inputs_case();
    let unplaced: [fn(&mut Layer); 2] = [
        |l| l.transform.scale = [0.0, 0.0],
        |l| {
            l.crop.left = 0.6;
            l.crop.right = 0.6;
        },
    ];
    for (i, f) in unplaced.into_iter().enumerate() {
        let mut p = base.clone();
        let l = &mut p.layers[0];
        l.effects.push(effect("fx2", "glow"));
        f(l);
        let mut counting = Counting(src.clone(), 0);
        let r = reference::render(&p, &mut counting, out);
        assert!(
            r.skipped.iter().all(|s| !s.drawn),
            "case {i}: {:?}",
            r.skipped
        );
        assert!(r.skipped.is_empty(), "case {i}: {:?}", r.skipped);
        assert_eq!(counting.1, 0, "case {i}: no LUT or matte fetched");
        let mut empty = p.clone();
        empty.layers.clear();
        let want = reference::render(&empty, &mut src.clone(), out);
        assert_eq!(r.rgba8, want.rgba8, "case {i}: nothing drawn");
        // Without its picture, the provider's issue is still the layer's one skip.
        let mut gone = Counting(src.clone(), 0);
        gone.0.rasters.0.clear();
        let r = reference::render(&p, &mut gone, out);
        let codes: Vec<_> = r
            .skipped
            .iter()
            .map(|s| (s.code.as_str(), s.drawn))
            .collect();
        assert_eq!(codes, [("ORIGINALS_MISSING", false)], "case {i}");
        assert_eq!(gone.1, 0, "case {i}");
    }
}
