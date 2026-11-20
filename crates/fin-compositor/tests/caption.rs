//! Caption layers (6D Task 20): a caption's picture is its block raster placed at its origin in
//! a base box that is the frame itself (`Picture::Part`), so its transform moves it about the
//! frame centre and its crop cuts the frame; its word quads (`PictureProvider::quad`) are drawn
//! after it with the same placement. The reference here (and on wasm32); the GPU within T1 in
//! `caption_parts_gpu_t1`.

mod common;

use std::sync::Arc;

use common::pictures::{Raster, plan, solid};
use fin_compositor::{
    LayerIssue, MattePicture, PartPicture, Picture, PictureProvider, RectF64, RgbaColour,
    RgbaPicture, caption_quads, reference,
};
use fin_core::BlendMode;
use fin_core::eval::{FramePlan, ItemKind, Layer, MaskPlan};
use fin_media::{Range, Size};
use serde_json::json;

const FRAME: (u32, u32) = (200, 100);
const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];

/// A caption's block and quads, each a raster at a frame-px rectangle.
#[derive(Clone)]
struct Parts {
    block: (Raster, RectF64),
    quads: Vec<(Raster, RectF64)>,
    /// The frame (the base box's display size).
    frame: Size,
    /// The mask's matte, if the layer has one.
    matte: Option<Arc<MattePicture>>,
}

fn part(r: &(Raster, RectF64), frame: Size) -> Picture<'_> {
    Picture::Part(PartPicture {
        raster: RgbaPicture {
            size: r.0.size,
            data: &r.0.data,
            colour: RgbaColour::Rec709Encoded,
            display: frame,
        },
        rect: r.1,
    })
}

impl PictureProvider for Parts {
    fn picture(&mut self, l: &Layer) -> Result<Picture<'_>, LayerIssue> {
        assert_eq!(l.kind, ItemKind::Caption);
        Ok(part(&self.block, self.frame))
    }

    fn quad(&mut self, _: &Layer, index: usize) -> Option<Picture<'_>> {
        self.quads.get(index).map(|q| part(q, self.frame))
    }

    fn matte(&mut self, l: &Layer, _: &MaskPlan) -> Result<Arc<MattePicture>, LayerIssue> {
        self.matte.clone().ok_or_else(|| LayerIssue {
            code: "MATTE_MISSING".into(),
            details: json!({ "item": l.item }),
        })
    }
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> RectF64 {
    RectF64 {
        x,
        y,
        width,
        height,
    }
}

fn caption_layer(scale: f64, rotation: f64, position: [f64; 2], crop_left: f64) -> Layer {
    serde_json::from_value(json!({
        "item": "cap1",
        "kind": "caption",
        "track": "C1",
        "local": "0",
        "transform": {
            "position": position,
            "scale": [scale, scale],
            "rotation": rotation,
            "anchor": [0.5, 0.5]
        },
        "crop": { "left": crop_left, "right": 0, "top": 0, "bottom": 0 },
        "opacity": 1,
        "blend": "normal"
    }))
    .unwrap()
}

fn frame_plan(l: Layer) -> FramePlan {
    plan(FRAME.0, FRAME.1, vec![l])
}

/// A red 20 × 10 block at frame px (120, 60).
fn red_block() -> Parts {
    Parts {
        block: (
            solid(20, 10, RED, RgbaColour::Rec709Encoded),
            rect(120.0, 60.0, 20.0, 10.0),
        ),
        quads: Vec::new(),
        frame: Size::new(FRAME.0, FRAME.1),
        matte: None,
    }
}

/// A frame-sized matte, white (shown) left of frame x = 100 and black (hidden) right of it.
fn left_half_matte() -> Arc<MattePicture> {
    let (w, h) = FRAME;
    let luma = (0..h)
        .flat_map(|_| (0..w).map(|x| if x < 100 { 255 } else { 0 }))
        .collect();
    Arc::new(MattePicture {
        size: Size::new(w, h),
        luma,
        range: Range::Full,
    })
}

/// `l` masked by the provider's matte (no choke, feather or invert).
fn masked(mut l: Layer) -> Layer {
    l.mask = Some(
        serde_json::from_value(json!({
            "matte": "m1", "feather": 0, "choke": 0, "invert": false, "time": "0"
        }))
        .unwrap(),
    );
    l
}

