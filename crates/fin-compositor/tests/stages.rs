//! The layer stage chain (6D Task 3, Decision 5): effects and masks run in the layer's source
//! space, in a scratch picture at mip level `⌊L⌋`, then the layer pass samples the processed
//! picture's own chain at `L − ⌊L⌋`. Lengths in timeline pixels convert to processed pixels by
//! `placement::axis_scale`. Kinds whose stage has not landed stay skipped.

mod common;

use std::collections::BTreeMap;

use common::cases;
use common::chains::{effect, identity_cases, with_identity};
use common::corpus::{Corpus, seed, tint_lut};
use common::pictures::{Rasters, gradient, image_layer, picture_cases, plan};
use fin_compositor::placement::{axis_scale, place};
use fin_compositor::stages::{IDENTITY, StageChain};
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
}

/// Effects whose stage has not landed (`colorAdjust` until Task 9) and kinds no stage knows
/// are skipped `LAYER_UNAVAILABLE {reason: notYet, effect, effectKind}`, the layer itself is
/// drawn as without them, and the skip says the layer is not drawn whole (`drawn` absent).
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
            ("LAYER_UNAVAILABLE", &not_yet("fx1", "glow"), false),
            ("LAYER_UNAVAILABLE", &not_yet("fx2", "colorAdjust"), false),
            (
                "LAYER_UNAVAILABLE",
                &not_yet("fx4", "@acme/looks:glow"),
                false
            ),
        ]
    );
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
        drawn += plan.layers.len()
            - a.skipped
                .iter()
                .filter(|s| {
                    !s.drawn && s.details.get("effect").is_none() && s.details.get("mask").is_none()
                })
                .count();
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
    assert!(c.lut("missing").is_err());
}
