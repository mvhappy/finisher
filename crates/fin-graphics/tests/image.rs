//! `fin-graphics::image` (6D Decision 12, Task 13): PNG, JPEG and WebP decode into premultiplied
//! RGBA8, EXIF orientation, ICC classification and limits, over fixtures written in code by
//! `image::testing`.
#![cfg(feature = "image")]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use fin_graphics::image::testing::{self, Curve, JpegMode, Meta, PngSpec, Sampling};
use fin_graphics::image::{DecodedImage, ImageColour, ImageLimits, decode, icc};

#[path = "support/webp_hex.rs"]
mod webp_hex;

/// Counts this thread's live heap bytes and their peak, so a test can bound what a decode holds
/// at once ([`peak_bytes`]). A `realloc` counts its new block before freeing the old one.
struct Counting;

thread_local! {
    static LIVE: Cell<usize> = const { Cell::new(0) };
    static PEAK: Cell<usize> = const { Cell::new(0) };
}

fn grow(n: usize) {
    let _ = LIVE.try_with(|l| {
        let v = l.get() + n;
        l.set(v);
        let _ = PEAK.try_with(|p| p.set(p.get().max(v)));
    });
}

fn shrink(n: usize) {
    let _ = LIVE.try_with(|l| l.set(l.get().saturating_sub(n)));
}

// SAFETY: every call forwards to `System` with the caller's arguments; the counters are
// thread-local `Cell`s with constant initialisers, which never allocate.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        if !p.is_null() {
            grow(l.size());
        }
        p
    }

    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc_zeroed(l) };
        if !p.is_null() {
            grow(l.size());
        }
        p
    }

    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) };
        shrink(l.size());
    }

    unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
        let q = unsafe { System.realloc(p, l, new) };
        if !q.is_null() {
            grow(new);
            shrink(l.size());
        }
        q
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// `f`'s result, and the most heap this thread held at once while running it beyond what was
/// live before (the result included).
fn peak_bytes<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let base = LIVE.with(Cell::get);
    PEAK.with(|p| p.set(base));
    let r = f();
    (r, PEAK.with(Cell::get) - base)
}

fn ok(bytes: &[u8]) -> DecodedImage {
    decode(bytes, &ImageLimits::default()).expect("decodes")
}

fn code(bytes: &[u8], limits: &ImageLimits) -> (String, serde_json::Value) {
    let e = decode(bytes, limits).expect_err("refused");
    (e.code, e.details)
}

/// Straight RGBA8 premultiplied with the pinned rounding, written out by hand.
#[test]
fn png_rgba_premultiplied() {
    let straight = [
        200, 100, 50, 128, // → 100.39, 50.20, 25.10
        255, 255, 255, 0, // transparent: black
        1, 2, 3, 255, // opaque: unchanged
        255, 128, 1, 1, // → 1, 0.502 (1), 0.004 (0)
        128, 127, 129, 2, // → 1.004, 0.996, 1.012: all 1
        77, 154, 231, 191, // → 57.67, 115.34, 173.01
    ];
    let img = ok(&testing::png(3, 2, &straight, &Meta::default()));
    assert_eq!((img.width, img.height), (3, 2));
    assert_eq!(
        img.rgba8_premultiplied,
        [
            100, 50, 25, 128, 0, 0, 0, 0, 1, 2, 3, 255, //
            1, 1, 0, 1, 1, 1, 1, 2, 58, 115, 173, 191
        ]
    );
    assert_eq!(img.colour, ImageColour::Srgb);
    assert_eq!(img.orientation_applied, 1);
    assert!(img.warnings.is_empty());
}

/// 16-bit samples reduce to `round(v × 255 / 65535)`: 128 → 0.498 (0), 129 → 0.502 (1),
/// 32767 → 127.498, 32896 → 128 exactly, 65535 → 255; alpha too, before premultiplying.
#[test]
fn png16_to_8_rounding() {
    let px = [
        128, 129, 32_767, 65_535, //
        32_896, 0, 65_535, 65_535, //
        65_535, 65_535, 65_535, 32_896, // alpha 128: colours 128
    ];
    let img = ok(&testing::png16(3, 1, &px));
    assert_eq!(
        img.rgba8_premultiplied,
        [0, 1, 127, 255, 128, 0, 255, 255, 128, 128, 128, 128]
    );
}

fn gradient(w: u32, h: u32) -> Vec<u8> {
    let mut rgb = Vec::new();
    for y in 0..h {
        for x in 0..w {
            rgb.extend([(x * 6 + 20) as u8, (y * 8 + 30) as u8, 128 + (x + y) as u8]);
        }
    }
    rgb
}

/// The test writer's baseline and progressive (spectral selection) JPEGs decode to the
/// pattern within ±2, opaque, no hash (Decision 25: per-architecture IDCT). A size that is not
/// a whole number of blocks is padded by the writer and cropped by the decoder.
#[test]
fn jpeg_baseline_and_progressive_decode() {
    for (w, h) in [(32, 24), (21, 13)] {
        let rgb = gradient(w, h);
        for mode in [JpegMode::Baseline, JpegMode::Progressive] {
            let img = ok(&testing::jpeg(w, h, &rgb, mode, &Meta::default()));
            assert_eq!((img.width, img.height), (w, h), "{mode:?}");
            let mut worst = 0;
            for (px, want) in img.rgba8_premultiplied.chunks(4).zip(rgb.chunks(3)) {
                assert_eq!(px[3], 255);
                for c in 0..3 {
                    worst = worst.max((i32::from(px[c]) - i32::from(want[c])).abs());
                }
            }
            assert!(worst <= 2, "{mode:?} {w}×{h}: max |Δ| {worst}");
        }
    }
}

#[test]
fn jpeg_cmyk_refused() {
    let cmyk = vec![10u8; 16 * 8 * 4];
    let (c, d) = code(&testing::jpeg_cmyk(16, 8, &cmyk), &ImageLimits::default());
    assert_eq!(c, "UNSUPPORTED_PIXEL_FORMAT");
    assert_eq!(
        (d["format"].as_str(), d["colourSpace"].as_str()),
        (Some("jpeg"), Some("cmyk"))
    );
}

/// Lossless WebP round-trips straight RGBA exactly, then premultiplies as PNG does; an opaque
/// one (no alpha in the file) is opaque.
#[test]
fn webp_lossless_alpha_exact() {
    let mut straight = Vec::new();
    for i in 0..(7 * 5) {
        let a = [0, 1, 64, 128, 200, 255][i % 6];
        straight.extend([(i * 7) as u8, (255 - i * 3) as u8, (i * 11 % 256) as u8, a]);
    }
    let img = ok(&testing::webp_lossless(7, 5, &straight, &Meta::default()));
    let mut want = straight.clone();
    fin_graphics::image::premultiply(&mut want);
    assert_eq!((img.width, img.height), (7, 5));
    assert_eq!(img.rgba8_premultiplied, want);

    let opaque: Vec<u8> = straight
        .chunks(4)
        .flat_map(|p| [p[0], p[1], p[2], 255])
        .collect();
    let img = ok(&testing::webp_lossless(7, 5, &opaque, &Meta::default()));
    assert_eq!(img.rgba8_premultiplied, opaque);
}