/// `l` masked by the provider's matte, choked by `choke` and feathered by `feather` (frame px).
fn masked_by(mut l: Layer, choke: f64, feather: f64) -> Layer {
    l.mask = Some(
        serde_json::from_value(json!({
            "matte": "m1", "feather": feather, "choke": choke, "invert": false, "time": "0"
        }))
        .unwrap(),
    );
    l
}

/// A frame-sized matte in four quadrants about frame (100, 45): white (shown) top left and
/// bottom right, black elsewhere, so a block at x 90…99 meets black to its right above y = 45
/// (a choke erodes into it) and white to its right below (a negative choke dilates into it).
fn checker_matte() -> Arc<MattePicture> {
    let (w, h) = FRAME;
    let luma = (0..h)
        .flat_map(|y| (0..w).map(move |x| if (x < 100) == (y < 45) { 255 } else { 0 }))
        .collect();
    Arc::new(MattePicture {
        size: Size::new(w, h),
        luma,
        range: Range::Full,
    })
}

/// A red block at `r` (frame px, whole) under the checker matte.
fn red_at(r: RectF64) -> Parts {
    let mut parts = red_block();
    parts.block = (
        solid(
            r.width as u32,
            r.height as u32,
            RED,
            RgbaColour::Rec709Encoded,
        ),
        r,
    );
    parts.matte = Some(checker_matte());
    parts
}

/// The choke and feather (frame px) the bounds tests run: shrinking, growing, feathered,
/// both, and a feather wide enough to run on a box mip (Decision 8).
const FILTERS: [(f64, f64); 6] = [
    (3.0, 0.0),
    (-3.0, 0.0),
    (0.0, 4.0),
    (3.0, 4.0),
    (-2.0, 6.0),
    (2.0, 300.0),
];

/// The part rects the bounds tests compare (frame px): the tight block x 90…99, y 40…49; the
/// block grown on every side, as an animated caption's bounds grow; and the whole frame.
const BOUNDS: [(f64, f64, f64, f64); 3] = [
    (90.0, 40.0, 10.0, 10.0),
    (80.0, 36.0, 30.0, 16.0),
    (0.0, 0.0, 200.0, 100.0),
];

fn px(rgba: &[u8], out: Size, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * out.width + x) * 4) as usize;
    rgba[i..i + 4].try_into().unwrap()
}

fn render(l: Layer, parts: &Parts, out: Size) -> Vec<u8> {
    let r = reference::render(&frame_plan(l), &mut parts.clone(), out);
    assert!(r.skipped.is_empty(), "{:?}", r.skipped);
    r.rgba8
}

/// Red at every listed frame px, black at the others (output = frame size).
fn expect(rgba: &[u8], red: &[(u32, u32)], black: &[(u32, u32)], what: &str) {
    let out = Size::new(FRAME.0, FRAME.1);
    for &(x, y) in red {
        assert_eq!(px(rgba, out, x, y), RED, "{what}: red at {x},{y}");
    }
    for &(x, y) in black {
        assert_eq!(
            px(rgba, out, x, y),
            [0, 0, 0, 255],
            "{what}: black at {x},{y}"
        );
    }
}

#[test]
fn caption_layer_transform_about_frame_centre() {
    let parts = red_block();
    let out = Size::new(FRAME.0, FRAME.1);
    // Untransformed: the block at its origin, 1:1.
    let still = render(caption_layer(1.0, 0.0, [0.0; 2], 0.0), &parts, out);
    expect(
        &still,
        &[(120, 60), (139, 69), (130, 65)],
        &[(119, 65), (140, 65), (130, 70)],
        "still",
    );
    // Scale 2 about the frame centre (100, 50): (120, 60)–(140, 70) lands at (140, 70)–(180, 90).
    let big = render(caption_layer(2.0, 0.0, [0.0; 2], 0.0), &parts, out);
    expect(
        &big,
        &[(140, 70), (179, 89), (160, 80)],
        &[(130, 65), (139, 80), (181, 80)],
        "×2",
    );
    // Rotated 180° about the frame centre: at (60, 30)–(80, 40).
    let turned = render(caption_layer(1.0, 180.0, [0.0; 2], 0.0), &parts, out);
    expect(
        &turned,
        &[(60, 30), (79, 39)],
        &[(120, 60), (59, 35)],
        "180°",
    );
    // Moved by its position.
    let moved = render(caption_layer(1.0, 0.0, [-20.0, 5.0], 0.0), &parts, out);
    expect(
        &moved,
        &[(100, 65), (119, 74)],
        &[(120, 60), (99, 70)],
        "moved",
    );
    // The crop cuts the frame (its base box): 65 % from the left is x = 130.
    let cut = render(caption_layer(1.0, 0.0, [0.0; 2], 0.65), &parts, out);
    expect(
        &cut,
        &[(130, 65), (139, 65)],
        &[(129, 65), (121, 65)],
        "cropped",
    );
    // At twice the output size, the frame's px are two output px.
    let out2 = Size::new(FRAME.0 * 2, FRAME.1 * 2);
    let double = render(caption_layer(1.0, 0.0, [0.0; 2], 0.0), &parts, out2);
    assert_eq!(px(&double, out2, 240, 120), RED);
    assert_eq!(px(&double, out2, 279, 139), RED);
    assert_eq!(px(&double, out2, 280, 130), [0, 0, 0, 255]);
}

