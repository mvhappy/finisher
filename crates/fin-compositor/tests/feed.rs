//! The frame feed's pixels (plan 6B-2 Task 15, Decisions 13 and 14): `Compositor::scale_feed`
//! against its CPU twin `reference::feed::scale_feed` within T1 on any adapter (`FIN_GPU`,
//! `FIN_REQUIRE_GPU` as in `gpu.rs`), rotation applied, `gray8` as BT.709 luma, HDR through
//! the tone mapping, byte-repeatable on one adapter, and the feed's GPU identity taken from the
//! device's.

use fin_compositor::SourceFrame;
use fin_compositor::reference::feed::scale_feed;
use fin_compositor::reference::scale::scale_rgb;
use fin_core::Rational;
use fin_media::colour::{ChromaSiting, Matrix, Primaries, Range, Transfer};
use fin_media::jobs::FeedFormat;
use fin_media::testing::{Yuv420, pattern};
use fin_media::{ColourTags, PixelFormat, Rotation, Size};

fn source(p: &Yuv420, colour: ColourTags, rotation: Rotation) -> SourceFrame<'_> {
    let cw = p.width.div_ceil(2) as usize;
    SourceFrame {
        format: PixelFormat::I420,
        size: Size::new(p.width, p.height),
        planes: [&p.y, &p.u, &p.v],
        strides: [p.width as usize, cw, cw],
        colour,
        hdr: None,
        rotation,
        pixel_aspect: Rational::from_int(1),
        display: None,
    }
}

const PQ: ColourTags = ColourTags {
    primaries: Primaries::Bt2020,
    transfer: Transfer::Pq,
    matrix: Matrix::Bt2020Ncl,
    range: Range::Limited,
    siting: ChromaSiting::Left,
};

const HLG: ColourTags = ColourTags {
    transfer: Transfer::Hlg,
    ..PQ
};

/// `bytes` (`size`, `bpp` bytes a pixel) turned clockwise by `rotation`.
fn turn(bytes: &[u8], size: Size, bpp: usize, rotation: Rotation) -> Vec<u8> {
    let (w, h) = (size.width as usize, size.height as usize);
    let mut out = vec![0u8; bytes.len()];
    for y in 0..h {
        for x in 0..w {
            let (dx, dy, ow) = match rotation {
                Rotation::R0 => (x, y, w),
                Rotation::R90 => (h - 1 - y, x, h),
                Rotation::R180 => (w - 1 - x, h - 1 - y, w),
                Rotation::R270 => (y, w - 1 - x, h),
            };
            let (s, d) = ((y * w + x) * bpp, (dy * ow + dx) * bpp);
            out[d..d + bpp].copy_from_slice(&bytes[s..s + bpp]);
        }
    }
    out
}

fn code8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round_ties_even() as u8
}

/// A feed as RGBA8 for T1: `rgb8` with alpha 255, `gray8` as grey.
fn rgba(bytes: &[u8], format: FeedFormat) -> Vec<u8> {
    match format {
        FeedFormat::Rgb8 => bytes
            .chunks(3)
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect(),
        FeedFormat::Gray8 => bytes.iter().flat_map(|&g| [g, g, g, 255]).collect(),
    }
}

#[test]
fn reference_rgb8_is_the_scaled_picture_quantised() {
    let p = pattern(5, 320, 180, 3);
    let src = source(&p, ColourTags::BT709, Rotation::R0);
    let out = Size::new(128, 72);
    let rgb = scale_rgb(&src, out);
    let feed = scale_feed(&src, out, FeedFormat::Rgb8);
    assert_eq!(feed.len(), 128 * 72 * 3);
    for (px, c) in feed.chunks(3).zip(&rgb) {
        assert_eq!(px, [code8(c[0]), code8(c[1]), code8(c[2])]);
    }
}

#[test]
fn reference_gray8_is_bt709_luma() {
    // Full-range Y′ of the scaled (clamped) R′G′B′, rounded half to even.
    let p = pattern(5, 320, 180, 3);
    let src = source(&p, ColourTags::BT709, Rotation::R0);
    let out = Size::new(128, 72);
    let rgb = scale_rgb(&src, out);
    let gray = scale_feed(&src, out, FeedFormat::Gray8);
    assert_eq!(gray.len(), 128 * 72);
    for (g, c) in gray.iter().zip(&rgb) {
        let want = (fin_compositor::nv12::luma(*c) * 255.0).round_ties_even() as u8;
        assert_eq!(*g, want);
    }
    // White, black and mid grey: full range.
    for (y, want) in [(235u8, 255u8), (16, 0), (126, 128)] {
        let flat = Yuv420 {
            width: 32,
            height: 32,
            y: vec![y; 32 * 32],
            u: vec![128; 16 * 16],
            v: vec![128; 16 * 16],
        };
        let g = scale_feed(
            &source(&flat, ColourTags::BT709, Rotation::R0),
            Size::new(16, 16),
            FeedFormat::Gray8,
        );
        assert!(
            g.iter().all(|&c| c.abs_diff(want) <= 1),
            "{y}: {:?}",
            &g[..4]
        );
    }
}

