//! `fin-graphics::image` (6D Decision 12, Task 13): PNG, JPEG and WebP decode into premultiplied
//! RGBA8, EXIF orientation, ICC classification and limits, over fixtures written in code by
//! `image::testing`.
#![cfg(feature = "image")]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use fin_graphics::image::testing::{self, Curve, JpegMode, Meta, PngSpec};
use fin_graphics::image::{DecodedImage, ImageColour, ImageLimits, decode, icc};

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
    assert_eq!(d["maxPixels"], 32_768u64 * 32_768);
    // The default 64 Mpx applies to JPEG and WebP headers too.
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
/// truncated}`: cut mid-scan, in the last row of blocks, or just before its end marker (`EOI`).
#[test]
fn truncated_jpeg_typed() {
    let rgb: Vec<u8> = (0..64 * 64 * 3).map(|i| (i * 37 % 251) as u8).collect();
    let limits = ImageLimits::default();
    for mode in [JpegMode::Baseline, JpegMode::Progressive] {
        let jpeg = testing::jpeg(64, 64, &rgb, mode, &Meta::default());
        assert_eq!(ok(&jpeg).width, 64, "{mode:?} whole");
        for cut in [jpeg.len() / 2, jpeg.len() - 20, jpeg.len() - 2] {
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

/// What a decode holds beyond the working set `max_bytes` counts: Huffman and filter tables,
/// metadata, the decoders' copies of compressed data, and a PNG's inflate and row buffers
/// (about 400 KiB here).
const FIXED_OVERHEAD: usize = 512 * 1024;

/// `max_bytes` bounds the decode's peak heap (pictures, decoder buffers and the EXIF
/// orientation copy, less a fixed overhead): each fixture decodes at the smallest limit it is
/// accepted under, within it, and the pinned working sets are the documented ones
/// (`P = width × height`).
#[test]
fn decode_memory_within_max_bytes() {
    let (w, h) = (512u32, 384u32);
    let p = u64::from(w * h);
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
    let cases: Vec<(&str, Vec<u8>, Option<u64>)> = vec![
        ("png rgba8", testing::png(w, h, &rgba, &m), Some(4 * p)),
        ("png rgba16", testing::png16(w, h, &wide), Some(8 * p)),
        (
            "png grey",
            testing::png_custom(w, h, &grey_spec, &[&grey], &m),
            Some(4 * p),
        ),
        (
            "png rotated",
            testing::png(w, h, &rgba, &rotated),
            Some(8 * p),
        ),
        (
            "webp alpha",
            testing::webp_lossless(w, h, &rgba, &m),
            Some(4 * p),
        ),
        (
            "webp opaque",
            testing::webp_lossless(w, h, &opaque, &m),
            Some(8 * p),
        ),
        (
            "webp rotated",
            testing::webp_lossless(w, h, &rgba, &rotated),
            Some(8 * p),
        ),
        (
            "webp animated",
            testing::webp_animated(w, h, &[&rgba, &opaque]),
            None,
        ),
        ("webp lossy", LOSSY_VP8_16X16.to_vec(), None),
        (
            "jpeg baseline",
            testing::jpeg(w, h, &rgb, JpegMode::Baseline, &m),
            None,
        ),
        (
            "jpeg progressive",
            testing::jpeg(w, h, &rgb, JpegMode::Progressive, &m),
            None,
        ),
        (
            "jpeg rotated",
            testing::jpeg(w, h, &rgb, JpegMode::Baseline, &rotated),
            None,
        ),
    ];
    for (name, bytes, pinned) in cases {
        let edge = bytes_edge(&bytes);
        if let Some(want) = pinned {
            assert_eq!(edge, want, "{name}: working set {edge}, documented {want}");
        }
        let limits = ImageLimits {
            max_bytes: edge,
            ..ImageLimits::default()
        };
        let (r, peak) = peak_bytes(|| decode(&bytes, &limits));
        r.expect("decodes at its edge");
        assert!(
            peak as u64 <= edge + FIXED_OVERHEAD as u64,
            "{name}: peak {peak} bytes, max_bytes {edge} (+{FIXED_OVERHEAD})"
        );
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

/// A 16×16 lossy (VP8) WebP of ffmpeg's `testsrc2`, written by libwebp (`-quality 60`).
const LOSSY_VP8_16X16: [u8; 230] = hex(concat!(
    "52494646de0000005745425056503820d2000000f003009d012a1000100001a04227b002744600658079527b0cfed111",
    "b07eb11801acf5a98597f20000fef5e5788352c1f01bbfbfd9bcb2d79d8e863ebe425726c711df5e77186cb17f7160c0",
    "68025c69fc31d2763df368f5717783ce5a65479ad51fa13c97c8248b0ac6bf92c7e64cd2fffc589b88302fdef87fea8c",
    "5a92f3c846082980c561067e02fff936da5b8f3ff11bbbcbf5d35d08ff29dd8a43ffc07debfac676f91c93bc187f4c2d",
    "b387ffac3265b76b5e7b4dbeedbfeed8ae497ff6e6e651c1a65878f239062cce5aeee2800000",
));

const fn hex<const N: usize>(s: &str) -> [u8; N] {
    const fn nibble(c: u8) -> u8 {
        match c {
            b'0'..=b'9' => c - b'0',
            _ => c - b'a' + 10,
        }
    }
    let b = s.as_bytes();
    assert!(b.len() == 2 * N);
    let mut out = [0; N];
    let mut i = 0;
    while i < N {
        out[i] = nibble(b[2 * i]) << 4 | nibble(b[2 * i + 1]);
        i += 1;
    }
    out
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
    let img = ok(&LOSSY_VP8_16X16);
    assert_eq!(
        (img.width, img.height, img.colour),
        (16, 16, ImageColour::Srgb)
    );
    assert!(img.rgba8_premultiplied.chunks(4).all(|p| p[3] == 255));
    assert_eq!(fnv1a(&img.rgba8_premultiplied), LOSSY_VP8_FNV);
}

const LOSSY_VP8_FNV: u64 = 0x2315220ceb2950e8;

/// A PNG `sRGB` chunk wins over an `iCCP` profile beside it: a Display P3 profile with `sRGB`
/// is sRGB, without it Display P3.
#[test]
fn png_srgb_chunk_overrides_iccp() {
    let px = [10u8, 20, 30, 255];
    let p3 = profile(icc::DISPLAY_P3, icc::D50, 2.4);
    for (srgb, want) in [(true, ImageColour::Srgb), (false, ImageColour::DisplayP3)] {
        let meta = Meta {
            icc: Some(p3.clone()),
            srgb,
            ..Meta::default()
        };
        let bytes = testing::png(1, 1, &px, &meta);
        assert!(bytes.windows(4).any(|c| c == b"iCCP"));
        assert_eq!(bytes.windows(4).any(|c| c == b"sRGB"), srgb);
        let img = ok(&bytes);
        assert_eq!(
            (img.colour, img.warnings.len()),
            (want, 0),
            "sRGB chunk {srgb}"
        );
    }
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
