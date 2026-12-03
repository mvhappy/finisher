//! The compositor's memory policy (6D Decision 11, Task 15 re-check, `fin_compositor::memory`):
//! the walk charges an upper bound of the frame's working set (accumulations, groups, uploads,
//! one draw's intermediates) before anything is allocated and refuses a draw past the frame cap
//! (`MEDIA_LIMIT {limit: gpuMemory}`) identically in both compositors; the GPU returns a
//! draw's intermediates to its pool once recorded, its pool refuses an allocation past the
//! frame cap (a backstop) and keeps at most the retained cap between frames, least recently
//! used evicted first; the provider is back in the root's frame after a panic inside a group.

use crate::common;

use std::collections::BTreeMap;

use common::pictures::{Rasters, gradient, image_layer, opaque_ramp, plan, solid};
use fin_compositor::memory::testing::with_caps;
use fin_compositor::memory::{
    FRAME_CAP_4K, OUT_TEXEL, RETAINED_CAP_4K, chain_bytes, frame_cap, pair_bytes, px, retained_cap,
    upload_bytes,
};
use fin_compositor::{LayerIssue, Picture, PictureProvider, RenderOutput, RgbaColour, reference};
use fin_core::eval::{EffectPlan, FramePlan, ItemKind, Layer};
use fin_core::{BlendMode, Resolution};
use fin_media::Size;
use serde_json::json;

const OUT: Size = Size {
    width: 64,
    height: 64,
};

fn group(item: &str, side: u32, children: Vec<Layer>) -> Layer {
    let mut l: Layer = serde_json::from_value(json!({
        "item": item, "kind": "nested", "track": "V2", "local": "0",
        "transform": { "position": [0, 0], "scale": [1, 1], "rotation": 0, "anchor": [0.5, 0.5] },
        "crop": { "left": 0, "right": 0, "top": 0, "bottom": 0 },
        "opacity": 1.0, "blend": "normal",
        "nested": { "timeline": format!("tl-{item}"), "time": "0",
                    "resolution": { "width": side, "height": side } },
        "children": []
    }))
    .unwrap();
    l.children = Some(children);
    l
}

fn clip(item: &str, asset: &str, scale: f64, blend: BlendMode) -> Layer {
    let mut l = image_layer(item, asset, blend, 1.0, scale, [0.0, 0.0]);
    l.kind = ItemKind::Clip;
    l
}

fn pictures() -> Rasters {
    let mut r = Rasters(BTreeMap::new());
    r.0.insert(
        "red".into(),
        solid(32, 32, [210, 40, 30, 255], RgbaColour::Rec709Encoded),
    );
    r.0.insert("ramp".into(), opaque_ramp(64, 64));
    r.0.insert("g".into(), gradient(256, 256, 3));
    r
}

/// The caps: 2 GiB a frame and 512 MiB kept between frames up to 4K output, scaled with the
/// output's area above it.
#[test]
fn caps_scale_with_the_output_above_4k() {
    assert_eq!(FRAME_CAP_4K, 2 << 30);
    assert_eq!(RETAINED_CAP_4K, 512 << 20);
    for out in [OUT, Size::new(1920, 1080), Size::new(3840, 2160)] {
        assert_eq!(
            (frame_cap(out), retained_cap(out)),
            (FRAME_CAP_4K, RETAINED_CAP_4K)
        );
    }
    let uhd8 = Size::new(7680, 4320);
    assert_eq!((frame_cap(uhd8), retained_cap(uhd8)), (8 << 30, 2 << 30));
}

/// `MEDIA_LIMIT {limit: gpuMemory}` for `item`, not drawn.
fn is_over(r: &RenderOutput, item: &str) -> bool {
    r.skipped.iter().any(|k| {
        k.item == item && k.code == "MEDIA_LIMIT" && k.details["limit"] == "gpuMemory" && !k.drawn
    })
}

