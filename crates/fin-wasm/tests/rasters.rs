//! The client's rasters (6F Task 10, Decision 16): images and SVG drawn by `fin-wasm` exactly as
//! the look's worker draws them, and SVG only behind a passing verdict of the same bytes.
//!
//! The corpus is generated here (PNG and lossless WebP by the `fin-graphics` fixture writers,
//! the test JPEG writer, an SVG string) plus libwebp's real lossy and lossless files from
//! `fin-graphics`' tests; `tests/golden/rasters.json` holds each case's bytes and raster hash so
//! `tests/node/t0.mjs` feeds the very same bytes to the wasm32 build. The committed bytes are the
//! files T0 is asserted on; the fixture writers' output is held to the same *raster*, never to the
//! same encoding (a PNG's deflate stream follows whichever `flate2` backend feature unification
//! picks: `zip`'s `zlib-rs` in a workspace build, `miniz_oxide` alone). PNG and WebP hashes are T0
//! on every architecture and under wasm; JPEG and SVG hashes are per architecture (6D Decision
//! 25), recorded for x86_64 and asserted only under `FIN_ASSERT_ARCH_HASHES=1`.
//! `FIN_RASTERS_BLESS=1` rewrites the golden (refused under `CI`).
//!
//! The "worker raster" these compare with is a copy of the look worker's call (`worker_image`,
//! `worker_svg`: `fin-workers`' `media/images.rs` and `media/svgs.rs`), since fin-wasm cannot
//! link fin-workers; the committed hashes and `fin-graphics`' own pins are what tie them.
#![cfg(feature = "main")]

use std::sync::Arc;

use fin_graphics::image::testing::{self, JpegMode, Meta};
use fin_graphics::image::{ImageColour, ImageLimits, decode, icc};
use fin_media::Size;
use fin_text::FontBytes;
use fin_wasm::core::rasters::{self, SvgPass};
use serde_json::{Value, json};

#[path = "../../fin-graphics/tests/support/webp_hex.rs"]
#[allow(dead_code)]
mod webp_hex;

const GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/rasters.json");

/// `fin-graphics`' own pins of libwebp's files (FNV-1a 64 of the premultiplied RGBA8, committed
/// by 6D Task 13 in `crates/fin-graphics/tests/image.rs`): the client must give the same pixels.
const LIBWEBP_PINS: [(&str, u64); 3] = [
    ("webp_libwebp_lossy_16x16", 0x2315_220c_eb29_50e8),
    ("webp_libwebp_lossless_128x96", 0x07e3_58ec_f5df_ec81),
    ("webp_libwebp_lossy_alpha_256x192", 0x8e70_8a52_1fc2_78fa),
];

const SHAPES: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="48" viewBox="0 0 64 48">
  <defs><linearGradient id="g" x1="0" x2="1"><stop offset="0" stop-color="#ff0000"/><stop offset="1" stop-color="#0000ff" stop-opacity="0.5"/></linearGradient></defs>
  <rect width="64" height="20" fill="url(#g)"/>
  <path d="M4 44 L30 24 L56 44 Z" fill="#00aa00" fill-opacity="0.75"/>
  <circle cx="48" cy="30" r="10" fill="none" stroke="#202020" stroke-width="3"/>
</svg>"##;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tier {
    /// The same raster on every architecture and under wasm.
    T0,
    /// SIMD dependencies (6D Decision 25): hashed per architecture, informational.
    PerArch,
}

struct Case {
    name: &'static str,
    kind: &'static str,
    tier: Tier,
    bytes: Vec<u8>,
    /// SVG only: the layer's scale and the raster the check drew.
    scale: f64,
    checked: Size,
}

fn image(name: &'static str, tier: Tier, bytes: Vec<u8>) -> Case {
    Case {
        name,
        kind: "image",
        tier,
        bytes,
        scale: 1.0,
        checked: Size::new(0, 0),
    }
}

fn pattern(w: u32, h: u32) -> Vec<u8> {
    let mut px = Vec::new();
    for y in 0..h {
        for x in 0..w {
            px.extend([
                (x * 7) as u8,
                (y * 11) as u8,
                ((x + y) * 5) as u8,
                ((x * y * 3) % 256) as u8,
            ]);
        }
    }
    px
}