/// A crop that leaves nothing of the block draws nothing, with no skip (the layer is not in
/// the frame).
#[test]
fn caption_cropped_away_draws_nothing() {
    let parts = red_block();
    let out = Size::new(FRAME.0, FRAME.1);
    let r = reference::render(
        &frame_plan(caption_layer(1.0, 0.0, [0.0; 2], 0.75)),
        &mut parts.clone(),
        out,
    );
    assert!(r.skipped.is_empty(), "{:?}", r.skipped);
    assert!(r.rgba8.chunks(4).all(|p| p == [0, 0, 0, 255]));
}

/// Word quads are drawn over the block with the layer's placement.
#[test]
fn caption_quads_drawn_over_block() {
    let mut parts = red_block();
    // A green quad over the block's right half and past it, drawn at ×2 (40 × 20 texels for
    // 20 × 10 frame px).
    parts.quads.push((
        solid(40, 20, GREEN, RgbaColour::Rec709Encoded),
        rect(130.0, 62.0, 20.0, 10.0),
    ));
    let out = Size::new(FRAME.0, FRAME.1);
    let rgba = render(caption_layer(1.0, 0.0, [0.0; 2], 0.0), &parts, out);
    assert_eq!(px(&rgba, out, 125, 65), RED, "the block");
    assert_eq!(px(&rgba, out, 135, 65), GREEN, "the quad over the block");
    assert_eq!(px(&rgba, out, 145, 70), GREEN, "the quad past the block");
    assert_eq!(px(&rgba, out, 135, 61), RED, "the block above the quad");
    // Scaled about the frame centre with the block.
    let big = render(caption_layer(2.0, 0.0, [0.0; 2], 0.0), &parts, out);
    assert_eq!(px(&big, out, 2 * 145 - 100, 2 * 70 - 50), GREEN);
    assert_eq!(px(&big, out, 2 * 125 - 100, 2 * 65 - 50), RED);
}

/// Which caption layers take quads: normal blending at full opacity without stages.
#[test]
fn caption_quads_only_where_they_compose_as_one() {
    let l = caption_layer(1.0, 0.0, [0.0; 2], 0.0);
    assert!(caption_quads(&l));
    let mut faded = l.clone();
    faded.opacity = 0.5;
    assert!(!caption_quads(&faded));
    let mut multiply = l.clone();
    multiply.blend = BlendMode::Multiply;
    assert!(!caption_quads(&multiply));
    let mut blurred = l;
    blurred.effects = serde_json::from_value(json!([
        { "id": "e1", "kind": "blur", "params": { "radius": 2.0 } }
    ]))
    .unwrap();
    assert!(!caption_quads(&blurred));
}

/// An empty part rectangle is not readable: `UNSUPPORTED_PIXEL_FORMAT`, not drawn.
#[test]
fn caption_part_with_an_empty_rect_is_refused() {
    let mut parts = red_block();
    parts.block.1 = rect(120.0, 60.0, 0.0, 10.0);
    let out = Size::new(FRAME.0, FRAME.1);
    let r = reference::render(
        &frame_plan(caption_layer(1.0, 0.0, [0.0; 2], 0.0)),
        &mut parts,
        out,
    );
    assert_eq!(r.skipped.len(), 1, "{:?}", r.skipped);
    assert_eq!(r.skipped[0].code, "UNSUPPORTED_PIXEL_FORMAT");
}

