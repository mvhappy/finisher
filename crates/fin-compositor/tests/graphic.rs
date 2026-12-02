//! Graphic (Lottie template) layers in the compositor (6D Task 23): a graphic layer asks the
//! provider for its picture at the template time eval gives it (`sourceIn` + the time from the
//! item's start, spec §11.1) and composites as an image layer does (the same placement, blend,
//! opacity and memory charge), in the reference and on the GPU. The raster itself is the
//! worker's (thorvg, `fin-workers/tests/media_lottie.rs`).

use crate::common;

use std::collections::BTreeMap;

use common::pictures::{Raster, Rasters, gradient, image_layer, plan, solid};
use fin_compositor::memory::testing::with_caps;
use fin_compositor::{
    LayerIssue, Picture, PictureProvider, RgbaColour, RgbaPicture, SourceFrame, SourceProvider,
    reference,
};
use fin_core::eval::{FramePlan, GraphicPlan, ItemKind, Layer, eval_frame};
use fin_core::{
    AssetAdd, AssetKind, BlendMode, InsertMode, ItemBody, ItemInsert, LottieInfo, MemIds, Op,
    Project, Rational, SCHEMA_VERSION, Tx, apply_tx, new_project,
};
use fin_media::Size;
use serde_json::json;

const OUT: Size = Size {
    width: 64,
    height: 36,
};

/// A 64 × 36 project with one graphic item of a 2 s, 30 fps template on `t1`, from 0 to 2 s,
/// starting `source_in` into the template.
fn project(source_in: Rational) -> Project {
    let ops: Vec<Op> = vec![
        AssetAdd {
            id: "$g".into(),
            kind: AssetKind::LottieTemplate,
            location: fin_core::AssetLocation::project("nowhere/title.lottie"),
            fingerprint: format!("fp2:{}", "0".repeat(64)),
            content_hash: None,
            duration: Some(Rational::from_int(2)),
            video: None,
            audio: None,
            image: None,
            lottie: Some(LottieInfo {
                width: 32,
                height: 18,
                rate: Rational::from_int(30),
                duration: Rational::from_int(2),
                slots: Vec::new(),
                fonts: Vec::new(),
            }),
            font: None,
            lut: None,
            bin: None,
        }
        .into(),
        ItemInsert {
            id: "$i".into(),
            track: "t1".into(),
            at: Rational::zero(),
            duration: Rational::from_int(2),
            mode: InsertMode::Ripple,
            body: ItemBody::Graphic {
                asset: "$g".into(),
                slots: BTreeMap::new(),
                source_in,
            },
        }
        .into(),
    ];
    let mut p = new_project("p1".into(), "Graphic".into(), Rational::from_int(30)).unwrap();
    p.timelines[0].resolution = fin_core::Resolution {
        width: OUT.width,
        height: OUT.height,
    };
    let tx = Tx {
        tx_id: "tx-graphic".into(),
        author: "test".into(),
        branch: "main".into(),
        base_rev: 0,
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops,
    };
    apply_tx(&p, &tx, &mut MemIds::after(&p)).unwrap().project
}

fn r(n: i64, d: i64) -> Rational {
    Rational::new(n, d).unwrap()
}

/// Records each layer it is asked for (its kind and source time) and draws one raster for all.
struct Asked(Vec<(ItemKind, Rational)>, Raster);

impl PictureProvider for Asked {
    fn picture(&mut self, l: &Layer) -> Result<Picture<'_>, LayerIssue> {
        let time = l.source.as_ref().expect("a graphic has a source").time;
        self.0.push((l.kind, time));
        Ok(Picture::Rgba(RgbaPicture {
            size: self.1.size,
            data: &self.1.data,
            colour: self.1.colour,
            display: self.1.size,
        }))
    }
}

/// A graphic layer reaches the provider (it is not `LAYER_UNAVAILABLE {reason: notYet}`) once a
/// frame, at its template time: `sourceIn + local`, the time its `graphic` plan names too.
#[test]
fn graphic_layers_ask_for_a_picture_at_their_template_time() {
    let p = project(r(1, 2));
    for (at, want) in [
        (Rational::zero(), r(1, 2)),
        (r(1, 4), r(3, 4)),
        (r(7, 5), r(19, 10)),
    ] {
        let plan = eval_frame(&p, "tl1", at, None).unwrap();
        assert_eq!(plan.layers.len(), 1);
        let l = &plan.layers[0];
        assert_eq!(l.kind, ItemKind::Graphic);
        assert_eq!(l.graphic.as_ref().map(|g| g.time), Some(want));
        let mut src = Asked(
            Vec::new(),
            solid(32, 18, [10, 200, 30, 255], RgbaColour::Rec709Encoded),
        );
        let out = reference::render(&plan, &mut src, OUT);
        assert!(out.skipped.is_empty(), "at {at:?}: {:?}", out.skipped);
        assert_eq!(src.0, [(ItemKind::Graphic, want)], "at {at:?}");
        // Contain-fitted 32 × 18 in the 64 × 36 frame: the raster fills it.
        assert!(
            out.rgba8.chunks(4).all(|px| px == [10, 200, 30, 255]),
            "at {at:?}"
        );
    }
}