#[test]
fn reference_rotation_is_applied_after_the_scale() {
    // A coded 320 × 180 picture shown at 90° makes a 72 × 128 feed: the 128 × 72 coded scale
    // turned clockwise, so the bytes are the coded pass's, permuted.
    let p = pattern(9, 320, 180, 3);
    for format in [FeedFormat::Rgb8, FeedFormat::Gray8] {
        let bpp = if format == FeedFormat::Rgb8 { 3 } else { 1 };
        let upright = scale_feed(
            &source(&p, ColourTags::BT709, Rotation::R0),
            Size::new(128, 72),
            format,
        );
        for rotation in [Rotation::R90, Rotation::R180, Rotation::R270] {
            let out = if rotation.swaps() {
                Size::new(72, 128)
            } else {
                Size::new(128, 72)
            };
            let got = scale_feed(&source(&p, ColourTags::BT709, rotation), out, format);
            assert_eq!(
                got,
                turn(&upright, Size::new(128, 72), bpp, rotation),
                "{rotation:?}"
            );
        }
    }
}

#[test]
fn feed_gpu_knows_the_empty_driver_digest() {
    // The feed's identity spots an adapter that reported no driver strings by this constant
    // (review B1); it must stay the compositor's `driver_id("", "")`.
    assert_eq!(
        fin_compositor::driver_id("", ""),
        fin_media::frames::gpu::EMPTY_DRIVER_ID
    );
}

#[cfg(not(target_os = "wasi"))]
mod gpu {
    use super::*;
    use fin_compositor::compare::{T1, passes, t1};
    use fin_compositor::{AdapterChoice, Compositor, Gpu};
    use fin_media::jobs::FeedGpu;