/// A layer whose draw would pass the frame cap is refused before anything is allocated, in the
/// reference as on the GPU, with the bytes it would reach and the cap; the rest of the frame
/// draws.
#[test]
fn a_draw_past_the_cap_is_refused() {
    let blur = EffectPlan {
        id: "fx".into(),
        kind: "blur".into(),
        params: BTreeMap::from([("radius".into(), serde_json::from_value(json!(3.0)).unwrap())]),
    };
    let mut big = image_layer("big", "g", BlendMode::Normal, 1.0, 4.0, [0.0, 0.0]);
    big.effects = vec![blur];
    let p = plan(
        64,
        64,
        vec![clip("base", "ramp", 1.0, BlendMode::Normal), big],
    );
    let cap = 1 << 20;
    let r = with_caps(cap, cap, || reference::render(&p, &mut pictures(), OUT));
    assert_eq!(r.skipped.len(), 1, "{:?}", r.skipped);
    assert!(is_over(&r, "big"), "{:?}", r.skipped);
    assert_eq!(r.skipped[0].details["budget"], cap);
    assert!(r.skipped[0].details["bytes"].as_u64().unwrap() > cap);
    let base = reference::render(
        &plan(64, 64, vec![p.layers[0].clone()]),
        &mut pictures(),
        OUT,
    );
    assert_eq!(r.rgba8, base.rgba8);
    // Under the measured caps it draws.
    let r = reference::render(&p, &mut pictures(), OUT);
    assert!(r.skipped.is_empty(), "{:?}", r.skipped);
}

/// `n` sibling groups of 256² in a 64² root, each holding a small multiply-blended clip.
fn siblings(n: usize) -> FramePlan {
    let layers = (0..n)
        .map(|k| {
            group(
                &format!("n{k}"),
                256,
                vec![clip(&format!("c{k}"), "red", 0.3, BlendMode::Multiply)],
            )
        })
        .collect();
    plan(64, 64, layers)
}

/// The cap that holds `siblings`' frame, one open group (its pair, and room for its own draw)
/// and `k` children's uploads: the frame's pair and output, the group's pair, its draw (its
/// levels and a blend scratch of the frame), `k` uploads of the small clip.
fn sibling_cap(k: u64) -> u64 {
    let g = Size::new(256, 256);
    let frame = pair_bytes(OUT) + px(OUT) * OUT_TEXEL;
    let pop = chain_bytes(g) + px(OUT) * 8;
    frame + pair_bytes(g) + pop + k * upload_bytes(Size::new(32, 32))
}

/// Sibling groups charge their children's uploads cumulatively and every draw's intermediates
/// one draw at a time: with a cap that holds eight children's uploads, the ninth group is drawn
/// up to its own draw (refused at its pop, after its child's upload) and every later one is
/// refused before it is entered, the same way in both compositors.
#[test]
fn sibling_uploads_are_charged_and_refused_past_the_cap() {
    let cap = sibling_cap(8);
    let p = siblings(32);
    let r = with_caps(cap, cap, || reference::render(&p, &mut pictures(), OUT));
    let over: Vec<&str> = r.skipped.iter().map(|k| k.item.as_str()).collect();
    let want: Vec<String> = (8..32).map(|k| format!("n{k}")).collect();
    assert_eq!(over, want, "{:?}", r.skipped);
    assert!((8..32).all(|k| is_over(&r, &format!("n{k}"))));
    let r = reference::render(&p, &mut pictures(), OUT);
    assert!(r.skipped.is_empty(), "{:?}", r.skipped);
}

/// Records the provider's frames and panics fetching the picture of `boom`.
#[derive(Default)]
struct Panicky {
    rasters: Rasters,
    nests: Vec<(Resolution, Size)>,
}

impl PictureProvider for Panicky {
    fn picture(&mut self, l: &Layer) -> Result<Picture<'_>, LayerIssue> {
        assert!(l.item != "boom", "the provider fails");
        self.rasters.picture(l)
    }

    fn nest(&mut self, frame: Resolution, out: Size) {
        self.nests.push((frame, out));
    }
}