/// A 3×2 stored picture with an L in distinct values: `out(x, y) = stored(f(x, y))` per the
/// EXIF definition of each tag (TIFF 6.0 / EXIF 2.32 `Orientation`).
#[test]
fn exif_orientations_all_eight() {
    // Stored, one value per pixel (in R; G and B constant), an L:
    //   1 . .
    //   2 3 4
    let (w, h) = (3usize, 2usize);
    let stored = [1u8, 0, 0, 2, 3, 4];
    let rgba: Vec<u8> = stored.iter().flat_map(|&v| [v * 50, 7, 9, 255]).collect();
    let at = |x: usize, y: usize| stored[y * w + x];
    for tag in 1u16..=8 {
        let transposed = tag >= 5;
        let (ow, oh) = if transposed { (h, w) } else { (w, h) };
        let mut want = Vec::new();
        for y in 0..oh {
            for x in 0..ow {
                want.push(match tag {
                    1 => at(x, y),
                    2 => at(w - 1 - x, y),
                    3 => at(w - 1 - x, h - 1 - y),
                    4 => at(x, h - 1 - y),
                    5 => at(y, x),
                    6 => at(y, h - 1 - x),
                    7 => at(w - 1 - y, h - 1 - x),
                    _ => at(w - 1 - y, x),
                });
            }
        }
        let meta = Meta {
            exif: Some(testing::exif_orientation(tag)),
            ..Meta::default()
        };
        let img = ok(&testing::png(w as u32, h as u32, &rgba, &meta));
        assert_eq!(
            (img.width as usize, img.height as usize),
            (ow, oh),
            "tag {tag}"
        );
        assert_eq!(img.orientation_applied, tag as u8);
        let got: Vec<u8> = img
            .rgba8_premultiplied
            .chunks(4)
            .map(|p| p[0] / 50)
            .collect();
        assert_eq!(got, want, "tag {tag}");
    }
    // Tag 6 (rotate 90° clockwise) by hand: the L's foot is on the left, its stem on top.
    //   2 1
    //   3 .
    //   4 .
    let meta = Meta {
        exif: Some(testing::exif_orientation(6)),
        ..Meta::default()
    };
    let img = ok(&testing::png(3, 2, &rgba, &meta));
    let got: Vec<u8> = img
        .rgba8_premultiplied
        .chunks(4)
        .map(|p| p[0] / 50)
        .collect();
    assert_eq!(got, [2, 1, 3, 0, 4, 0]);
    // The same tag through JPEG `APP1` and WebP `EXIF`.
    let big: Vec<u8> = (0..16 * 8)
        .flat_map(|i| {
            if i % 16 < 8 {
                [250, 250, 250]
            } else {
                [0, 0, 0]
            }
        })
        .collect();
    let jpeg = ok(&testing::jpeg(16, 8, &big, JpegMode::Baseline, &meta));
    assert_eq!(
        (jpeg.width, jpeg.height, jpeg.orientation_applied),
        (8, 16, 6)
    );
    // Rotated clockwise, the stored left half (white) is the displayed top.
    assert!(jpeg.rgba8_premultiplied[0] > 200 && jpeg.rgba8_premultiplied[8 * 15 * 4] < 50);
    let webp = ok(&testing::webp_lossless(3, 2, &rgba, &meta));
    assert_eq!(webp.rgba8_premultiplied, img.rgba8_premultiplied);
    // Tags out of range and EXIF that does not parse are ignored (1).
    for exif in [
        testing::exif_orientation(9),
        testing::exif_orientation(0),
        b"junk".to_vec(),
    ] {
        let meta = Meta {
            exif: Some(exif),
            ..Meta::default()
        };
        assert_eq!(ok(&testing::png(3, 2, &rgba, &meta)).orientation_applied, 1);
    }
}

/// D50-adapted colorants of a primaries set, as a profile's `rXYZ`/`gXYZ`/`bXYZ` carry them.
fn profile(primaries: [[f64; 2]; 3], white: [f64; 3], gamma: f64) -> Vec<u8> {
    testing::icc_rgb(icc::colorants(primaries, icc::D65_XY), white, gamma)
}

/// A Display P3 profile (built here) classifies as Display P3 in each container; an sRGB one,
/// a v2-style D65 media white and no profile at all are sRGB; none warns.
#[test]
fn icc_display_p3_classified() {
    let px = [10u8, 20, 30, 255];
    let p3 = profile(icc::DISPLAY_P3, icc::D50, 2.4);
    let meta = Meta {
        icc: Some(p3.clone()),
        ..Meta::default()
    };
    let rgb = vec![10u8; 8 * 8 * 3];
    for img in [
        ok(&testing::png(1, 1, &px, &meta)),
        ok(&testing::webp_lossless(1, 1, &px, &meta)),
        ok(&testing::jpeg(8, 8, &rgb, JpegMode::Baseline, &meta)),
    ] {
        assert_eq!(img.colour, ImageColour::DisplayP3);
        assert!(img.warnings.is_empty(), "{:?}", img.warnings);
    }
    // Apple's published Display P3 colorants (s15Fixed16, rounded) are within 0.002.
    let apple = [
        [0.515_121, 0.241_196, -0.001_053],
        [0.291_977, 0.692_245, 0.041_885],
        [0.157_104, 0.066_574, 0.784_073],
    ];
    assert_eq!(
        icc::classify(&testing::icc_rgb(apple, icc::D50, 2.2)),
        Ok(ImageColour::DisplayP3)
    );
    for p in [
        profile(icc::SRGB, icc::D50, 2.2),
        profile(icc::SRGB, icc::D65, 2.4),
    ] {
        let meta = Meta {
            icc: Some(p),
            ..Meta::default()
        };
        let img = ok(&testing::png(1, 1, &px, &meta));
        assert_eq!((img.colour, img.warnings.len()), (ImageColour::Srgb, 0));
    }
}

/// Other primaries, a linear curve, a strange white and a profile that does not parse are all
/// drawn as sRGB with `COLOUR_PROFILE_UNSUPPORTED {reason}`.
#[test]
fn icc_unknown_warns_as_srgb() {
    let adobe = [[0.64, 0.33], [0.21, 0.71], [0.15, 0.06]];
    let cases = [
        (profile(adobe, icc::D50, 2.2), "primaries"),
        (profile(icc::SRGB, icc::D50, 1.0), "trc"),
        (profile(icc::SRGB, [0.9, 1.0, 0.9], 2.2), "whitePoint"),
        (
            b"not a profile at all, but long enough to have a header....".repeat(4),
            "notIcc",
        ),
        (
            profile(icc::SRGB, icc::D50, 2.2)[..140].to_vec(),
            "truncated",
        ),
    ];
    let px = [10u8, 20, 30, 255];
    for (p, reason) in cases {
        let meta = Meta {
            icc: Some(p),
            ..Meta::default()
        };
        let img = ok(&testing::png(1, 1, &px, &meta));
        assert_eq!(img.colour, ImageColour::Srgb, "{reason}");
        assert_eq!(img.warnings.len(), 1, "{reason}");
        let w = &img.warnings[0];
        assert_eq!(w.code, "COLOUR_PROFILE_UNSUPPORTED");
        assert_eq!(w.details["reason"], reason);
        assert_eq!(img.rgba8_premultiplied, px, "{reason}: drawn as it is");
    }
}