/// A caption's matte is mapped onto its base box, the frame (spec §11.3: the matte covers the
/// masked picture's display box), not stretched over its tight block raster: a block entirely
/// in the matte's black half is hidden, one in its white half is shown.
#[test]
fn caption_matte_in_frame_space() {
    let mut parts = red_block();
    parts.matte = Some(left_half_matte());
    let out = Size::new(FRAME.0, FRAME.1);
    let l = masked(caption_layer(1.0, 0.0, [0.0; 2], 0.0));
    let hidden = render(l.clone(), &parts, out);
    expect(
        &hidden,
        &[],
        &[(121, 61), (125, 65), (138, 68)],
        "right half",
    );
    parts.block.1 = rect(40.0, 60.0, 20.0, 10.0);
    let shown = render(l, &parts, out);
    expect(&shown, &[(41, 61), (50, 65), (58, 68)], &[], "left half");
}

/// The mask stays put in frame space while an animated caption's raster bounds change from
/// frame to frame: blocks of different extents across the matte's edge (x = 100) are each cut
/// at it.
#[test]
fn caption_matte_fixed_while_bounds_change() {
    let out = Size::new(FRAME.0, FRAME.1);
    let l = masked(caption_layer(1.0, 0.0, [0.0; 2], 0.0));
    for (x, w) in [(90.0, 20.0), (70.0, 40.0), (96.0, 30.0)] {
        let mut parts = red_block();
        parts.matte = Some(left_half_matte());
        parts.block = (
            solid(w as u32, 10, RED, RgbaColour::Rec709Encoded),
            rect(x, 40.0, w, 10.0),
        );
        let rgba = render(l.clone(), &parts, out);
        let (left, right) = (x as u32, (x + w) as u32 - 1);
        expect(
            &rgba,
            &[(left, 45), (98, 42), (99, 47)],
            &[(100, 45), (101, 42), (right, 47)],
            &format!("block at {x}, {w} wide"),
        );
    }
}

/// The matte's choke and feather are frame-space filters (6D Decision 9 on a caption's base
/// box): an animated caption's block of whatever bounds shows the same frame pixels where it
/// covers the same ones. Erosion, dilation and the feather each see the matte beyond the
/// block's tight raster, so the tight block x 90…99 is cut as the whole-frame one is: with
/// choke 3 frame x 97…99 is hidden above y = 42 though the matte is white there, with choke −3
/// x 97…99 is shown below y = 48 though it is black there.
#[test]
fn caption_matte_filters_independent_of_bounds() {
    let out = Size::new(FRAME.0, FRAME.1);
    for (choke, feather) in FILTERS {
        let l = masked_by(caption_layer(1.0, 0.0, [0.0; 2], 0.0), choke, feather);
        let renders: Vec<Vec<u8>> = BOUNDS
            .iter()
            .map(|&(x, y, w, h)| render(l.clone(), &red_at(rect(x, y, w, h)), out))
            .collect();
        let whole = renders.last().unwrap();
        for (r, b) in renders.iter().zip(BOUNDS) {
            for y in 40..50 {
                for x in 90..100 {
                    assert_eq!(
                        px(r, out, x, y),
                        px(whole, out, x, y),
                        "choke {choke} feather {feather}, part {b:?}: frame px {x},{y}"
                    );
                }
            }
        }
        if (choke, feather) == (3.0, 0.0) {
            expect(
                &renders[0],
                &[(96, 41)],
                &[(97, 41), (98, 41), (96, 42)],
                "choke 3",
            );
        }
        if (choke, feather) == (-3.0, 0.0) {
            expect(
                &renders[0],
                &[(97, 49), (99, 48)],
                &[(96, 49), (93, 49)],
                "choke −3",
            );
        }
    }
}

/// A provider that answers any layer with a red raster, recording the layers it is asked for.
struct Asked(Vec<String>, Raster);

impl PictureProvider for Asked {
    fn picture(&mut self, l: &Layer) -> Result<Picture<'_>, LayerIssue> {
        self.0.push(l.item.clone());
        Ok(Picture::Rgba(RgbaPicture {
            size: self.1.size,
            data: &self.1.data,
            colour: RgbaColour::Rec709Encoded,
            display: self.1.size,
        }))
    }
}

