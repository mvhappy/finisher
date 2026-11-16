//! Caption layers (6D Task 20): a caption's picture is its block raster placed at its origin in
//! a base box that is the frame itself (`Picture::Part`), so its transform moves it about the
//! frame centre and its crop cuts the frame; its word quads (`PictureProvider::quad`) are drawn
//! after it with the same placement. The reference here (and on wasm32); the GPU within T1 in
//! `caption_parts_gpu_t1`.

mod common;

use common::pictures::{Raster, plan, solid};
use fin_compositor::{
    LayerIssue, PartPicture, Picture, PictureProvider, RectF64, RgbaColour, RgbaPicture,
    caption_quads, reference,
};
use fin_core::BlendMode;
use fin_core::eval::{FramePlan, ItemKind, Layer};
use fin_media::Size;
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
    }
}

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
    let out = Size::new(FRAME.0 * 3 / 2, FRAME.1 * 3 / 2);
    for l in [
        caption_layer(1.0, 0.0, [0.0; 2], 0.0),
        caption_layer(1.7, 12.0, [-9.5, 4.25], 0.3),
        caption_layer(0.4, -30.0, [3.0, 0.0], 0.0),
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
}