/// Pixels and bytes are checked from the header, before decoding: `MEDIA_LIMIT {limit:
/// imagePixels}`; a header past `MAX_IMAGE_DIMENSION²` is refused whatever the limits say.
#[test]
fn image_pixel_limit() {
    let png = testing::png(11, 10, &vec![9u8; 11 * 10 * 4], &Meta::default());
    let tight = ImageLimits {
        max_pixels: 110,
        ..ImageLimits::default()
    };
    assert_eq!(decode(&png, &tight).unwrap().width, 11);
    for limits in [
        ImageLimits {
            max_pixels: 109,
            ..ImageLimits::default()
        },
        ImageLimits {
            max_bytes: 439,
            ..ImageLimits::default()
        },
    ] {
        let (c, d) = code(&png, &limits);
        assert_eq!(
            (c.as_str(), d["limit"].as_str()),
            ("MEDIA_LIMIT", Some("imagePixels"))
        );
    }
    let huge = ImageLimits {
        max_pixels: u64::MAX,
        max_bytes: u64::MAX,
    };
    let (c, d) = code(&testing::png_header_only(32_768, 32_769), &huge);
    assert_eq!(
        (c.as_str(), d["limit"].as_str()),
        ("MEDIA_LIMIT", Some("imagePixels"))
    );
    // 64-bit: the header check refuses it and names the cap. On a 32-bit target (wasm32) the
    // header's buffer is past `usize` first, so `png`'s own limit refuses it, with no
    // `maxPixels` (optional in the contract); the code and `limit` above are the same (#228).
    if cfg!(target_pointer_width = "64") {
        assert_eq!(d["maxPixels"], 32_768u64 * 32_768);
    }
    // The default 64 Mpx: an 8001 × 8000 header is over it. (JPEG and WebP headers are
    // checked against a tight limit below.)
    let (c, _) = code(
        &testing::png_header_only(8_001, 8_000),
        &ImageLimits::default(),
    );
    assert_eq!(c, "MEDIA_LIMIT");
    let webp = testing::webp_lossless(11, 10, &vec![9u8; 11 * 10 * 4], &Meta::default());
    let jpeg = testing::jpeg(
        11,
        10,
        &vec![9u8; 11 * 10 * 3],
        JpegMode::Baseline,
        &Meta::default(),
    );
    for f in [webp, jpeg] {
        let (c, _) = code(
            &f,
            &ImageLimits {
                max_pixels: 109,
                ..ImageLimits::default()
            },
        );
        assert_eq!(c, "MEDIA_LIMIT");
    }
}

/// A PNG cut short is `MEDIA_CORRUPT {format: png, reason: truncated}`; a broken one
/// `MEDIA_CORRUPT`; a file that is none of the three `UNSUPPORTED_CONTAINER`.
#[test]
fn truncated_png_typed() {
    let rgba: Vec<u8> = (0..64 * 64 * 4).map(|i| (i * 31 % 251) as u8).collect();
    let png = testing::png(64, 64, &rgba, &Meta::default());
    let limits = ImageLimits::default();
    for cut in [png.len() / 2, png.len() - 20, 40] {
        let (c, d) = code(&png[..cut], &limits);
        assert_eq!(c, "MEDIA_CORRUPT", "cut at {cut}");
        assert_eq!(
            (d["format"].as_str(), d["reason"].as_str()),
            (Some("png"), Some("truncated")),
            "cut at {cut}"
        );
    }
    let mut broken = png.clone();
    broken[29] ^= 0xff; // the stored CRC of IHDR (bytes 29..33), so the checksum fails
    let (c, d) = code(&broken, &limits);
    assert_eq!(
        (c.as_str(), d["reason"].as_str()),
        ("MEDIA_CORRUPT", Some("format"))
    );
    // A WebP cut short is `truncated` too.
    let webp = testing::webp_lossless(8, 8, &rgba[..256], &Meta::default());
    for cut in [webp.len() - 6, webp.len() / 2, 20] {
        let (c, d) = code(&webp[..cut], &limits);
        assert_eq!(
            (c.as_str(), d["format"].as_str(), d["reason"].as_str()),
            ("MEDIA_CORRUPT", Some("webp"), Some("truncated")),
            "cut at {cut}"
        );
    }
    for junk in [&b"GIF89a......"[..], b"", b"\x89PN"] {
        assert_eq!(code(junk, &limits).0, "UNSUPPORTED_CONTAINER");
    }
}

/// A JPEG cut short, baseline or progressive, is `MEDIA_CORRUPT {format: jpeg, reason:
/// truncated}`: cut mid-scan or in the last row of blocks.
#[test]
fn truncated_jpeg_typed() {
    let rgb: Vec<u8> = (0..64 * 64 * 3).map(|i| (i * 37 % 251) as u8).collect();
    let limits = ImageLimits::default();
    for mode in [JpegMode::Baseline, JpegMode::Progressive] {
        let jpeg = testing::jpeg(64, 64, &rgb, mode, &Meta::default());
        assert_eq!(ok(&jpeg).width, 64, "{mode:?} whole");
        for cut in [jpeg.len() / 2, jpeg.len() - 20] {
            let (c, d) = code(&jpeg[..cut], &limits);
            assert_eq!(
                (c.as_str(), d["format"].as_str(), d["reason"].as_str()),
                ("MEDIA_CORRUPT", Some("jpeg"), Some("truncated")),
                "{mode:?} cut at {cut} of {}",
                jpeg.len()
            );
        }
    }
}

/// A frame header (`SOF`) rewritten to claim far more pixels than its scans could code (each
/// block costs at least one bit) is refused as truncated before the picture is allocated.
#[test]
fn jpeg_huge_sof_refused_cheaply() {
    for mode in [JpegMode::Baseline, JpegMode::Progressive] {
        let small = testing::jpeg(8, 8, &[90u8; 192], mode, &Meta::default());
        let sof = small
            .windows(2)
            .position(|m| m == [0xff, 0xc0] || m == [0xff, 0xc2])
            .expect("a frame header");
        for (w, h) in [(8000u16, 8000u16), (2000, 1000)] {
            let mut big = small.clone();
            big[sof + 5..sof + 7].copy_from_slice(&h.to_be_bytes());
            big[sof + 7..sof + 9].copy_from_slice(&w.to_be_bytes());
            let (r, peak) = peak_bytes(|| decode(&big, &ImageLimits::default()));
            let e = r.expect_err("refused");
            assert_eq!(
                (e.code.as_str(), e.details["reason"].as_str()),
                ("MEDIA_CORRUPT", Some("truncated")),
                "{mode:?} {w}×{h} in {} bytes",
                big.len()
            );
            assert!(peak < 1 << 20, "{mode:?} {w}×{h}: {peak} bytes allocated");
        }
    }
}

/// The writer's JPEG layouts: baseline and progressive, 4:4:4, 4:2:2 and 4:2:0, with and
/// without restart markers (every 2 MCUs).
fn jpeg_layouts() -> Vec<testing::JpegOptions> {
    let mut out = Vec::new();
    for mode in [JpegMode::Baseline, JpegMode::Progressive] {
        for sampling in [Sampling::S444, Sampling::S422, Sampling::S420] {
            for restart in [0, 2] {
                out.push(testing::JpegOptions {
                    mode,
                    sampling,
                    restart,
                });
            }
        }
    }
    out
}