/// A panic inside a group (the provider's own) unwinds through the walk, which puts the
/// provider back in the root's frame on the way out.
#[test]
fn provider_back_in_the_root_frame_after_a_panic() {
    let inner = group("n1", 128, vec![clip("boom", "red", 1.0, BlendMode::Normal)]);
    let p = plan(
        64,
        64,
        vec![clip("base", "ramp", 1.0, BlendMode::Normal), inner],
    );
    let mut src = Panicky {
        rasters: pictures(),
        ..Panicky::default()
    };
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        reference::render(&p, &mut src, OUT)
    }));
    assert!(caught.is_err());
    let root = (
        Resolution {
            width: 64,
            height: 64,
        },
        OUT,
    );
    let group = (
        Resolution {
            width: 128,
            height: 128,
        },
        Size::new(128, 128),
    );
    assert_eq!(src.nests, [group, root]);
}

// The GPU (`FIN_GPU`, as `gpu.rs`).

#[cfg(not(target_os = "wasi"))]
fn gpu() -> Option<fin_compositor::Gpu> {
    use fin_compositor::{AdapterChoice, Gpu};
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

/// The GPU refuses the same draws as the reference (the walk decides), and what its pool
/// hands out at once stays under the cap.
#[cfg(not(target_os = "wasi"))]
#[test]
fn the_gpu_refuses_the_same_draws() {
    use fin_compositor::Compositor;
    use fin_compositor::compare::{passes, t1};

    let Some(gpu) = gpu() else { return };
    let cap = sibling_cap(8);
    let p = siblings(32);
    let (want, got, peak) = with_caps(cap, cap, || {
        let want = reference::render(&p, &mut pictures(), OUT);
        let mut c = Compositor::new(&gpu);
        let got = c.render(&gpu, &p, &mut pictures(), OUT).unwrap();
        (want, got, c.pool_stats().peak)
    });
    assert_eq!(got.skipped, want.skipped);
    assert_eq!(got.skipped.len(), 24);
    assert!(peak <= cap, "{peak} > {cap}");
    assert!(passes(&t1(&want.rgba8, &got.rgba8)));
}

/// A draw's levels, stage passes and blend scratch go back to the pool once it is recorded:
/// 1, 8 and 32 sibling groups hand out at most one draw's intermediates at once, plus their
/// uploads (the review's probe: 1.8, 6.7 and 23.5 MB before).
#[cfg(not(target_os = "wasi"))]
#[test]
fn sibling_intermediates_go_back_to_the_pool() {
    use fin_compositor::Compositor;

    let Some(gpu) = gpu() else { return };
    let peak = |n: usize| {
        let mut c = Compositor::new(&gpu);
        let r = c.render(&gpu, &siblings(n), &mut pictures(), OUT).unwrap();
        assert!(r.skipped.is_empty(), "{:?}", r.skipped);
        c.pool_stats()
    };
    let one = peak(1);
    for n in [8, 32] {
        let s = peak(n);
        let uploads = (n as u64 - 1) * 32 * 32 * 4;
        assert!(s.peak <= one.peak + uploads, "{n}: {s:?} against {one:?}");
    }
}

/// Frames whose group changes size every time keep the pool under the retained cap (least
/// recently used evicted when each frame ends), where it grew with every size before.
#[cfg(not(target_os = "wasi"))]
#[test]
fn retained_bytes_stay_under_the_cap_across_changing_sizes() {
    use fin_compositor::Compositor;

    let Some(gpu) = gpu() else { return };
    let retained = 1 << 20;
    let mut c = Compositor::new(&gpu);
    with_caps(FRAME_CAP_4K, retained, || {
        for side in 128..144 {
            let p = plan(
                64,
                64,
                vec![group(
                    "n1",
                    side,
                    vec![clip("c", "red", 0.5, BlendMode::Normal)],
                )],
            );
            let r = c.render(&gpu, &p, &mut pictures(), OUT).unwrap();
            assert!(r.skipped.is_empty());
            let s = c.pool_stats();
            assert!(s.bytes <= retained, "side {side}: {s:?}");
        }
    });
    // Under the measured cap too (the same sequence keeps far less than 512 MiB).
    let mut c = Compositor::new(&gpu);
    for side in 128..144 {
        let p = plan(64, 64, vec![group("n1", side, vec![])]);
        c.render(&gpu, &p, &mut pictures(), OUT).unwrap();
        assert!(c.pool_stats().bytes <= RETAINED_CAP_4K);
    }
}

/// Eviction keeps reuse working: a steady frame allocates nothing after its first, and two
/// frames taking turns allocate nothing after one of each, while both fit the retained cap;
/// with a cap that holds only one of them, each frame evicts the other's and stays under it.
#[cfg(not(target_os = "wasi"))]
#[test]
fn eviction_keeps_reuse_working() {
    use fin_compositor::Compositor;

    let Some(gpu) = gpu() else { return };
    let a = siblings(2);
    let b = plan(
        64,
        64,
        vec![group(
            "n1",
            200,
            vec![clip("c", "red", 0.4, BlendMode::Screen)],
        )],
    );
    let mut c = Compositor::new(&gpu);
    c.render(&gpu, &a, &mut pictures(), OUT).unwrap();
    let after_a = c.pool_stats();
    for _ in 0..3 {
        c.render(&gpu, &a, &mut pictures(), OUT).unwrap();
    }
    assert_eq!(c.pool_stats().created, after_a.created, "steady");
    c.render(&gpu, &b, &mut pictures(), OUT).unwrap();
    let both = c.pool_stats();
    for _ in 0..3 {
        c.render(&gpu, &a, &mut pictures(), OUT).unwrap();
        c.render(&gpu, &b, &mut pictures(), OUT).unwrap();
    }
    assert_eq!(c.pool_stats().created, both.created, "taking turns");

    let retained = after_a.bytes;
    let mut c = Compositor::new(&gpu);
    with_caps(FRAME_CAP_4K, retained, || {
        for _ in 0..3 {
            c.render(&gpu, &a, &mut pictures(), OUT).unwrap();
            assert!(c.pool_stats().bytes <= retained);
            c.render(&gpu, &b, &mut pictures(), OUT).unwrap();
            assert!(c.pool_stats().bytes <= retained);
        }
    });
}

/// The pool's own cap is a backstop for what the walk does not plan (a scale): an allocation
/// past it fails `MEDIA_LIMIT {limit: gpuMemory}` before it is made.
#[cfg(not(target_os = "wasi"))]
#[test]
fn the_pool_refuses_past_the_frame_cap() {
    use fin_compositor::{Compositor, SourceFrame};
    use fin_media::testing::pattern;
    use fin_media::{ColourTags, PixelFormat, Rotation};

    let Some(gpu) = gpu() else { return };
    let f = pattern(1, 320, 180, 9);
    let src = SourceFrame {
        format: PixelFormat::I420,
        size: Size::new(320, 180),
        planes: [&f.y, &f.u, &f.v],
        strides: [320, 160, 160],
        colour: ColourTags::BT709.resolve_defaults(180),
        hdr: None,
        rotation: Rotation::R0,
        pixel_aspect: fin_core::Rational::from_int(1),
        display: None,
    };
    let mut c = Compositor::new(&gpu);
    let e = with_caps(64 << 10, 64 << 10, || {
        c.scale_rgba8(&gpu, &src, Size::new(160, 90))
    })
    .unwrap_err();
    assert_eq!(e.code, "MEDIA_LIMIT");
    assert_eq!(e.details["limit"], "gpuMemory", "{e:?}");
    assert!(c.pool_stats().bytes <= 64 << 10);
    assert!(c.scale_rgba8(&gpu, &src, Size::new(160, 90)).is_ok());
}

// GPU and reference parity under the frame cap (Task 15 second re-check): the walk refuses,
// the pool's backstop never fires, for root and nested transitions, adjustment layers and
// layers drawn onto both sides of an open transition, and blended clips (6D Task 28).

/// A transition's side.
#[cfg(not(target_os = "wasi"))]
fn side(mut l: Layer, kind: &str, role: &str) -> Layer {
    l.transition = Some(common::transitions::transition(kind, "linear", 0.4, role));
    l
}

fn blur(radius: f64) -> EffectPlan {
    EffectPlan {
        id: "fxb".into(),
        kind: "blur".into(),
        params: BTreeMap::from([(
            "radius".into(),
            serde_json::from_value(json!(radius)).unwrap(),
        )]),
    }
}

/// The review's repro: eight small images (uploads held to the frame's end), then a root
/// dissolve; the cap holds the frame, the eight uploads and one draw.
#[cfg(not(target_os = "wasi"))]
fn root_transition_after_uploads() -> (FramePlan, u64) {
    let small = |item: &str| image_layer(item, "red", BlendMode::Multiply, 1.0, 0.3, [0.0, 0.0]);
    let mut layers: Vec<Layer> = (0..8).map(|k| small(&format!("s{k}"))).collect();
    layers.push(side(small("a"), "crossfade", "out"));
    layers.push(side(small("b"), "crossfade", "in"));
    let frame = pair_bytes(OUT) + px(OUT) * OUT_TEXEL;
    let red = Size::new(32, 32);
    let cap = frame + 8 * upload_bytes(red) + chain_bytes(red) + px(OUT) * 8;
    assert_eq!(cap, 160_456);
    (plan(64, 64, layers), cap)
}

/// The review's sweep plan: a root dissolve whose incoming side is a blurred group holding a
/// blurred, LUT-graded child, an adjustment layer and a transition into a blurred nested
/// group; a root adjustment layer, small images and several blend modes.
#[cfg(not(target_os = "wasi"))]
fn complex() -> FramePlan {
    use common::chains::asset_effect;
    let img = |item: &str, asset: &str, scale: f64, blend: BlendMode| {
        let mut l = image_layer(item, asset, blend, 0.9, scale, [1.0, 2.0]);
        l.kind = ItemKind::Clip;
        l
    };
    let mut x = img("x", "g", 0.5, BlendMode::Screen);
    x.effects = vec![blur(2.0), asset_effect("fxl", "lut", "lut1")];
    let mut inner = group("g2", 64, vec![img("y", "g", 0.7, BlendMode::Multiply)]);
    inner.effects = vec![blur(1.5)];
    let mut g1 = group(
        "g1",
        128,
        vec![
            x,
            common::transitions::adjustment("adj", 0.7, vec![blur(1.0)]),
            side(img("t1", "red", 1.0, BlendMode::Normal), "dissolve", "out"),
            side(inner, "dissolve", "in"),
            img("z", "red", 0.4, BlendMode::Overlay),
        ],
    );
    g1.effects = vec![blur(1.0)];
    let mut layers = vec![img("base", "ramp", 1.0, BlendMode::Normal)];
    for k in 0..4 {
        layers.push(img(&format!("s{k}"), "red", 0.3, BlendMode::Multiply));
    }
    layers.push(side(
        img("ra", "g", 0.8, BlendMode::Normal),
        "dissolve",
        "out",
    ));
    layers.push(side(g1, "dissolve", "in"));
    layers.push(common::transitions::adjustment(
        "adj2",
        0.5,
        vec![blur(2.0)],
    ));
    layers.push(img("top", "red", 0.5, BlendMode::Add));
    plan(64, 64, layers)
}

/// Layers drawn onto both sides of an open root transition (between its sides: a picture with
/// a blur, a group, small images), an adjustment layer as the incoming side.
#[cfg(not(target_os = "wasi"))]
fn both_sides() -> FramePlan {
    let mut between = image_layer("m", "g", BlendMode::Overlay, 0.8, 0.6, [-3.0, 2.0]);
    between.effects = vec![blur(1.5)];
    let mut layers = vec![
        clip("base", "ramp", 1.0, BlendMode::Normal),
        side(clip("a", "red", 0.9, BlendMode::Normal), "crossfade", "out"),
        between,
        group("n1", 96, vec![clip("c", "red", 0.5, BlendMode::Screen)]),
    ];
    for k in 0..3 {
        layers.push(clip(&format!("s{k}"), "red", 0.2, BlendMode::Multiply));
    }
    layers.push(side(
        common::transitions::adjustment("adj", 0.8, vec![blur(2.0)]),
        "crossfade",
        "in",
    ));
    plan(64, 64, layers)
}

/// Masks (Task 16): a masked clip of the 256² gradient scaled ×4 (so it is processed at its
/// full 256², a texel a timeline px) whose choke of 240 px runs strided (a contiguous pass of
/// 64, one of 64 taps 2 apart, a contiguous rest of 48: `masks_plan_runs_a_strided_choke`); a
/// masked group with a wide feather (its alpha's box mip); and a masked adjustment layer
/// (choke 70, capped at the 64-px frame's 63: contiguous) with a feather, over a base; the
/// staged provider's matte for every mask.
fn masks() -> FramePlan {
    let mask = |choke: f64, feather: f64, invert: bool| {
        Some(fin_core::eval::MaskPlan {
            choke,
            feather,
            invert,
            ..common::chains::mask("m1")
        })
    };
    let mut c = clip("mc", "g", 4.0, BlendMode::Normal);
    c.mask = mask(240.0, 3.0, false);
    let mut g = group("mg", 96, vec![clip("gc", "ramp", 1.0, BlendMode::Normal)]);
    g.mask = mask(0.0, 60.0, true);
    let mut a = clip("ma", "g", 1.0, BlendMode::Normal);
    a.kind = ItemKind::Adjustment;
    a.source = None;
    a.effects = vec![blur(1.0)];
    a.mask = mask(70.0, 4.0, false);
    plan(
        64,
        64,
        vec![clip("base", "ramp", 1.0, BlendMode::Normal), c, g, a],
    )
}

/// The masks plan's clip runs a strided choke: built as the walk builds it (its placement's
/// processed level and axis scale), its mask stage's horizontal choke passes are 64 taps 1
/// apart, 64 taps 2 apart and 48 taps 1 apart.
#[test]
fn masks_plan_runs_a_strided_choke() {
    use fin_compositor::placement::{axis_scale, place};
    use fin_compositor::stages::{Resources, StageChain, StageContext};
    let p = masks();
    let l = &p.layers[1];
    let size = Size::new(256, 256);
    let at = place(l, size, size, fin_media::Rotation::R0, p.resolution, OUT).unwrap();
    let (level, processed) = StageChain::processed_size(size, at.level);
    assert_eq!((level, processed), (0, size));
    let context = StageContext {
        level,
        processed,
        axis_scale: axis_scale(&at, processed),
        input_level: 0,
        rotation: fin_media::Rotation::R0,
        part: None,
        frame: None,
    };
    let res = Resources {
        luts: BTreeMap::new(),
        matte: Some(Ok(std::sync::Arc::new(common::chains::test_matte()))),
        ..Resources::default()
    };
    let (chain, _) = StageChain::build(l, context, &res);
    let chokes: Vec<(f32, f32)> = chain.stages[0]
        .passes
        .iter()
        .filter(|p| p.shader().is_some_and(|s| s.entry == "fs_choke_h"))
        .map(|p| (p.uniforms[0], p.uniforms[1]))
        .collect();
    assert_eq!(chokes, [(64.0, 1.0), (64.0, 2.0), (48.0, 1.0)]);
}

/// A part picture's matte (6D Task 20) filters on a domain larger than the part (`stages::matte`,
/// **Parts**): a 10 × 10 caption block at (90, 40) of a 200 × 100 frame, choked by 3 and
/// feathered by 4 px (7 texels of reach: a 24 × 24 domain) charges its alpha, choke and
/// feather passes at the domain's size, not the part's.
#[test]
fn a_part_matte_domain_is_charged_at_its_size() {
    use fin_compositor::memory::stage_bytes;
    use fin_compositor::placement::part_in_display;
    use fin_compositor::stages::{
        PassFormat, PassOp, PassSize, Resources, StageChain, StageContext,
    };
    let mut l = clip("cap", "g", 1.0, BlendMode::Normal);
    l.mask = Some(fin_core::eval::MaskPlan {
        choke: 3.0,
        feather: 4.0,
        ..common::chains::mask("m1")
    });
    let frame = Size::new(200, 100);
    let part = fin_compositor::RectF64 {
        x: 90.0,
        y: 40.0,
        width: 10.0,
        height: 10.0,
    };
    let processed = Size::new(10, 10);
    let context = StageContext {
        level: 0,
        processed,
        axis_scale: [1.0, 1.0],
        input_level: 0,
        rotation: fin_media::Rotation::R0,
        part: Some(part_in_display(part, frame)),
        frame: None,
    };
    let res = Resources {
        luts: BTreeMap::new(),
        matte: Some(Ok(std::sync::Arc::new(fin_compositor::MattePicture {
            size: frame,
            luma: vec![255; 200 * 100],
            range: fin_media::Range::Full,
        }))),
        ..Resources::default()
    };
    let (chain, left) = StageChain::build(&l, context, &res);
    assert!(left.is_empty(), "{left:?}");
    let passes = &chain.stages[0].passes;
    assert_eq!(passes[0].size, PassSize::Texels(Size::new(24, 24)));
    assert!(passes.iter().all(|p| p.op != PassOp::BoxDown));
    let single = passes
        .iter()
        .filter(|p| p.format == PassFormat::Single)
        .count() as u64;
    assert_eq!(
        single, 5,
        "alpha, a choke pass each way, a feather pass each way"
    );
    assert_eq!(
        stage_bytes(&chain),
        single * 24 * 24 * 2 + px(processed) * 8 + chain_bytes(processed)
    );
}

/// The provider of the parity plans (with the corpus LUT for `lut1`).
#[cfg(not(target_os = "wasi"))]
fn staged() -> common::chains::Staged {
    common::chains::Staged::new(pictures())
}

/// [`staged`] whose blended clips blend each picture with a second one of its size (6D Task
/// 28).
#[cfg(not(target_os = "wasi"))]
fn blending() -> common::chains::Staged {
    let mut s = staged();
    s.second.0.insert(
        "red".into(),
        solid(32, 32, [20, 200, 90, 255], RgbaColour::Rec709Encoded),
    );
    s.second.0.insert("ramp".into(), gradient(64, 64, 9));
    s.second.0.insert("g".into(), gradient(256, 256, 5));
    s
}

/// Blended clips (6D Task 28: a second upload and the mix's targets each) everywhere a draw is
/// charged: the base, both sides of a root crossfade, a blurred clip between them (drawn onto
/// both), a group's child, and under an adjustment layer.
#[cfg(not(target_os = "wasi"))]
fn frame_blend() -> FramePlan {
    let blended = |mut l: Layer| {
        l.frame_blend = fin_core::FrameBlend::Blend;
        l
    };
    let mut between = blended(clip("m", "g", 0.6, BlendMode::Overlay));
    between.effects = vec![blur(1.5)];
    let layers = vec![
        blended(clip("base", "ramp", 1.0, BlendMode::Normal)),
        side(
            blended(clip("a", "red", 0.9, BlendMode::Normal)),
            "crossfade",
            "out",
        ),
        between,
        group(
            "n1",
            96,
            vec![blended(clip("c", "g", 0.5, BlendMode::Screen))],
        ),
        side(
            blended(clip("b", "red", 0.7, BlendMode::Multiply)),
            "crossfade",
            "in",
        ),
        common::transitions::adjustment("adj", 0.8, vec![blur(2.0)]),
    ];
    plan(64, 64, layers)
}

/// The smallest cap that holds the frame itself: its pair, its output and a root
/// transition's upper pair. (At the real caps it always fits, `root_fits_the_real_caps`.)
#[cfg(not(target_os = "wasi"))]
fn root_floor() -> u64 {
    2 * pair_bytes(OUT) + px(OUT) * OUT_TEXEL
}

/// The frame's own accumulations, output and a root transition's upper pair fit the real
/// caps at every output size the GPU can make (up to 8192²).
#[test]
fn root_fits_the_real_caps() {
    for side in [64, 1080, 2160, 4096, 7680, 8192] {
        let out = Size::new(side, side);
        let root = 2 * pair_bytes(out) + px(out) * OUT_TEXEL;
        assert!(
            root <= frame_cap(out),
            "{out:?}: {root} > {}",
            frame_cap(out)
        );
    }
}

/// The review's repro: the reference skips the transition's sides; the GPU must render the
/// same frame, not fail it in the pool.
#[cfg(not(target_os = "wasi"))]
#[test]
fn root_transition_after_uploads_parity() {
    use fin_compositor::Compositor;

    let Some(gpu) = gpu() else { return };
    let (p, cap) = root_transition_after_uploads();
    let (want, got) = with_caps(cap, cap, || {
        let want = reference::render(&p, &mut pictures(), OUT);
        let mut c = Compositor::new(&gpu);
        (want, c.render(&gpu, &p, &mut pictures(), OUT))
    });
    let got = got.expect("the GPU renders the frame the reference renders");
    assert_eq!(got.skipped, want.skipped);
    assert!(!want.skipped.is_empty(), "the cap refuses something");
}

/// Caps from the frame's floor up in 24 KB steps, until the reference refuses nothing (the
/// review swept to 8 MB in 6 KB steps; past that cap nothing changes): at every cap the GPU
/// renders each parity plan with the reference's skips (none unlimited), never failing in the
/// pool, and what its pool hands out stays under the cap.
#[cfg(not(target_os = "wasi"))]
#[test]
fn gpu_and_reference_refuse_alike_at_every_cap() {
    use fin_compositor::Compositor;

    let Some(gpu) = gpu() else { return };
    let plans = [
        ("repro", root_transition_after_uploads().0),
        ("complex", complex()),
        ("both-sides", both_sides()),
        ("masks", masks()),
        ("frame-blend", frame_blend()),
    ];
    let mut bad = Vec::new();
    for (name, p) in &plans {
        let staged: fn() -> common::chains::Staged = if *name == "frame-blend" {
            blending
        } else {
            staged
        };
        let full = reference::render(p, &mut staged(), OUT);
        assert!(full.skipped.is_empty(), "{name}: {:?}", full.skipped);
        let mut refused = 0;
        let mut cap = root_floor();
        while cap < 8_000_000 {
            let (want, got, peak) = with_caps(cap, cap, || {
                let want = reference::render(p, &mut staged(), OUT);
                let mut c = Compositor::new(&gpu);
                let got = c.render(&gpu, p, &mut staged(), OUT);
                (want, got, c.pool_stats().peak)
            });
            let done = want.skipped.is_empty();
            refused += usize::from(!done);
            match got {
                Err(e) => bad.push(format!("{name} at {cap}: {} {}", e.code, e.details)),
                Ok(r) if r.skipped != want.skipped => {
                    bad.push(format!("{name} at {cap}: skips differ"));
                }
                Ok(_) if peak > cap => bad.push(format!("{name} at {cap}: peak {peak}")),
                Ok(_) => {}
            }
            if done {
                break;
            }
            cap += 24 << 10;
        }
        assert!(refused > 0, "{name}: the sweep refuses something");
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