/// Graphic layers (Lottie, 6D Task 23) reach the picture provider as captions do, and its
/// raster is drawn (a provider without frames answers `notYet` itself).
#[test]
fn graphic_layer_reaches_the_provider() {
    let mut l = caption_layer(1.0, 0.0, [0.0; 2], 0.0);
    l.item = "g1".into();
    l.kind = ItemKind::Graphic;
    l.source = serde_json::from_value(json!({ "asset": "lottie1", "time": "0" })).unwrap();
    let mut src = Asked(Vec::new(), solid(4, 2, RED, RgbaColour::Rec709Encoded));
    let out = Size::new(FRAME.0, FRAME.1);
    let r = reference::render(&frame_plan(l), &mut src, out);
    assert!(r.skipped.is_empty(), "{:?}", r.skipped);
    assert_eq!(src.0, ["g1"]);
    assert_eq!(
        px(&r.rgba8, out, 100, 50),
        RED,
        "the raster fills the frame"
    );
}

#[cfg(not(target_os = "wasi"))]
#[test]
fn caption_parts_gpu_t1() {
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
    let mut parts = red_block();
    parts.quads.push((
        common::pictures::gradient(40, 20, 3),
        rect(126.5, 58.25, 20.0, 10.0),
    ));
    parts.matte = Some(left_half_matte());
    let out = Size::new(FRAME.0 * 3 / 2, FRAME.1 * 3 / 2);
    let mut straddling = red_block();
    straddling.block.1 = rect(90.0, 40.0, 20.0, 10.0);
    straddling.matte = Some(left_half_matte());
    for (l, parts) in [
        (caption_layer(1.0, 0.0, [0.0; 2], 0.0), &parts),
        (caption_layer(1.7, 12.0, [-9.5, 4.25], 0.3), &parts),
        (caption_layer(0.4, -30.0, [3.0, 0.0], 0.0), &parts),
        // Masked (no quads: the provider's block alone is drawn, cut at frame x = 100).
        (masked(caption_layer(1.0, 0.0, [0.0; 2], 0.0)), &straddling),
        (
            masked(caption_layer(1.3, 8.0, [4.0, -2.0], 0.0)),
            &straddling,
        ),
    ] {
        let p = frame_plan(l);
        let want = reference::render(&p, &mut parts.clone(), out);
        let got = c.render(&gpu, &p, &mut parts.clone(), out).unwrap();
        assert!(want.skipped.is_empty(), "{:?}", want.skipped);
        assert_eq!(want.skipped, got.skipped);
        let m = t1(&got.rgba8, &want.rgba8);
        assert!(passes(&m), "{m:?}");
        assert_ne!(want.rgba8, vec![0; want.rgba8.len()]);
    }
    // Choked and feathered mattes over blocks of changing bounds (the frame-space filters of
    // `caption_matte_filters_independent_of_bounds`), at 1:1 and on a scaled output.
    for out in [Size::new(FRAME.0, FRAME.1), out] {
        for (choke, feather) in FILTERS {
            let l = masked_by(caption_layer(1.0, 0.0, [0.0; 2], 0.0), choke, feather);
            let p = frame_plan(l);
            let mut first = None;
            for (x, y, w, h) in BOUNDS {
                let parts = red_at(rect(x, y, w, h));
                let want = reference::render(&p, &mut parts.clone(), out);
                let got = c.render(&gpu, &p, &mut parts.clone(), out).unwrap();
                assert!(want.skipped.is_empty(), "{:?}", want.skipped);
                assert_eq!(want.skipped, got.skipped);
                let m = t1(&got.rgba8, &want.rgba8);
                assert!(passes(&m), "choke {choke} feather {feather} {x},{y}: {m:?}");
                if out.width == FRAME.0 {
                    // The GPU's own frame pixels over the tight block agree across bounds.
                    let tight: Vec<[u8; 4]> = (40..50)
                        .flat_map(|y| (90..100).map(move |x| (x, y)))
                        .map(|(x, y)| px(&got.rgba8, out, x, y))
                        .collect();
                    let first = first.get_or_insert_with(|| tight.clone());
                    let m = t1(&tight.concat(), &first.concat());
                    assert!(passes(&m), "choke {choke} feather {feather} {x},{y}: {m:?}");
                }
            }
        }
    }
}