/// The writer's subsampled JPEGs decode to a smooth pattern closely (chroma averaged, then
/// upsampled), restart markers or not.
#[test]
fn jpeg_subsampled_and_restarts_decode() {
    let (w, h) = (37u32, 21u32);
    let rgb = gradient(w, h);
    for o in jpeg_layouts() {
        let img = ok(&testing::jpeg_with(w, h, &rgb, &o, &Meta::default()));
        assert_eq!((img.width, img.height), (w, h), "{o:?}");
        let worst = img
            .rgba8_premultiplied
            .chunks(4)
            .zip(rgb.chunks(3))
            .flat_map(|(p, q)| (0..3).map(move |c| (i32::from(p[c]) - i32::from(q[c])).abs()))
            .max()
            .unwrap_or(0);
        assert!(worst <= 8, "{o:?}: max |Δ| {worst}");
    }
}

/// A complete JPEG whose `EOI` marker is missing (as some writers leave it) decodes to exactly
/// what the whole file does: it is decoded twice, padded once with zero bytes and once with
/// stuffed `FF 00` pairs, and accepted when both agree.
#[test]
fn jpeg_without_eoi_decodes_as_whole() {
    let (w, h) = (37u32, 21u32);
    let rgb: Vec<u8> = (0..w * h * 3).map(|i| (i * 37 % 251) as u8).collect();
    for o in jpeg_layouts() {
        let whole = testing::jpeg_with(w, h, &rgb, &o, &Meta::default());
        assert_eq!(whole[whole.len() - 2..], [0xff, 0xd9]);
        let want = ok(&whole);
        let got = decode(&whole[..whole.len() - 2], &ImageLimits::default())
            .unwrap_or_else(|e| panic!("{o:?} without EOI: {e:?}"));
        assert_eq!(got, want, "{o:?}");
    }
}

/// Where a JPEG's last scan begins: just after its `SOS` segment.
fn last_scan_start(jpeg: &[u8]) -> usize {
    let sos = jpeg
        .windows(2)
        .rposition(|m| m == [0xff, 0xda])
        .expect("a scan");
    sos + 2 + usize::from(u16::from_be_bytes([jpeg[sos + 2], jpeg[sos + 3]]))
}

/// Every cut inside a JPEG's last scan is refused `truncated`, except one that removes only
/// bits the decoder never needs (padding), whose picture is then the whole file's.
#[test]
fn jpeg_cuts_in_last_scan_refused() {
    let opts = |mode, sampling, restart| testing::JpegOptions {
        mode,
        sampling,
        restart,
    };
    let (b, p) = (JpegMode::Baseline, JpegMode::Progressive);
    let limits = ImageLimits::default();
    for (w, h, o) in [
        (24u32, 16u32, jpeg_layouts()[5]), // baseline 4:2:0, restarts
        (24, 16, jpeg_layouts()[6]),       // progressive 4:4:4
        (24, 16, jpeg_layouts()[2]),       // baseline 4:2:2
        (24, 16, jpeg_layouts()[11]),      // progressive 4:2:0, restarts
        // A cut 8 bytes before the end of these once decoded the same padded with zero and
        // with one bits, and with `EOI` alone, but wrong.
        (40, 24, opts(b, Sampling::S422, 1)),
        (40, 24, opts(b, Sampling::S422, 2)),
        (64, 16, opts(b, Sampling::S420, 1)),
        (96, 24, opts(p, Sampling::S422, 0)),
        (80, 8, opts(b, Sampling::S444, 3)),
    ] {
        let rgb: Vec<u8> = (0..w * h * 3).map(|i| (i * 53 % 241) as u8).collect();
        let whole = testing::jpeg_with(w, h, &rgb, &o, &Meta::default());
        let want = ok(&whole);
        let (mut refused, mut accepted) = (0, 0);
        for cut in last_scan_start(&whole)..whole.len() - 2 {
            match decode(&whole[..cut], &limits) {
                Ok(img) => {
                    assert_eq!(
                        img, want,
                        "{w}×{h} {o:?} cut at {cut} accepted, but differs"
                    );
                    accepted += 1;
                }
                Err(e) => {
                    assert_eq!(
                        (e.code.as_str(), e.details["reason"].as_str()),
                        ("MEDIA_CORRUPT", Some("truncated")),
                        "{w}×{h} {o:?} cut at {cut}"
                    );
                    refused += 1;
                }
            }
        }
        eprintln!("{w}×{h} {o:?}: {refused} cuts refused, {accepted} accepted as whole");
        assert!(
            refused > 100 && accepted <= 2,
            "{w}×{h} {o:?}: {refused} refused, {accepted} accepted"
        );
    }
}

/// A progressive JPEG cut where one scan ends and the next begins lacks the later scans: it is
/// refused `truncated`, though what is there decodes the same however it is padded.
#[test]
fn jpeg_cut_between_scans_refused() {
    let (w, h) = (24u32, 16u32);
    let rgb: Vec<u8> = (0..w * h * 3).map(|i| (i * 53 % 241) as u8).collect();
    for o in [jpeg_layouts()[6], jpeg_layouts()[11]] {
        let whole = testing::jpeg_with(w, h, &rgb, &o, &Meta::default());
        let scans: Vec<usize> = whole
            .windows(2)
            .enumerate()
            .filter(|(_, m)| *m == [0xff, 0xda])
            .map(|(i, _)| i)
            .collect();
        assert_eq!(scans.len(), 4, "{o:?}: a DC scan and three AC scans");
        for &cut in &scans[1..] {
            let (c, d) = code(&whole[..cut], &ImageLimits::default());
            assert_eq!(
                (c.as_str(), d["reason"].as_str()),
                ("MEDIA_CORRUPT", Some("truncated")),
                "{o:?} cut before the scan at {cut}"
            );
        }
    }
}

/// A stray marker inside scan data is the decoder's to judge (`format`), not a cut; a file
/// without any scan is `format` too.
#[test]
fn jpeg_odd_markers_typed() {
    let rgb = gradient(32, 24);
    let whole = testing::jpeg(32, 24, &rgb, JpegMode::Baseline, &Meta::default());
    let mid = last_scan_start(&whole) + 40;
    let mut stray = whole.clone();
    stray.splice(mid..mid, [0xff, 0xc8, 0x12, 0x34]);
    let sos = whole.windows(2).rposition(|m| m == [0xff, 0xda]).unwrap();
    let no_scan = [&whole[..sos], &[0xff, 0xd9][..]].concat();
    for (name, bytes) in [("stray marker", stray), ("no scan", no_scan)] {
        let (c, d) = code(&bytes, &ImageLimits::default());
        assert_eq!(
            (c.as_str(), d["reason"].as_str()),
            ("MEDIA_CORRUPT", Some("format")),
            "{name}"
        );
    }
}