    fn gpu() -> Option<Gpu> {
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

    fn within_t1(name: &str, format: FeedFormat, want: &[u8], got: &[u8]) -> T1 {
        assert_eq!(got.len(), want.len(), "{name}");
        let m = t1(&rgba(want, format), &rgba(got, format));
        eprintln!("{name}: max |Δ| {}, PSNR {:.1} dB", m.max_abs, m.psnr);
        assert!(passes(&m), "{name}: {m:?}");
        m
    }

    const CASES: [(u32, u32, u32, u32); 5] = [
        (1920, 1080, 256, 144),
        (1280, 720, 1024, 576),
        (3840, 2160, 512, 288),
        (321, 181, 320, 180),
        (1080, 1920, 144, 256),
    ];

    #[test]
    fn feed_rgb8_within_t1_of_reference() {
        let Some(gpu) = gpu() else { return };
        eprintln!("gpu: {:?}", gpu.info());
        let mut c = Compositor::new(&gpu);
        for (w, h, ow, oh) in CASES {
            let p = pattern(7, w, h, 11);
            let src = source(&p, ColourTags::BT709, Rotation::R0);
            let out = Size::new(ow, oh);
            let name = format!("{w}x{h}→{ow}x{oh} rgb8");
            let want = scale_feed(&src, out, FeedFormat::Rgb8);
            let got = c.scale_feed(&gpu, &src, out, FeedFormat::Rgb8).unwrap();
            assert_eq!(got.len(), (ow * oh * 3) as usize, "{name}: tight rows");
            let m = within_t1(&name, FeedFormat::Rgb8, &want, &got);
            // What lavapipe gives (2026-11-18: max 1, PSNR 61–62 dB), with margin: one code
            // at most, and no pixel off by more than 2.
            assert!(m.max_abs <= 1, "{name}: {m:?}");
            assert!(m.psnr >= 55.0, "{name}: {m:?}");
            assert_eq!(m.over_2, 0.0, "{name}: {m:?}");
            // NV12 in gives the same as the I420 it came from.
            let uv: Vec<u8> = p.u.iter().zip(&p.v).flat_map(|(u, v)| [*u, *v]).collect();
            let cw = w.div_ceil(2) as usize;
            let nv = SourceFrame {
                format: PixelFormat::Nv12,
                planes: [&p.y, &uv, &[]],
                strides: [w as usize, 2 * cw, 0],
                ..src
            };
            let from_nv12 = c.scale_feed(&gpu, &nv, out, FeedFormat::Rgb8).unwrap();
            assert_eq!(from_nv12, got, "{name} nv12");
        }
        // A picture the compositor cannot read is refused, and so is a size under 2.
        let p = pattern(7, 320, 180, 1);
        let bad = SourceFrame {
            format: PixelFormat::I444,
            ..source(&p, ColourTags::BT709, Rotation::R0)
        };
        let e = c
            .scale_feed(&gpu, &bad, Size::new(32, 32), FeedFormat::Rgb8)
            .unwrap_err();
        assert_eq!(e.code, "UNSUPPORTED_PIXEL_FORMAT");
        let e = c
            .scale_feed(
                &gpu,
                &source(&p, ColourTags::BT709, Rotation::R0),
                Size::new(1, 32),
                FeedFormat::Gray8,
            )
            .unwrap_err();
        assert_eq!(e.code, "INVALID_OP");
    }

    #[test]
    fn feed_non_square_pixels_within_t1() {
        // Anamorphic sources (review O4): 1440 × 1080 coded at 4:3 pixels is shown 1920 × 1080,
        // 720 × 576 at 16:11 about 1047 × 576; the feed takes the display's aspect, and the
        // pass scales the coded picture to it.
        let Some(gpu) = gpu() else { return };
        let mut c = Compositor::new(&gpu);
        for (w, h, n, d) in [(1440, 1080, 4, 3), (720, 576, 16, 11)] {
            let par = Rational::new(n, d).unwrap();
            let p = pattern(5, w, h, 3);
            let mut src = source(&p, ColourTags::BT709, Rotation::R0);
            src.pixel_aspect = par;
            let display = fin_media::display_size(src.size, Rotation::R0, par);
            let out = fin_media::frames::feed_size(display, 256).unwrap();
            assert!(
                out.width * h > out.height * w,
                "{out:?} keeps the display aspect"
            );
            for format in [FeedFormat::Rgb8, FeedFormat::Gray8] {
                let name = format!("{w}x{h} par {n}/{d} {format:?}");
                let want = scale_feed(&src, out, format);
                let got = c.scale_feed(&gpu, &src, out, format).unwrap();
                let m = within_t1(&name, format, &want, &got);
                assert!(m.max_abs <= 1, "{name}: {m:?}");
            }
        }
    }

    #[test]
    fn feed_rotation_applied() {
        let Some(gpu) = gpu() else { return };
        let mut c = Compositor::new(&gpu);
        let p = pattern(3, 640, 360, 5);
        for format in [FeedFormat::Rgb8, FeedFormat::Gray8] {
            let bpp = if format == FeedFormat::Rgb8 { 3 } else { 1 };
            let coded = Size::new(256, 144);
            let upright = c
                .scale_feed(
                    &gpu,
                    &source(&p, ColourTags::BT709, Rotation::R0),
                    coded,
                    format,
                )
                .unwrap();
            for rotation in [Rotation::R90, Rotation::R180, Rotation::R270] {
                let out = if rotation.swaps() {
                    Size::new(144, 256)
                } else {
                    coded
                };
                let src = source(&p, ColourTags::BT709, rotation);
                let got = c.scale_feed(&gpu, &src, out, format).unwrap();
                assert_eq!(
                    got,
                    turn(&upright, coded, bpp, rotation),
                    "{format:?} {rotation:?}"
                );
                within_t1(
                    &format!("{format:?} {rotation:?}"),
                    format,
                    &scale_feed(&src, out, format),
                    &got,
                );
            }
        }
    }

    #[test]
    fn feed_gray8_is_bt709_luma() {
        let Some(gpu) = gpu() else { return };
        let mut c = Compositor::new(&gpu);
        for (w, h, ow, oh) in CASES {
            let p = pattern(7, w, h, 11);
            let src = source(&p, ColourTags::BT709, Rotation::R0);
            let out = Size::new(ow, oh);
            let gray = c.scale_feed(&gpu, &src, out, FeedFormat::Gray8).unwrap();
            assert_eq!(gray.len(), (ow * oh) as usize);
            within_t1(
                &format!("{w}x{h}→{ow}x{oh} gray8"),
                FeedFormat::Gray8,
                &scale_feed(&src, out, FeedFormat::Gray8),
                &gray,
            );
            // The same shader's luma of its own R′G′B′: within one code of Y′ of the rgb8 feed
            // (rgb8 is quantised before this luma is taken, gray8 after).
            let rgb = c.scale_feed(&gpu, &src, out, FeedFormat::Rgb8).unwrap();
            for (g, px) in gray.iter().zip(rgb.chunks(3)) {
                let y = fin_compositor::nv12::luma([0, 1, 2].map(|k| px[k] as f32 / 255.0));
                assert!(g.abs_diff(code8(y)) <= 1, "{g} vs {px:?}");
            }
        }
    }

    #[test]
    fn feed_hdr_pq_and_hlg_within_t1() {
        let Some(gpu) = gpu() else { return };
        let mut c = Compositor::new(&gpu);
        for (colour, name) in [(PQ, "pq"), (HLG, "hlg")] {
            let p = pattern(11, 640, 360, 7);
            let src = source(&p, colour, Rotation::R0);
            let sdr = source(&p, ColourTags::BT709, Rotation::R0);
            let out = Size::new(256, 144);
            for format in [FeedFormat::Rgb8, FeedFormat::Gray8] {
                let want = scale_feed(&src, out, format);
                let got = c.scale_feed(&gpu, &src, out, format).unwrap();
                within_t1(&format!("{name} {format:?}"), format, &want, &got);
                // The tone mapping ran: the same codes tagged SDR give another picture.
                assert_ne!(
                    got,
                    c.scale_feed(&gpu, &sdr, out, format).unwrap(),
                    "{name}"
                );
            }
        }
    }

    #[test]
    fn feed_repeatable_on_one_adapter() {
        let Some(gpu) = gpu() else { return };
        let p = pattern(13, 1920, 1080, 9);
        let out = Size::new(256, 144);
        for (colour, format) in [
            (ColourTags::BT709, FeedFormat::Rgb8),
            (ColourTags::BT709, FeedFormat::Gray8),
            (PQ, FeedFormat::Rgb8),
        ] {
            let src = source(&p, colour, Rotation::R90);
            let out = Size::new(out.height, out.width);
            let mut a = Compositor::new(&gpu);
            let first = a.scale_feed(&gpu, &src, out, format).unwrap();
            let again = a.scale_feed(&gpu, &src, out, format).unwrap();
            // A fresh compositor (new pipelines and pool) on the same device.
            let mut b = Compositor::new(&gpu);
            let fresh = b.scale_feed(&gpu, &src, out, format).unwrap();
            assert_eq!(first, again, "{format:?}");
            assert_eq!(first, fresh, "{format:?}");
        }
        // A second device on the same adapter.
        let gpu2 = self::gpu().expect("the same adapter again");
        let src = source(&p, ColourTags::BT709, Rotation::R0);
        let one = Compositor::new(&gpu)
            .scale_feed(&gpu, &src, out, FeedFormat::Rgb8)
            .unwrap();
        let two = Compositor::new(&gpu2)
            .scale_feed(&gpu2, &src, out, FeedFormat::Rgb8)
            .unwrap();
        assert_eq!(one, two);
    }

    #[test]
    fn feed_gpu_from_device_driver_id() {
        let Some(gpu) = gpu() else { return };
        let info = gpu.info();
        let g: FeedGpu = gpu.feed_gpu();
        // An adapter without driver strings (Metal: every Mac's is the empty digest) is
        // identified by its backend, name and OS build instead (#448); any other by its driver.
        if info.driver_id == fin_media::frames::gpu::EMPTY_DRIVER_ID {
            assert_ne!(g.driver_id, info.driver_id);
        } else {
            assert_eq!(g.driver_id, info.driver_id);
        }
        assert_eq!(g.driver_id.len(), 16);
        assert!(
            g.driver_id
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );
        assert_eq!(
            (
                g.backend.as_str(),
                g.name.as_str(),
                g.vendor,
                g.device,
                g.software
            ),
            (
                info.backend.as_str(),
                info.name.as_str(),
                info.vendor,
                info.device,
                info.software
            )
        );
        // The same identity the capability report's `GpuAdapter` gives (Decision 14: nothing
        // new is hashed).
        let adapter = fin_media::jobs::GpuAdapter {
            backend: info.backend.clone(),
            device_type: info.device_type.clone(),
            name: info.name.clone(),
            vendor: info.vendor,
            device: info.device,
            driver_major: info.driver_major,
            software: info.software,
            adapters_seen: info.adapters_seen,
            pick: info.pick,
            pinned: info.pinned,
            pin_source: info.pin_source,
            driver_id: Some(info.driver_id.clone()),
        };
        assert_eq!(FeedGpu::of(&adapter), Some(g));
        if std::env::var("FIN_GPU").as_deref() == Ok("software") {
            assert!(
                gpu.feed_gpu().software,
                "lavapipe and WARP have identities too"
            );
        }
    }
}