fn rgb(w: u32, h: u32) -> Vec<u8> {
    let mut px = Vec::new();
    for y in 0..h {
        for x in 0..w {
            px.extend([(x * 6 + 20) as u8, (y * 8 + 30) as u8, 128 + (x + y) as u8]);
        }
    }
    px
}

fn corpus() -> Vec<Case> {
    let (w, h) = (37, 23);
    let px = pattern(w, h);
    let px16: Vec<u16> = px
        .iter()
        .map(|&v| u16::from(v) * 256 + u16::from(v) / 2)
        .collect();
    let p3 = Meta {
        icc: Some(testing::icc_rgb(
            icc::colorants(icc::DISPLAY_P3, icc::D65_XY),
            icc::D50,
            2.2,
        )),
        ..Meta::default()
    };
    let rotated = Meta {
        exif: Some(testing::exif_orientation(6)),
        ..Meta::default()
    };
    let hex = webp_hex::bytes;
    vec![
        image(
            "png_rgba_alpha_37x23",
            Tier::T0,
            testing::png(w, h, &px, &Meta::default()),
        ),
        image("png16_37x23", Tier::T0, testing::png16(w, h, &px16)),
        image(
            "png_interlaced_37x23",
            Tier::T0,
            testing::png_interlaced(w, h, &px),
        ),
        image(
            "png_display_p3_37x23",
            Tier::T0,
            testing::png(w, h, &px, &p3),
        ),
        image(
            "png_exif_orientation6_37x23",
            Tier::T0,
            testing::png(w, h, &px, &rotated),
        ),
        image(
            "webp_lossless_alpha_37x23",
            Tier::T0,
            testing::webp_lossless(w, h, &px, &Meta::default()),
        ),
        image(
            "webp_libwebp_lossy_16x16",
            Tier::T0,
            hex(webp_hex::LOSSY_TESTSRC2_16X16),
        ),
        image(
            "webp_libwebp_lossless_128x96",
            Tier::T0,
            hex(webp_hex::LOSSLESS_TESTSRC2_128X96),
        ),
        image(
            "webp_libwebp_lossy_alpha_256x192",
            Tier::T0,
            hex(webp_hex::LOSSY_ALPHA_GRADIENTS_256X192),
        ),
        image(
            "jpeg_baseline_32x24",
            Tier::PerArch,
            testing::jpeg(32, 24, &rgb(32, 24), JpegMode::Baseline, &Meta::default()),
        ),
        image(
            "jpeg_progressive_21x13",
            Tier::PerArch,
            testing::jpeg(
                21,
                13,
                &rgb(21, 13),
                JpegMode::Progressive,
                &Meta::default(),
            ),
        ),
        Case {
            name: "svg_shapes_64x48_scale2",
            kind: "svg",
            tier: Tier::PerArch,
            bytes: SHAPES.as_bytes().to_vec(),
            scale: 2.0,
            checked: fin_graphics::svg::largest_raster(Size::new(64, 48)),
        },
    ]
}