/// The smallest `max_bytes` that `bytes` decodes under; one byte less is `MEDIA_LIMIT`.
fn bytes_edge(bytes: &[u8]) -> u64 {
    let at = |max_bytes| ImageLimits {
        max_bytes,
        ..ImageLimits::default()
    };
    let (mut lo, mut hi) = (1u64, 1 << 30);
    assert!(decode(bytes, &at(hi)).is_ok());
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if decode(bytes, &at(mid)).is_ok() {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    let (c, d) = code(bytes, &at(lo - 1));
    assert_eq!(
        (c.as_str(), d["limit"].as_str()),
        ("MEDIA_LIMIT", Some("imagePixels"))
    );
    lo
}

/// What a decode holds beyond the working set `max_bytes` counts, and that does not grow
/// with the picture: tables, metadata, the decoders' copies of compressed data, and a PNG's
/// inflate and row buffers (about 400 KiB here).
const FIXED_OVERHEAD: u64 = 512 * 1024;

/// How much more a decode may hold beyond its counted working set at the larger of two picture
/// sizes than at the smaller: an uncounted term that grows with the picture shows here.
const GROWTH_SLACK: u64 = 8 * 1024;

/// Every format's fixtures at `w × h`, with the working set documented for them as a
/// multiple of `P = w × h` where it is exact.
fn memory_fixtures(w: u32, h: u32) -> Vec<(&'static str, Vec<u8>, Option<u64>)> {
    let n = (w * h) as usize;
    let rgba: Vec<u8> = (0..n * 4)
        .map(|i| (i / 4 % 509 + i % 4 * 40) as u8)
        .collect();
    let opaque: Vec<u8> = rgba
        .chunks(4)
        .flat_map(|c| [c[0], c[1], c[2], 255])
        .collect();
    let rgb: Vec<u8> = rgba.chunks(4).flat_map(|c| [c[0], c[1], c[2]]).collect();
    let wide: Vec<u16> = rgba.iter().map(|&v| u16::from(v) * 257).collect();
    let grey: Vec<u8> = rgba.iter().step_by(4).copied().collect();
    let grey_spec = PngSpec {
        color: png::ColorType::Grayscale,
        depth: png::BitDepth::Eight,
        palette: None,
        trns: None,
    };
    let rotated = Meta {
        exif: Some(testing::exif_orientation(6)),
        ..Meta::default()
    };
    let m = Meta::default();
    let jpeg = |mode| testing::jpeg(w, h, &rgb, mode, &m);
    let sub = |mode, sampling| {
        let o = testing::JpegOptions {
            mode,
            sampling,
            restart: 0,
        };
        testing::jpeg_with(w, h, &rgb, &o, &m)
    };
    let no_eoi = |mode| {
        let mut j = jpeg(mode);
        j.truncate(j.len() - 2);
        j
    };
    let embedded = |small: &str, large: &str| webp_hex::bytes(if w < 512 { small } else { large });
    vec![
        ("png rgba8", testing::png(w, h, &rgba, &m), None),
        ("png rgba16", testing::png16(w, h, &wide), None),
        (
            "png grey",
            testing::png_custom(w, h, &grey_spec, &[&grey], &m),
            None,
        ),
        ("png rotated", testing::png(w, h, &rgba, &rotated), None),
        (
            "webp alpha",
            testing::webp_lossless(w, h, &rgba, &m),
            Some(5),
        ),
        (
            "webp opaque",
            testing::webp_lossless(w, h, &opaque, &m),
            Some(9),
        ),
        (
            "webp rotated",
            testing::webp_lossless(w, h, &rgba, &rotated),
            Some(8),
        ),
        (
            "webp animated",
            testing::webp_animated(w, h, &[&rgba, &opaque]),
            Some(13),
        ),
        (
            "libwebp lossless",
            embedded(
                webp_hex::LOSSLESS_GRADIENTS_256X192,
                webp_hex::LOSSLESS_GRADIENTS_512X384,
            ),
            Some(5),
        ),
        (
            "libwebp lossy",
            embedded(
                webp_hex::LOSSY_GRADIENTS_256X192,
                webp_hex::LOSSY_GRADIENTS_512X384,
            ),
            None,
        ),
        (
            "libwebp lossy alpha",
            embedded(
                webp_hex::LOSSY_ALPHA_GRADIENTS_256X192,
                webp_hex::LOSSY_ALPHA_GRADIENTS_512X384,
            ),
            None,
        ),
        ("jpeg baseline", jpeg(JpegMode::Baseline), None),
        (
            "jpeg 4:2:0 baseline",
            sub(JpegMode::Baseline, Sampling::S420),
            None,
        ),
        (
            "jpeg 4:2:2 baseline",
            sub(JpegMode::Baseline, Sampling::S422),
            None,
        ),
        (
            "jpeg 4:2:0 progressive",
            sub(JpegMode::Progressive, Sampling::S420),
            None,
        ),
        (
            "jpeg 4:2:2 progressive",
            sub(JpegMode::Progressive, Sampling::S422),
            None,
        ),
        ("jpeg progressive", jpeg(JpegMode::Progressive), None),
        ("jpeg baseline no EOI", no_eoi(JpegMode::Baseline), None),
        (
            "jpeg progressive no EOI",
            no_eoi(JpegMode::Progressive),
            None,
        ),
        (
            "jpeg rotated",
            testing::jpeg(w, h, &rgb, JpegMode::Baseline, &rotated),
            Some(8),
        ),
    ]
}

/// The smallest `max_bytes` `bytes` decodes under, and the peak heap of decoding it there.
fn edge_and_peak(name: &str, bytes: &[u8]) -> (u64, u64) {
    let edge = bytes_edge(bytes);
    let limits = ImageLimits {
        max_bytes: edge,
        ..ImageLimits::default()
    };
    let (r, peak) = peak_bytes(|| decode(bytes, &limits));
    r.unwrap_or_else(|e| panic!("{name} decodes at its edge: {e:?}"));
    (edge, peak as u64)
}

/// `max_bytes` bounds the decode's peak heap (pictures, decoder buffers and the EXIF
/// orientation copy, less a fixed overhead). Each fixture, at 256×192 and 512×384, decodes at
/// the smallest limit it is accepted under, within it; what it holds beyond that limit does
/// not grow from the small size to the large one (so no uncounted term grows with the
/// picture); and the working sets documented as multiples of `P = width × height` are exact.
#[test]
fn decode_memory_within_max_bytes() {
    let sizes = [(256u32, 192u32), (512, 384)];
    let small = memory_fixtures(sizes[0].0, sizes[0].1);
    let large = memory_fixtures(sizes[1].0, sizes[1].1);
    for ((name, a, pinned), (_, b, _)) in small.into_iter().zip(large) {
        let (ea, pa) = edge_and_peak(name, &a);
        let (eb, pb) = edge_and_peak(name, &b);
        let (p_a, p_b) = (sizes[0].0 * sizes[0].1, sizes[1].0 * sizes[1].1);
        eprintln!(
            "{name}: 256×192 edge {ea} ({:.3}P) peak {pa} | 512×384 edge {eb} ({:.3}P) peak {pb} \
             | growth: edge {} peak {}",
            ea as f64 / f64::from(p_a),
            eb as f64 / f64::from(p_b),
            eb - ea,
            pb as i64 - pa as i64
        );
        if let Some(k) = pinned {
            assert_eq!(
                (ea, eb),
                (k * u64::from(p_a), k * u64::from(p_b)),
                "{name}: documented {k}P"
            );
        }
        for (e, p) in [(ea, pa), (eb, pb)] {
            assert!(
                p <= e + FIXED_OVERHEAD,
                "{name}: peak {p} bytes, max_bytes {e} (+{FIXED_OVERHEAD})"
            );
        }
        let (xa, xb) = (pa.saturating_sub(ea), pb.saturating_sub(eb));
        assert!(
            xb <= xa + GROWTH_SLACK,
            "{name}: {xa} bytes held beyond the counted working set at 256×192, {xb} at 512×384"
        );
    }
    // libwebp's lossless coding with the predictor transform on 4×4 blocks (one size only).
    let ll = webp_hex::bytes(webp_hex::LOSSLESS_TESTSRC2_128X96);
    let (e, p) = edge_and_peak("libwebp lossless 4×4 transform", &ll);
    eprintln!("libwebp lossless 4×4 transform: 128×96 edge {e} peak {p}");
    assert!(p <= e + FIXED_OVERHEAD, "peak {p}, max_bytes {e}");
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut c = 0xffff_ffffu32;
    for &b in bytes {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 == 1 {
                0xedb8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
    }
    !c
}

/// Where a PNG's (only) `IDAT` chunk's data lies.
fn idat(png: &[u8]) -> std::ops::Range<usize> {
    let at = png.windows(4).position(|c| c == b"IDAT").expect("an IDAT");
    let len = u32::from_be_bytes(png[at - 4..at].try_into().unwrap()) as usize;
    at + 4..at + 4 + len
}

/// The PNG's checks run to the end of its image data: every bit flipped in its (last) `IDAT`
/// data is refused (its CRC, or the zlib checksum), so is a bad zlib checksum under a good CRC,
/// a bad CRC, and a missing `IEND`; a cut anywhere from the checksum to `IEND`'s type is
/// `truncated`. Chunks after the image data are not read: the four cuts into `IEND`'s CRC
/// decode to the whole picture.
#[test]
fn png_checksums_checked() {
    let rgba: Vec<u8> = (0..16 * 9 * 4).map(|i| (i * 31 % 251) as u8).collect();
    let png = testing::png(16, 9, &rgba, &Meta::default());
    let limits = ImageLimits::default();
    let data = idat(&png);
    let corrupt = |bytes: &[u8], what: &str| {
        let (c, d) = code(bytes, &limits);
        assert_eq!(c, "MEDIA_CORRUPT", "{what}: {d}");
        d["reason"].as_str().unwrap_or_default().to_string()
    };
    for at in data.clone() {
        for bit in [0, 3, 7] {
            let mut bad = png.clone();
            bad[at] ^= 1 << bit;
            assert_eq!(corrupt(&bad, &format!("bit {bit} at {at}")), "format");
        }
    }
    // A bad zlib checksum (the stream's last 4 bytes) with the chunk's CRC made good again.
    let mut adler = png.clone();
    adler[data.end - 1] ^= 0x01;
    let crc = crc32(&adler[data.start - 4..data.end]);
    adler[data.end..data.end + 4].copy_from_slice(&crc.to_be_bytes());
    assert_eq!(corrupt(&adler, "adler32"), "format");
    let mut crc = png.clone();
    crc[data.end + 2] ^= 0x10;
    assert_eq!(corrupt(&crc, "IDAT CRC"), "format");
    assert_eq!(corrupt(&png[..png.len() - 12], "no IEND"), "truncated");
    // Up to `IEND`'s type: `png` stops at the header of the chunk after the image data, so
    // nothing after it is read. Every `IDAT` CRC and the Adler-32 are checked by then.
    for cut in data.end - 6..png.len() - 4 {
        assert_eq!(
            corrupt(&png[..cut], &format!("cut at {cut}")),
            "truncated",
            "cut at {cut}"
        );
    }
    let whole = ok(&png);
    for cut in png.len() - 4..png.len() {
        assert_eq!(ok(&png[..cut]), whole, "cut at {cut}, in IEND's CRC");
    }
}

/// An Adam7-interlaced PNG decodes to the same picture as the plain one, at sizes where some
/// passes are empty.
#[test]
fn png_interlaced_matches_plain() {
    for (w, h) in [(13u32, 11u32), (1, 1), (3, 2), (9, 1)] {
        let rgba: Vec<u8> = (0..w * h * 4).map(|i| (i * 29 % 253) as u8).collect();
        let plain = ok(&testing::png(w, h, &rgba, &Meta::default()));
        let laced = ok(&testing::png_interlaced(w, h, &rgba));
        assert_eq!(laced, plain, "{w}×{h}");
    }
}

/// Decoded pictures are tight: a 16-bit PNG's (RGBA or RGB, reduced to 8 bits) holds no more
/// than its RGBA8 bytes, so a cache costing pictures by length counts all of it.
#[test]
fn png16_picture_is_tight() {
    let (w, h) = (33u32, 7u32);
    let n = (w * h) as usize;
    for (color, channels) in [(png::ColorType::Rgba, 4), (png::ColorType::Rgb, 3)] {
        let spec = PngSpec {
            color,
            depth: png::BitDepth::Sixteen,
            palette: None,
            trns: None,
        };
        let data: Vec<u8> = (0..n * channels * 2).map(|i| (i * 7) as u8).collect();
        let img = ok(&testing::png_custom(
            w,
            h,
            &spec,
            &[&data],
            &Meta::default(),
        ));
        let px = &img.rgba8_premultiplied;
        assert_eq!((px.len(), px.capacity()), (4 * n, 4 * n), "{color:?}");
    }
}

/// A palette with `tRNS` expands to RGBA (entries past `tRNS` opaque); grey at 2 bits scales
/// `v × 255 / 3`; 16-bit grey reduces as RGBA16 does.
#[test]
fn png_palette_trns_and_grey() {
    let palette = PngSpec {
        color: png::ColorType::Indexed,
        depth: png::BitDepth::Eight,
        palette: Some(vec![255, 0, 0, 0, 255, 0, 10, 20, 30]),
        trns: Some(vec![0, 128]),
    };
    let img = ok(&testing::png_custom(
        3,
        1,
        &palette,
        &[&[0, 1, 2]],
        &Meta::default(),
    ));
    assert_eq!(
        img.rgba8_premultiplied,
        [0, 0, 0, 0, 0, 128, 0, 128, 10, 20, 30, 255]
    );
    let grey2 = PngSpec {
        color: png::ColorType::Grayscale,
        depth: png::BitDepth::Two,
        palette: None,
        trns: None,
    };
    let img = ok(&testing::png_custom(
        4,
        1,
        &grey2,
        &[&[0b00_01_10_11]],
        &Meta::default(),
    ));
    assert_eq!(
        img.rgba8_premultiplied,
        [
            0, 0, 0, 255, 85, 85, 85, 255, 170, 170, 170, 255, 255, 255, 255, 255
        ]
    );
    let grey16 = PngSpec {
        depth: png::BitDepth::Sixteen,
        ..grey2
    };
    // 128 → 0.498 (0), 32896 → 128, 65535 → 255.
    let data = [0x00, 0x80, 0x80, 0x80, 0xff, 0xff];
    let img = ok(&testing::png_custom(
        3,
        1,
        &grey16,
        &[&data],
        &Meta::default(),
    ));
    assert_eq!(
        img.rgba8_premultiplied,
        [0, 0, 0, 255, 128, 128, 128, 255, 255, 255, 255, 255]
    );
}

/// An APNG and an animated WebP decode to their first frame.
#[test]
fn animations_decode_first_frame() {
    let first: Vec<u8> = [200u8, 10, 10, 255].repeat(6);
    let second: Vec<u8> = [10u8, 10, 200, 255].repeat(6);
    let spec = PngSpec {
        color: png::ColorType::Rgba,
        depth: png::BitDepth::Eight,
        palette: None,
        trns: None,
    };
    let apng = testing::png_custom(3, 2, &spec, &[&first, &second], &Meta::default());
    assert!(apng.windows(4).any(|c| c == b"acTL"), "an APNG");
    assert_eq!(ok(&apng).rgba8_premultiplied, first);
    let webp = testing::webp_animated(3, 2, &[&first, &second]);
    let img = ok(&webp);
    assert_eq!((img.width, img.height), (3, 2));
    assert_eq!(img.rgba8_premultiplied, first);
}

fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Lossy WebP is scalar integer code in `image-webp` (cross-architecture T0): its pixels are
/// pinned by hash, recorded from this decoder (FNV-1a 64 of the premultiplied RGBA8).
#[test]
fn webp_lossy_vp8_pinned() {
    let img = ok(&webp_hex::bytes(webp_hex::LOSSY_TESTSRC2_16X16));
    assert_eq!(
        (img.width, img.height, img.colour),
        (16, 16, ImageColour::Srgb)
    );
    assert!(img.rgba8_premultiplied.chunks(4).all(|p| p[3] == 255));
    assert_eq!(fnv1a(&img.rgba8_premultiplied), 0x2315_220c_eb29_50e8);
}

/// libwebp's lossless files (transforms, colour cache, meta-Huffman codes) decode to exactly
/// what ffmpeg's own WebP decoder gives: its RGBA, premultiplied with the pinned rounding,
/// hashed (FNV-1a 64) when the fixtures were made.
#[test]
fn webp_libwebp_lossless_exact() {
    for (hex, (w, h), want) in [
        (
            webp_hex::LOSSLESS_TESTSRC2_128X96,
            (128, 96),
            0x07e3_58ec_f5df_ec81u64,
        ),
        (
            webp_hex::LOSSLESS_GRADIENTS_256X192,
            (256, 192),
            0x8498_f9a1_d701_bb58,
        ),
        (
            webp_hex::LOSSLESS_GRADIENTS_512X384,
            (512, 384),
            0x50d3_d494_feef_631c,
        ),
    ] {
        let img = ok(&webp_hex::bytes(hex));
        assert_eq!((img.width, img.height), (w, h));
        assert_eq!(fnv1a(&img.rgba8_premultiplied), want, "{w}×{h}");
    }
}

/// A lossy WebP with a separate alpha plane (`ALPH`, coded losslessly): its alpha is exactly
/// ffmpeg's (hashed when the fixtures were made, alpha `x × 255 / width`), every colour is
/// premultiplied (no more than its alpha), and its pixels are pinned by hash, recorded from
/// this decoder.
#[test]
fn webp_lossy_alpha_plane() {
    for (hex, (w, h), alpha, pixels) in [
        (
            webp_hex::LOSSY_ALPHA_GRADIENTS_256X192,
            (256u32, 192u32),
            0x12ad_e528_1c6f_2325u64,
            LOSSY_ALPHA_256X192_FNV,
        ),
        (
            webp_hex::LOSSY_ALPHA_GRADIENTS_512X384,
            (512, 384),
            0x10e6_7432_8620_2325,
            LOSSY_ALPHA_512X384_FNV,
        ),
    ] {
        let img = ok(&webp_hex::bytes(hex));
        assert_eq!((img.width, img.height), (w, h));
        let px = &img.rgba8_premultiplied;
        let a: Vec<u8> = px.iter().skip(3).step_by(4).copied().collect();
        assert_eq!(fnv1a(&a), alpha, "{w}×{h} alpha");
        assert!(px.chunks(4).all(|p| p[..3].iter().all(|&c| c <= p[3])));
        assert_eq!(fnv1a(px), pixels, "{w}×{h} pixels");
    }
}

const LOSSY_ALPHA_256X192_FNV: u64 = 0x8e708a521fc278fa;
const LOSSY_ALPHA_512X384_FNV: u64 = 0x273416f90714fbd9;

/// A PNG's colour chunks in the PNG specification's order (#128): `cICP`, then `iCCP`, then
/// `sRGB`, then `gAMA`/`cHRM`. A Display P3 profile beside `sRGB` is Display P3 (the profile
/// comes first; until #128 `sRGB` won), and `cICP` wins over both.
#[test]
fn png_colour_chunks_in_the_specs_order() {
    let px = [10u8, 20, 30, 255];
    let p3 = profile(icc::DISPLAY_P3, icc::D50, 2.4);
    let cases = [
        (Some(p3.clone()), true, None, ImageColour::DisplayP3),
        (Some(p3.clone()), false, None, ImageColour::DisplayP3),
        (None, true, None, ImageColour::Srgb),
        (
            Some(p3.clone()),
            true,
            Some([1, 13, 0, 1]),
            ImageColour::Srgb,
        ),
        (None, false, Some([12, 13, 0, 1]), ImageColour::DisplayP3),
    ];
    for (icc, srgb, cicp, want) in cases {
        let meta = Meta {
            icc,
            srgb,
            cicp,
            // Linear, so they would warn were they read: they never are with any chunk above.
            gama: Some(1.0),
            ..Meta::default()
        };
        let bytes = testing::png(1, 1, &px, &meta);
        assert_eq!(bytes.windows(4).any(|c| c == b"sRGB"), srgb);
        assert_eq!(bytes.windows(4).any(|c| c == b"cICP"), cicp.is_some());
        let img = ok(&bytes);
        assert_eq!((img.colour, img.warnings.len()), (want, 0), "{meta:?}");
    }
}

/// The colour and warning of a 1×1 PNG carrying `meta`: `(colour, (reason, chunk))`.
fn png_colour(meta: &Meta) -> (ImageColour, Option<(String, String)>) {
    let img = ok(&testing::png(1, 1, &[10, 20, 30, 255], meta));
    assert!(img.warnings.len() <= 1, "{:?}", img.warnings);
    let w = img.warnings.first().map(|w| {
        assert_eq!(w.code, "COLOUR_PROFILE_UNSUPPORTED");
        assert_eq!(w.details["format"], "png");
        let s = |k: &str| w.details[k].as_str().unwrap().to_owned();
        (s("reason"), s("chunk"))
    });
    (img.colour, w)
}

/// `cICP` (#128): sRGB's or P3's primaries with a display transfer and full range are drawn as
/// such; other primaries, PQ, HLG, linear and narrow range are drawn as sRGB with the warning.
#[test]
fn png_cicp_classified() {
    let cicp = |c: [u8; 4]| {
        png_colour(&Meta {
            cicp: Some(c),
            ..Meta::default()
        })
    };
    for t in [1, 6, 13, 14, 15] {
        assert_eq!(
            cicp([1, t, 0, 1]),
            (ImageColour::Srgb, None),
            "transfer {t}"
        );
        assert_eq!(
            cicp([12, t, 0, 1]),
            (ImageColour::DisplayP3, None),
            "transfer {t}"
        );
    }
    let warns = |c, reason: &str| {
        assert_eq!(
            cicp(c),
            (
                ImageColour::Srgb,
                Some((reason.to_owned(), "cICP".to_owned()))
            ),
            "{c:?}"
        );
    };
    warns([9, 13, 0, 1], "primaries");
    warns([5, 13, 0, 1], "primaries");
    warns([9, 16, 0, 1], "trc");
    warns([1, 18, 0, 1], "trc");
    warns([1, 8, 0, 1], "trc");
    warns([1, 13, 0, 0], "range");
}

/// A `cICP` that `png` 0.18 refuses outright (matrix coefficients other than 0, a range flag
/// above 1: an `IoError`, where it skips other malformed ancillary chunks) is dropped and the
/// image drawn as sRGB with the warning, the pixels the same as without it (#128 review).
#[test]
fn png_cicp_the_decoder_refuses_is_dropped_with_a_warning() {
    let px = [10u8, 20, 30, 255, 200, 100, 50, 128];
    let plain = ok(&testing::png(2, 1, &px, &Meta::default()));
    for (c, reason) in [([1, 13, 1, 1], "matrix"), ([1, 13, 0, 2], "range")] {
        let meta = Meta {
            cicp: Some(c),
            // Ignored: a cICP chunk was there, whatever it said.
            gama: Some(1.0),
            ..Meta::default()
        };
        let img = ok(&testing::png(2, 1, &px, &meta));
        assert_eq!(img.rgba8_premultiplied, plain.rgba8_premultiplied, "{c:?}");
        assert_eq!(img.colour, ImageColour::Srgb);
        assert_eq!(img.warnings.len(), 1, "{:?}", img.warnings);
        assert_eq!(img.warnings[0].code, "COLOUR_PROFILE_UNSUPPORTED");
        assert_eq!(
            (
                &img.warnings[0].details["reason"],
                &img.warnings[0].details["chunk"]
            ),
            (&serde_json::json!(reason), &serde_json::json!("cICP"))
        );
    }
}

/// A `cICP` whose CRC fails is skipped by `png`, so it never fails the decode and decides
/// nothing: beside a Display P3 profile the image is Display P3, with no warning, even when
/// what the chunk says would be refused (#128 review).
#[test]
fn png_cicp_with_a_bad_crc_is_skipped() {
    let px = [10u8, 20, 30, 255];
    for c in [[1, 13, 1, 1], [1, 13, 0, 2], [9, 16, 0, 1]] {
        let meta = Meta {
            icc: Some(profile(icc::DISPLAY_P3, icc::D50, 2.4)),
            cicp: Some(c),
            ..Meta::default()
        };
        let mut bytes = testing::png(1, 1, &px, &meta);
        let at = bytes.windows(4).position(|w| w == b"cICP").unwrap();
        bytes[at + 8] ^= 0xff; // the chunk's CRC
        let img = ok(&bytes);
        assert_eq!(
            (img.colour, img.warnings.len()),
            (ImageColour::DisplayP3, 0),
            "{c:?}"
        );
    }
    // Both bad: `range`, as `png` checks it first.
    let meta = Meta {
        cicp: Some([1, 13, 1, 2]),
        ..Meta::default()
    };
    let img = ok(&testing::png(1, 1, &px, &meta));
    assert_eq!(img.warnings[0].details["reason"], "range");
}

/// `gAMA` and `cHRM` (#128), with no `cICP`, `iCCP` or `sRGB`: a display gamma and sRGB's or
/// P3's primaries with a D65 white are drawn as such; a linear gamma, another white or other
/// primaries are drawn as sRGB with the warning naming the chunk.
#[test]
fn png_gama_and_chrm_classified() {
    let chrm = |p: [[f64; 2]; 3]| Some([icc::D65_XY, p[0], p[1], p[2]]);
    let m = |gama, chrm| Meta {
        gama,
        chrm,
        ..Meta::default()
    };
    let srgb = (ImageColour::Srgb, None);
    assert_eq!(png_colour(&m(Some(0.454_55), None)), srgb);
    assert_eq!(png_colour(&m(Some(1.0 / 1.8), None)), srgb);
    assert_eq!(png_colour(&m(Some(0.454_55), chrm(icc::SRGB))), srgb);
    assert_eq!(png_colour(&m(None, chrm(icc::SRGB))), srgb);
    assert_eq!(
        png_colour(&m(Some(0.454_55), chrm(icc::DISPLAY_P3))),
        (ImageColour::DisplayP3, None)
    );
    let warn = |reason: &str, chunk: &str| Some((reason.to_owned(), chunk.to_owned()));
    assert_eq!(
        png_colour(&m(Some(1.0), None)),
        (ImageColour::Srgb, warn("trc", "gAMA"))
    );
    let adobe = [[0.64, 0.33], [0.21, 0.71], [0.15, 0.06]];
    assert_eq!(
        png_colour(&m(Some(0.454_55), chrm(adobe))),
        (ImageColour::Srgb, warn("primaries", "cHRM"))
    );
    let d50 = Some([[0.3457, 0.3585], icc::SRGB[0], icc::SRGB[1], icc::SRGB[2]]);
    assert_eq!(
        png_colour(&m(None, d50)),
        (ImageColour::Srgb, warn("whitePoint", "cHRM"))
    );
}

/// The sRGB transfer curve sampled at `n` points, as a `curv` table.
fn srgb_table(n: usize) -> Vec<u16> {
    (0..n)
        .map(|i| {
            let v = i as f64 / (n - 1) as f64;
            let l = if v <= 0.040_45 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            };
            (l * 65_535.0).round() as u16
        })
        .collect()
}

/// A grey profile is sRGB. Curves: `curv` tables and `para` functions of display gamma pass;
/// linear ones (a two-entry or identity table, `para` gamma 1) and an empty table are `trc`.
/// The profile connection space must be XYZ (`pcs` otherwise).
#[test]
fn icc_grey_curves_and_pcs() {
    let mut grey = profile(icc::SRGB, icc::D50, 2.2);
    grey[16..20].copy_from_slice(b"GRAY");
    assert_eq!(icc::classify(&grey), Ok(ImageColour::Srgb));
    let meta = Meta {
        icc: Some(grey),
        ..Meta::default()
    };
    let img = ok(&testing::png(1, 1, &[10, 20, 30, 255], &meta));
    assert_eq!((img.colour, img.warnings.len()), (ImageColour::Srgb, 0));

    let c = icc::colorants(icc::SRGB, icc::D65_XY);
    let srgb_para = vec![2.4, 1.0 / 1.055, 0.055 / 1.055, 1.0 / 12.92, 0.040_45];
    for curve in [
        Curve::Table(srgb_table(1024)),
        Curve::Table(srgb_table(26)),
        Curve::Para(0, vec![2.2]),
        Curve::Para(3, srgb_para),
    ] {
        let p = testing::icc_rgb_curve(c, icc::D50, &curve);
        assert_eq!(icc::classify(&p), Ok(ImageColour::Srgb), "{curve:?}");
    }
    for curve in [
        Curve::Table(vec![0, 65_535]),
        Curve::Table((0..256).map(|i| i * 257).collect()),
        Curve::Table(vec![]),
        Curve::Para(0, vec![1.0]),
    ] {
        let p = testing::icc_rgb_curve(c, icc::D50, &curve);
        assert_eq!(icc::classify(&p), Err("trc"), "{curve:?}");
    }

    let mut lab = profile(icc::SRGB, icc::D50, 2.2);
    lab[20..24].copy_from_slice(b"Lab ");
    assert_eq!(icc::classify(&lab), Err("pcs"));
}