/// A 6A `SourceProvider` (through the adapter) has no picture for a graphic: the layer is
/// `LAYER_UNAVAILABLE {reason: notYet}` and no frame is asked of it.
#[test]
fn a_source_provider_has_no_graphic_picture() {
    struct Clips(u32);
    impl SourceProvider for Clips {
        fn frame(&mut self, _: &Layer) -> Result<SourceFrame<'_>, LayerIssue> {
            self.0 += 1;
            Err(LayerIssue {
                code: "ORIGINALS_MISSING".into(),
                details: json!({}),
            })
        }
    }
    let plan = eval_frame(&project(Rational::zero()), "tl1", r(1, 3), None).unwrap();
    let mut src = Clips(0);
    let out = reference::render(&plan, &mut src, OUT);
    assert_eq!(src.0, 0);
    let got: Vec<_> = out
        .skipped
        .iter()
        .map(|s| (s.code.as_str(), &s.details))
        .collect();
    assert_eq!(got, [("LAYER_UNAVAILABLE", &json!({ "reason": "notYet" }))]);
}

/// `layer` as a graphic layer: the same placement, at template time `time`.
fn as_graphic(mut layer: Layer, time: Rational) -> Layer {
    layer.kind = ItemKind::Graphic;
    let source = layer.source.as_mut().unwrap();
    source.time = time;
    layer.graphic = Some(GraphicPlan {
        asset: source.asset.clone(),
        time,
        slots: BTreeMap::new(),
    });
    layer
}

/// Image layers over a backdrop (scaled, moved, blended, translucent) and the same layers as
/// graphics.
fn plans() -> Vec<(FramePlan, FramePlan)> {
    let backdrop = image_layer("bg", "bg", BlendMode::Normal, 1.0, 1.0, [0.0, 0.0]);
    [
        image_layer("i1", "g", BlendMode::Normal, 1.0, 1.0, [0.0, 0.0]),
        image_layer("i1", "g", BlendMode::Normal, 0.6, 0.7, [5.5, -3.25]),
        image_layer("i1", "g", BlendMode::Multiply, 0.8, 1.3, [-7.0, 2.0]),
        image_layer("i1", "g", BlendMode::Screen, 1.0, 0.45, [11.0, 6.0]),
    ]
    .into_iter()
    .map(|l| {
        let graphic = as_graphic(l.clone(), r(5, 6));
        (
            plan(OUT.width, OUT.height, vec![backdrop.clone(), l]),
            plan(OUT.width, OUT.height, vec![backdrop.clone(), graphic]),
        )
    })
    .collect()
}

fn rasters() -> Rasters {
    Rasters(BTreeMap::from([
        (
            "bg".into(),
            solid(16, 9, [40, 60, 200, 255], RgbaColour::Rec709Encoded),
        ),
        ("g".into(), gradient(48, 27, 7)),
        ("big".into(), gradient(1024, 576, 5)),
    ]))
}

/// A graphic composites exactly as an image layer of the same picture does, and is charged
/// the same against the frame cap (`MEDIA_LIMIT {limit: gpuMemory}` with the same bytes).
#[test]
fn graphic_layers_composite_like_image_layers() {
    for (image, graphic) in plans() {
        let want = reference::render(&image, &mut rasters(), OUT);
        let got = reference::render(&graphic, &mut rasters(), OUT);
        assert!(want.skipped.is_empty(), "{:?}", want.skipped);
        assert!(got.skipped.is_empty(), "{:?}", got.skipped);
        assert_eq!(got.rgba8, want.rgba8);
    }
    // A 1024 × 576 picture's upload alone passes a 1 MiB cap; the 16 × 9 backdrop's does not.
    let backdrop = image_layer("bg", "bg", BlendMode::Normal, 1.0, 1.0, [0.0, 0.0]);
    let big = image_layer("i1", "big", BlendMode::Normal, 1.0, 1.0, [0.0, 0.0]);
    let image = plan(OUT.width, OUT.height, vec![backdrop.clone(), big.clone()]);
    let graphic = plan(
        OUT.width,
        OUT.height,
        vec![backdrop, as_graphic(big, r(5, 6))],
    );
    let cap = 1 << 20;
    let over = |p: &FramePlan| {
        let out = with_caps(cap, cap, || reference::render(p, &mut rasters(), OUT));
        let skipped: Vec<_> = out
            .skipped
            .iter()
            .map(|s| (s.item.clone(), s.code.clone(), s.details.clone()))
            .collect();
        (skipped, out.rgba8)
    };
    let want = over(&image);
    assert_eq!(want.0.len(), 1, "{:?}", want.0);
    assert_eq!(
        (want.0[0].0.as_str(), want.0[0].1.as_str()),
        ("i1", "MEDIA_LIMIT")
    );
    assert_eq!(want.0[0].2["limit"], "gpuMemory");
    assert_eq!(over(&graphic), want);
}

/// On the GPU a graphic is the image layer's composite, and within T1 of the reference.
#[cfg(not(target_os = "wasi"))]
#[test]
fn graphic_layers_composite_like_image_layers_gpu() {
    use fin_compositor::compare::{passes, t1};
    use fin_compositor::{AdapterChoice, Compositor, Gpu};
    let gpu = match Gpu::new(AdapterChoice::from_env().expect("FIN_GPU")) {
        Ok(g) => g,
        Err(e) => {
            assert!(
                std::env::var("FIN_REQUIRE_GPU").as_deref() != Ok("1"),
                "FIN_REQUIRE_GPU=1 but there is no adapter: {e}"
            );
            eprintln!("notice: no GPU adapter, skipping ({e})");
            return;
        }
    };
    let mut c = Compositor::new(&gpu);
    for (image, graphic) in plans() {
        let want = c.render(&gpu, &image, &mut rasters(), OUT).unwrap();
        let got = c.render(&gpu, &graphic, &mut rasters(), OUT).unwrap();
        assert!(got.skipped.is_empty(), "{:?}", got.skipped);
        assert_eq!(got.rgba8, want.rgba8);
        let reference = reference::render(&graphic, &mut rasters(), OUT);
        let m = t1(&got.rgba8, &reference.rgba8);
        assert!(passes(&m), "{m:?}");
    }
}