fn blake3(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// The bytes of a golden case (`bytes`, base64).
fn unbase64(text: &str) -> Vec<u8> {
    let val = |c: u8| B64.iter().position(|&b| b == c).expect("base64") as u32;
    let mut out = Vec::new();
    for q in text.as_bytes().chunks(4) {
        let pad = q.iter().filter(|&&c| c == b'=').count();
        let n = q
            .iter()
            .map(|&c| if c == b'=' { 0 } else { val(c) })
            .fold(0u32, |n, v| (n << 6) | v);
        out.extend(&n.to_be_bytes()[1..4 - pad]);
    }
    out
}

fn base64(bytes: &[u8]) -> String {
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= c.len() {
                out.push(char::from(B64[((n >> (18 - 6 * i)) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// What the look's worker draws for an image (`fin-workers` `media/images.rs`: the default
/// limits' decode).
fn worker_image(bytes: &[u8]) -> fin_graphics::image::DecodedImage {
    decode(bytes, &ImageLimits::default()).expect("the worker decodes it")
}

struct NoFonts;

impl FontBytes for NoFonts {
    fn get(&self, _: &str) -> Option<Arc<[u8]>> {
        None
    }
}

/// What the look's worker draws for an SVG at `size` (`fin-workers` `media/svgs.rs` `draw`: no
/// pinned faces yet).
fn worker_svg(bytes: &[u8], size: Size) -> Vec<u8> {
    let tree = fin_graphics::svg::load(bytes, &NoFonts, &[]).expect("converts");
    fin_graphics::svg::raster(&tree, size).expect("draws")
}

fn colour(c: ImageColour) -> &'static str {
    match c {
        ImageColour::Srgb => "srgb",
        ImageColour::DisplayP3 => "displayP3",
    }
}

fn pass_of(bytes: &[u8], raster: Size) -> SvgPass {
    SvgPass {
        blake3: blake3(bytes),
        raster,
    }
}

/// One case as the golden records it, computed on this machine.
fn entry(c: &Case) -> Value {
    let (w, h, display, rgba, col) = if c.kind == "svg" {
        let r = rasters::svg(&c.bytes, Some(&pass_of(&c.bytes, c.checked)), c.scale)
            .expect("the SVG draws");
        (r.size.width, r.size.height, Some(r.display), r.rgba, "srgb")
    } else {
        let r = rasters::image(&c.bytes).expect("the image decodes");
        (
            r.width,
            r.height,
            None,
            r.rgba8_premultiplied,
            colour(r.colour),
        )
    };
    let mut e = json!({
        "name": c.name, "kind": c.kind, "tier": if c.tier == Tier::T0 { "T0" } else { "perArch" },
        "bytes": base64(&c.bytes), "width": w, "height": h, "colour": col,
    });
    if c.kind == "svg" {
        let d = display.expect("svg");
        e["scale"] = json!(c.scale);
        e["checked"] = json!({ "width": c.checked.width, "height": c.checked.height });
        e["bytesBlake3"] = json!(blake3(&c.bytes));
        e["display"] = json!({ "width": d.width, "height": d.height });
    }
    if c.tier == Tier::T0 {
        e["blake3"] = json!(blake3(&rgba));
    } else {
        e["arch"] = json!({ std::env::consts::ARCH: blake3(&rgba) });
    }
    e
}

/// The committed golden (written first under `FIN_RASTERS_BLESS=1`).
fn golden() -> Value {
    if std::env::var_os("FIN_RASTERS_BLESS").is_some() {
        assert!(
            std::env::var_os("CI").is_none(),
            "FIN_RASTERS_BLESS is refused under CI"
        );
        assert_eq!(
            std::env::consts::ARCH,
            "x86_64",
            "the per-architecture hashes are x86_64's"
        );
        let cases: Vec<Value> = corpus().iter().map(entry).collect();
        let doc = json!({
            "version": 1,
            "note": "6F Task 10: written by `FIN_RASTERS_BLESS=1 cargo test -p fin-wasm --test rasters`; bytes are base64; `blake3` (T0) is the premultiplied RGBA8 on every architecture and under wasm32, `arch` hashes are per architecture (6D Decision 25)",
            "cases": cases,
        });
        std::fs::write(GOLDEN, serde_json::to_string_pretty(&doc).unwrap() + "\n").unwrap();
    }
    let text = std::fs::read_to_string(GOLDEN)
        .expect("tests/golden/rasters.json (FIN_RASTERS_BLESS=1 writes it)");
    serde_json::from_str(&text).unwrap()
}

fn golden_case<'a>(g: &'a Value, name: &str) -> &'a Value {
    g["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == name)
        .unwrap_or_else(|| panic!("{name} is not in the golden"))
}

/// PNG and WebP (lossless, lossy, alpha, 16-bit, interlaced, Display P3, EXIF-rotated): the
/// client's raster of the golden's committed bytes (the files the Node run draws) is the
/// worker's, byte for byte, and its BLAKE3 is the committed T0 hash; the fixture writer's bytes
/// draw that same raster, whatever deflate backend encoded them; libwebp's rasters keep
/// `fin-graphics`' own pins.
#[test]
fn image_raster_equals_worker_raster() {
    let cases = corpus();
    for c in &cases {
        if c.kind == "image" {
            let got = rasters::image(&c.bytes).unwrap_or_else(|e| panic!("{}: {e}", c.name));
            assert_eq!(
                got,
                worker_image(&c.bytes),
                "{}: the client's raster is the worker's",
                c.name
            );
        }
    }
    let g = golden();
    let t0: Vec<&Case> = cases
        .iter()
        .filter(|c| c.kind == "image" && c.tier == Tier::T0)
        .collect();
    assert!(t0.len() >= 9);
    for c in t0 {
        let got = rasters::image(&c.bytes).unwrap_or_else(|e| panic!("{}: {e}", c.name));
        let want = worker_image(&c.bytes);
        assert_eq!(got, want, "{}: the client's raster is the worker's", c.name);
        let e = golden_case(&g, c.name);
        assert_eq!(e["tier"], "T0");
        let committed = unbase64(e["bytes"].as_str().expect("bytes"));
        if c.name.starts_with("webp_") {
            // No deflate in WebP's writers: the very same bytes in every build.
            assert_eq!(committed, c.bytes, "{}: the golden's bytes", c.name);
        }
        let drawn = rasters::image(&committed).unwrap_or_else(|e| panic!("{}: {e}", c.name));
        assert_eq!(
            drawn,
            worker_image(&committed),
            "{}: the client's raster of the committed bytes is the worker's",
            c.name
        );
        assert_eq!(
            e["blake3"].as_str(),
            Some(blake3(&drawn.rgba8_premultiplied).as_str()),
            "{}: T0 (the committed bytes)",
            c.name
        );
        assert_eq!(
            (
                e["width"].as_u64(),
                e["height"].as_u64(),
                e["colour"].as_str()
            ),
            (
                Some(u64::from(got.width)),
                Some(u64::from(got.height)),
                Some(colour(got.colour))
            ),
            "{}",
            c.name
        );
        assert_eq!(
            e["blake3"].as_str(),
            Some(blake3(&got.rgba8_premultiplied).as_str()),
            "{}: T0 (the fixture writer's bytes draw the committed raster)",
            c.name
        );
        if let Some((_, pin)) = LIBWEBP_PINS.iter().find(|(n, _)| *n == c.name) {
            assert_eq!(
                fnv1a(&got.rgba8_premultiplied),
                *pin,
                "{}: fin-graphics' pin",
                c.name
            );
        }
    }
    // The rotated PNG is display-oriented (orientation 6: a quarter turn, sides swapped).
    let rotated = rasters::image(&corpus()[4].bytes).unwrap();
    assert_eq!(
        (rotated.width, rotated.height, rotated.orientation_applied),
        (23, 37, 6)
    );
    assert_eq!(
        rasters::image(&corpus()[3].bytes).unwrap().colour,
        ImageColour::DisplayP3
    );
    // A refusal is the worker's code.
    let junk = rasters::image(b"not an image").unwrap_err();
    assert_eq!(
        junk.code,
        decode(b"not an image", &ImageLimits::default())
            .unwrap_err()
            .code
    );
}

/// JPEG (6D Decision 25: `zune-jpeg`'s SIMD IDCT): the client's raster is the worker's and the
/// pattern within ±2; its hash is printed per architecture and asserted only on request.
#[test]
fn jpeg_raster_per_architecture_informational() {
    let cases = corpus();
    let jpegs: Vec<&Case> = cases
        .iter()
        .filter(|c| c.name.starts_with("jpeg_"))
        .collect();
    for c in &jpegs {
        assert_eq!(
            rasters::image(&c.bytes).unwrap(),
            worker_image(&c.bytes),
            "{}",
            c.name
        );
    }
    let g = golden();
    for c in jpegs {
        assert_eq!(c.tier, Tier::PerArch);
        let got = rasters::image(&c.bytes).unwrap();
        assert_eq!(got, worker_image(&c.bytes), "{}", c.name);
        let want = rgb(got.width, got.height);
        let worst = got
            .rgba8_premultiplied
            .chunks(4)
            .zip(want.chunks(3))
            .flat_map(|(p, w)| (0..3).map(move |i| (i32::from(p[i]) - i32::from(w[i])).abs()))
            .max()
            .unwrap();
        assert!(worst <= 2, "{}: max |Δ| {worst}", c.name);
        let hash = blake3(&got.rgba8_premultiplied);
        println!("{} raster ({}): {hash}", c.name, std::env::consts::ARCH);
        let e = golden_case(&g, c.name);
        assert!(
            e.get("blake3").is_none(),
            "{}: no T0 hash for a JPEG",
            c.name
        );
        if std::env::var_os("FIN_ASSERT_ARCH_HASHES").is_some() && cfg!(target_arch = "x86_64") {
            assert_eq!(
                e["arch"]["x86_64"].as_str(),
                Some(hash.as_str()),
                "{}",
                c.name
            );
        }
    }
}

/// Captions (#860): the compositor's caption pictures ([`fin_wasm::core::captions`]) are the look
/// worker's (`fin-workers` `media/captions_src.rs`, copied in `caption_t0::worker`) byte for
/// byte, for the 4C caption cases (17: a Hebrew fallback; 22: every animation preset, its pops as
/// quads) and one with captions in a nested timeline of another resolution and in track mattes
/// (each at the frame and size the walk is in there), at three output sizes and layer
/// transforms, through the session's requests as JSON.
/// `tests/golden/captions.json` holds the cases and each raster's BLAKE3 so `tests/node/t0.mjs`
/// draws the same under wasm32 (fin-captions is T0: scalar integer and `libm` code).
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn caption_raster_t0() {
    caption_t0::run();
}

/// The issues and the budget of the compositor's caption pictures.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn caption_issues_and_budget() {
    caption_t0::issues_and_budget();
}

/// New requests forget the caption drawn last (its quads are the last plan's).
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn caption_requests_forget_the_last_layer() {
    caption_t0::requests_forget_the_last_layer();
}

/// Oversized caption input is refused before it is decoded or shaped (#860 review).
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn caption_input_limits() {
    caption_t0::input_limits();
}

#[cfg(not(target_arch = "wasm32"))]
#[path = "support/caption_t0.rs"]
mod caption_t0;

fn issue(e: &fin_core::CoreError) -> (&str, Option<&str>, Option<&str>) {
    (
        e.code.as_str(),
        e.details["reason"].as_str(),
        e.details["why"].as_str(),
    )
}

/// No verdict, or a verdict of other bytes, is `LAYER_UNAVAILABLE {reason: svgUnchecked}`
/// (retryable: the client asks again); with a pass of these bytes the raster is the worker's,
/// at the ladder size of the scale, never past the checked raster on either axis.
#[test]
fn svg_raster_requires_pass_verdict() {
    let bytes = SHAPES.as_bytes();
    let intrinsic = Size::new(64, 48);
    let e = rasters::svg(bytes, None, 1.0).unwrap_err();
    assert_eq!(
        issue(&e),
        ("LAYER_UNAVAILABLE", Some("svgUnchecked"), Some("noVerdict"))
    );
    assert_eq!(e.details["retryable"], json!(true));
    let other = pass_of(b"<svg/>", fin_graphics::svg::largest_raster(intrinsic));
    let e = rasters::svg(bytes, Some(&other), 1.0).unwrap_err();
    assert_eq!(
        issue(&e),
        (
            "LAYER_UNAVAILABLE",
            Some("svgUnchecked"),
            Some("otherBytes")
        )
    );

    let pass = pass_of(bytes, fin_graphics::svg::largest_raster(intrinsic));
    for scale in [1.0, 2.0, 0.37] {
        let r = rasters::svg(bytes, Some(&pass), scale).unwrap();
        let size = fin_graphics::svg::raster_size(intrinsic, scale);
        assert_eq!((r.size, r.display), (size, intrinsic), "scale {scale}");
        assert_eq!(
            r.rgba,
            worker_svg(bytes, size),
            "scale {scale}: the worker's raster"
        );
        assert!(r.fonts.is_empty());
    }
    // Clamped to the checked raster on each axis, as the look clamps it.
    let small = pass_of(bytes, Size::new(100, 60));
    let r = rasters::svg(bytes, Some(&small), 4.0).unwrap();
    let ladder = fin_graphics::svg::raster_size(intrinsic, 4.0);
    assert!(ladder.width > 100 && ladder.height > 60);
    assert_eq!(r.size, Size::new(100, 60));
    assert_eq!(r.rgba, worker_svg(bytes, Size::new(100, 60)));

    let g = golden();
    let c = corpus().into_iter().find(|c| c.kind == "svg").unwrap();
    let e = golden_case(&g, c.name);
    assert_eq!(e["bytesBlake3"].as_str(), Some(blake3(&c.bytes).as_str()));
    let r = rasters::svg(&c.bytes, Some(&pass_of(&c.bytes, c.checked)), c.scale).unwrap();
    let hash = blake3(&r.rgba);
    println!("{} raster ({}): {hash}", c.name, std::env::consts::ARCH);
    if std::env::var_os("FIN_ASSERT_ARCH_HASHES").is_some() && cfg!(target_arch = "x86_64") {
        assert_eq!(e["arch"]["x86_64"].as_str(), Some(hash.as_str()));
    }
}

/// A verdict names bytes, not what may be drawn from them forever: the client runs the one
/// pre-pass again before converting (as the look's worker does), so bytes it refuses are its
/// refusal even under a passing verdict of their BLAKE3 (a stale verdict, or rules tightened since).
#[test]
fn svg_prepass_runs_again_in_client() {
    for (svg, reason) in [
        (
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><script>alert(1)</script></svg>"#,
            "SVG_UNSAFE",
        ),
        (
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8" onload="x()"><rect width="8" height="8"/></svg>"#,
            "SVG_UNSAFE",
        ),
        (
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="8em" height="8"/>"#,
            "SVG_INVALID",
        ),
        ("not xml at all", "SVG_INVALID"),
    ] {
        let pass = pass_of(svg.as_bytes(), Size::new(8, 8));
        let e = rasters::svg(svg.as_bytes(), Some(&pass), 1.0).unwrap_err();
        let want = fin_graphics::svg::sanitise(svg).unwrap_err();
        assert_eq!(
            (e.code.as_str(), &e.details),
            (reason, &want.details),
            "{svg}"
        );
    }
    // Not UTF-8: refused before the pre-pass can read it, as the worker refuses it.
    let bytes = b"<svg \xff/>";
    let e = rasters::svg(bytes, Some(&pass_of(bytes, Size::new(8, 8))), 1.0).unwrap_err();
    assert_eq!(e.code, "SVG_INVALID");
}

/// The hash the client compares a verdict with is BLAKE3 of the whole file, as the check's.
#[test]
fn blake3_is_the_checks_hash() {
    assert_eq!(
        rasters::blake3_hex(SHAPES.as_bytes()),
        blake3(SHAPES.as_bytes())
    );
}

/// The bindings take the `media.svgVerdict` answer as is: only a `pass` is a pass.
#[test]
fn verdict_answer_parsed() {
    let pass = r#"{"state":"pass","blake3":"ab","raster":{"width":4096,"height":2048}}"#;
    assert_eq!(
        rasters::verdict_pass(pass).unwrap(),
        Some(SvgPass {
            blake3: "ab".into(),
            raster: Size::new(4096, 2048)
        })
    );
    for other in [
        r#"{"state":"checking","blake3":"ab"}"#,
        r#"{"state":"fail","blake3":"ab","code":"SVG_UNSAFE"}"#,
    ] {
        assert_eq!(rasters::verdict_pass(other).unwrap(), None);
    }
    for bad in [
        "not json",
        r#"{"state":"pass","blake3":"ab"}"#,
        r#"{"state":"pass","raster":{"width":1,"height":1}}"#,
    ] {
        assert_eq!(
            rasters::verdict_pass(bad).unwrap_err().code,
            "INVALID_REQUEST",
            "{bad}"
        );
    }
}
