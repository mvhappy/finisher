//! `fin-graphics::image` (6D Decision 12, Task 13): PNG, JPEG and WebP decode into premultiplied
//! RGBA8, EXIF orientation, ICC classification and limits, over fixtures written in code by
//! `image::testing`.
#![cfg(feature = "image")]

use fin_graphics::image::testing::{self, JpegMode, Meta};
use fin_graphics::image::{DecodedImage, ImageColour, ImageLimits, decode, icc};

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
    broken[20] ^= 0xff; // IHDR's CRC no longer matches
    assert_eq!(code(&broken, &limits).0, "MEDIA_CORRUPT");
    let webp = testing::webp_lossless(8, 8, &vec![1u8; 256], &Meta::default());
    let (c, d) = code(&webp[..webp.len() - 6], &limits);
    assert_eq!(
        (c.as_str(), d["format"].as_str()),
        ("MEDIA_CORRUPT", Some("webp"))
    );
    for junk in [&b"GIF89a......"[..], b"", b"\x89PN"] {
        assert_eq!(code(junk, &limits).0, "UNSUPPORTED_CONTAINER");
    }
}
