//! The CPU scale for software adapters (issue #113, `scale::cpu`): an exact halving of 8-bit
//! SDR 4:2:0 against `reference::scale::scale_nv12` (within one code, so well within T1) on
//! varied content (saturated and out-of-gamut colours, every matrix, range and siting, odd
//! output sizes, padded strides, I420 and NV12), the same bytes on any number of threads; and
//! `Compositor::scale_nv12`'s dispatch: on a CPU adapter the qualifying shapes take this path
//! and every other shape the GPU path, with `check_scale`'s errors first (`FIN_GPU`,
//! `FIN_REQUIRE_GPU` as in `gpu.rs`). The `#[ignore]`d benchmark times 1080p → 540.

// Timings only: `Instant` is native here (clippy.toml keeps it out of the library, 6F Task 8).
#![allow(clippy::disallowed_methods)]

use fin_compositor::SourceFrame;
use fin_compositor::compare::{T1, passes, t1};
use fin_compositor::nv12::Nv12Frame;
use fin_compositor::reference::scale::scale_nv12;
use fin_compositor::scale::cpu::{half_nv12_threads, qualifies};
use fin_core::Rational;
use fin_media::colour::{ChromaSiting, Matrix, Primaries, Range, Transfer};
use fin_media::testing::{Yuv420, pattern};
use fin_media::{ColourTags, PixelFormat, Rotation, Size};

/// A picture's planes as a source reads them: I420 with `pad` bytes past each row, or NV12.
struct Planes {
    format: PixelFormat,
    size: Size,
    planes: [Vec<u8>; 3],
    strides: [usize; 3],
}

impl Planes {
    fn i420(p: &Yuv420, pad: usize) -> Planes {
        let (w, cw) = (p.width as usize, p.width.div_ceil(2) as usize);
        let padded = |plane: &[u8], pw: usize| -> Vec<u8> {
            plane
                .chunks(pw)
                .flat_map(|row| row.iter().copied().chain(std::iter::repeat_n(0xEE, pad)))
                .collect()
        };
        Planes {
            format: PixelFormat::I420,
            size: Size::new(p.width, p.height),
            planes: [padded(&p.y, w), padded(&p.u, cw), padded(&p.v, cw)],
            strides: [w + pad, cw + pad, cw + pad],
        }
    }

    fn nv12(p: &Yuv420) -> Planes {
        Planes::nv12_padded(p, 0)
    }

    /// NV12 with `pad` bytes past each row (even: a UV row is whole pairs).
    fn nv12_padded(p: &Yuv420, pad: usize) -> Planes {
        let (w, cw) = (p.width as usize, p.width.div_ceil(2) as usize);
        let uv: Vec<u8> = p.u.iter().zip(&p.v).flat_map(|(u, v)| [*u, *v]).collect();
        let padded = |plane: &[u8], pw: usize| -> Vec<u8> {
            plane
                .chunks(pw)
                .flat_map(|row| row.iter().copied().chain(std::iter::repeat_n(0xEE, pad)))
                .collect()
        };
        Planes {
            format: PixelFormat::Nv12,
            size: Size::new(p.width, p.height),
            planes: [padded(&p.y, w), padded(&uv, 2 * cw), Vec::new()],
            strides: [w + pad, 2 * cw + pad, 0],
        }
    }

    /// As P010: each code in the high byte of its word (the 10-bit value `code << 2`).
    fn p010(p: &Yuv420) -> Planes {
        let cw = p.width.div_ceil(2) as usize;
        let words = |v: &mut dyn Iterator<Item = u8>| -> Vec<u8> {
            v.flat_map(|c| (u16::from(c) << 8).to_le_bytes()).collect()
        };
        let y = words(&mut p.y.iter().copied());
        let uv = words(&mut p.u.iter().zip(&p.v).flat_map(|(u, v)| [*u, *v]));
        Planes {
            format: PixelFormat::P010,
            size: Size::new(p.width, p.height),
            planes: [y, uv, Vec::new()],
            strides: [2 * p.width as usize, 4 * cw, 0],
        }
    }

    fn source(&self, colour: ColourTags) -> SourceFrame<'_> {
        SourceFrame {
            format: self.format,
            size: self.size,
            planes: [&self.planes[0], &self.planes[1], &self.planes[2]],
            strides: self.strides,
            colour,
            hdr: None,
            rotation: Rotation::R0,
            pixel_aspect: Rational::from_int(1),
            display: None,
        }
    }
}

/// Deterministic bytes (splitmix64).
struct Rng(u64);

impl Rng {
    fn byte(&mut self) -> u8 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (z ^ (z >> 31)) as u8
    }
}

/// Every code 0…255 in every plane, at random: most pixels out of gamut, many far out.
fn noise(width: u32, height: u32, seed: u64) -> Yuv420 {
    let mut r = Rng(seed);
    let (cw, ch) = (width.div_ceil(2) as usize, height.div_ceil(2) as usize);
    let mut plane = |n: usize| (0..n).map(|_| r.byte()).collect::<Vec<u8>>();
    Yuv420 {
        width,
        height,
        y: plane((width * height) as usize),
        u: plane(cw * ch),
        v: plane(cw * ch),
    }
}

/// Saturated blocks: the chroma extremes over dark, mid and bright luma, 8 × 8 each, with
/// hard edges between them (the clamp in R′G′B′ matters at every one).
fn blocks(width: u32, height: u32) -> Yuv420 {
    let (w, h) = (width as usize, height as usize);
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    let lumas = [0u8, 16, 81, 128, 200, 235, 255];
    let chromas = [0u8, 16, 64, 128, 192, 240, 255];
    let y = (0..h * w)
        .map(|i| lumas[(i % w / 8 + i / w / 8) % lumas.len()])
        .collect();
    let u = (0..ch * cw)
        .map(|i| chromas[(i % cw / 4 + 2 * (i / cw / 4)) % chromas.len()])
        .collect();
    let v = (0..ch * cw)
        .map(|i| chromas[(3 * (i % cw / 4) + i / cw / 4) % chromas.len()])
        .collect();
    Yuv420 {
        width,
        height,
        y,
        u,
        v,
    }
}

fn tags(matrix: Matrix, range: Range, siting: ChromaSiting) -> ColourTags {
    ColourTags {
        matrix,
        range,
        siting,
        ..ColourTags::BT709
    }
}

fn grey(plane: &[u8]) -> Vec<u8> {
    plane.iter().flat_map(|&c| [c, c, c, 255]).collect()
}

/// The largest code difference of each plane and T1 over each (as grey images).
fn compare(want: &Nv12Frame, got: &Nv12Frame) -> [(u8, T1); 2] {
    assert_eq!(got.size, want.size);
    assert_eq!(got.y.len(), want.y.len());
    assert_eq!(got.uv.len(), want.uv.len());
    [(&want.y, &got.y), (&want.uv, &got.uv)].map(|(a, b)| {
        let max = a
            .iter()
            .zip(b)
            .map(|(x, y)| x.abs_diff(*y))
            .max()
            .unwrap_or(0);
        (max, t1(&grey(a), &grey(b)))
    })
}

/// The CPU path on `threads` threads within one code of the reference (and so within T1);
/// returns the largest difference.
fn check(name: &str, planes: &Planes, colour: ColourTags, threads: usize) -> u8 {
    let src = planes.source(colour);
    let out = Size::new(planes.size.width / 2, planes.size.height / 2);
    let got = half_nv12_threads(&src, out, threads).unwrap_or_else(|| panic!("{name} qualifies"));
    let want = scale_nv12(&src, out);
    let mut worst = 0;
    for (plane, (max, m)) in ["y", "uv"].into_iter().zip(compare(&want, &got)) {
        assert!(
            max <= 1 && passes(&m),
            "{name} {plane}: max |Δ| {max}, {m:?}"
        );
        worst = worst.max(max);
    }
    worst
}

/// A picture of a size.
type Content = fn(u32, u32) -> Yuv420;

#[test]
fn the_cpu_halving_is_the_reference_within_one_code() {
    let mut worst = 0;
    let contents: [(&str, Content); 3] = [
        ("pattern", |w, h| pattern(5, w, h, 9)),
        ("noise", |w, h| noise(w, h, u64::from(w * 31 + h))),
        ("blocks", blocks),
    ];
    for (w, h) in [
        (1920, 1080),
        (1280, 720),
        (4, 4),
        (6, 6),
        (34, 70),
        (1282, 722),
    ] {
        for (kind, make) in contents {
            if kind == "pattern" && (w < 64 || h < 64) {
                continue;
            }
            let p = make(w, h);
            let name = format!("{kind} {w}x{h}");
            worst = worst.max(check(&name, &Planes::i420(&p, 0), ColourTags::BT709, 4));
        }
    }
    eprintln!("BT.709 limited: max |Δ| {worst}");
}

#[test]
fn every_matrix_range_and_siting() {
    let p = noise(322, 182, 7);
    let b = blocks(322, 182);
    let mut worst = 0;
    for matrix in [
        Matrix::Bt709,
        Matrix::Bt601,
        Matrix::Bt2020Ncl,
        Matrix::Unknown,
    ] {
        for range in [Range::Limited, Range::Full] {
            for siting in [
                ChromaSiting::Left,
                ChromaSiting::Center,
                ChromaSiting::TopLeft,
                ChromaSiting::Unknown,
            ] {
                let colour = tags(matrix, range, siting);
                for (kind, pic) in [("noise", &p), ("blocks", &b)] {
                    let name = format!("{kind} {matrix:?} {range:?} {siting:?}");
                    worst = worst.max(check(&name, &Planes::i420(pic, 0), colour, 3));
                    let nv12 = Planes::nv12_padded(pic, 6);
                    worst = worst.max(check(&format!("{name} nv12+6"), &nv12, colour, 3));
                }
            }
        }
    }
    eprintln!("all tags: max |Δ| {worst}");
}

/// The SDR primaries and transfers the ingest leaves alone (`Conversion::None`): Rec.709,
/// BT.601 and unknown primaries under every transfer but PQ and HLG.
#[test]
fn sdr_primaries_and_transfers_without_a_conversion() {
    let p = noise(130, 74, 21);
    let mut worst = 0;
    for primaries in [
        Primaries::Bt709,
        Primaries::Bt601_625,
        Primaries::Bt601_525,
        Primaries::Unknown,
    ] {
        for transfer in [
            Transfer::Bt709,
            Transfer::Srgb,
            Transfer::Linear,
            Transfer::Unknown,
        ] {
            let colour = ColourTags {
                primaries,
                transfer,
                ..tags(Matrix::Bt601, Range::Limited, ChromaSiting::Left)
            };
            let name = format!("{primaries:?} {transfer:?}");
            worst = worst.max(check(&name, &Planes::i420(&p, 0), colour, 2));
            worst = worst.max(check(&name, &Planes::nv12_padded(&p, 4), colour, 2));
        }
    }
    eprintln!("SDR primaries and transfers: max |Δ| {worst}");
}

#[test]
fn nv12_and_padded_strides_read_as_i420() {
    let p = noise(642, 362, 3);
    let colour = tags(Matrix::Bt601, Range::Full, ChromaSiting::Center);
    let out = Size::new(321, 181);
    let plain = Planes::i420(&p, 0);
    let want = half_nv12_threads(&plain.source(colour), out, 1).unwrap();
    for planes in [Planes::i420(&p, 13), Planes::nv12(&p)] {
        let got = half_nv12_threads(&planes.source(colour), out, 2).unwrap();
        assert_eq!(got, want, "{:?}", planes.format);
    }
    check("nv12", &Planes::nv12(&p), colour, 5);
}

#[test]
fn the_bytes_do_not_depend_on_the_threads() {
    // 541 output rows: 271 chroma rows, not a multiple of any band.
    let p = noise(1920, 1082, 11);
    let planes = Planes::i420(&p, 0);
    let src = planes.source(ColourTags::BT709);
    let out = Size::new(960, 541);
    let one = half_nv12_threads(&src, out, 1).unwrap();
    for threads in [2, 3, 7, 8, 64] {
        assert_eq!(
            half_nv12_threads(&src, out, threads).unwrap(),
            one,
            "{threads}"
        );
    }
    check("1920x1082", &planes, ColourTags::BT709, 7);
}

/// The shapes the CPU path refuses (each stays on the GPU path), from a qualifying 128 × 72.
fn refused(
    p: &Yuv420,
    i420: &Planes,
    p010: &Planes,
) -> Vec<(&'static str, Size, Planes, ColourTags)> {
    let half = Size::new(64, 36);
    let bt709 = ColourTags::BT709;
    let pq = ColourTags {
        primaries: Primaries::Bt2020,
        transfer: Transfer::Pq,
        matrix: Matrix::Bt2020Ncl,
        ..bt709
    };
    let hlg = ColourTags {
        transfer: Transfer::Hlg,
        ..pq
    };
    let wide = ColourTags {
        primaries: Primaries::Bt2020,
        matrix: Matrix::Bt2020Ncl,
        ..bt709
    };
    let p3 = ColourTags {
        primaries: Primaries::DisplayP3,
        ..bt709
    };
    let gbr = ColourTags {
        matrix: Matrix::Identity,
        ..bt709
    };
    let copy = |pl: &Planes| Planes {
        format: pl.format,
        size: pl.size,
        planes: pl.planes.clone(),
        strides: pl.strides,
    };
    let odd = pattern(1, 130, 73, 2);
    vec![
        ("10-bit P010", half, copy(p010), bt709),
        ("PQ", half, copy(i420), pq),
        ("HLG", half, copy(i420), hlg),
        ("BT.2020 SDR", half, copy(i420), wide),
        ("Display P3", half, copy(i420), p3),
        ("GBR", half, copy(i420), gbr),
        ("not 2:1 (1/4)", Size::new(32, 18), copy(i420), bt709),
        ("not 2:1 (same size)", Size::new(128, 72), copy(i420), bt709),
        ("not 2:1 (one axis)", Size::new(64, 72), copy(i420), bt709),
        (
            "odd source height",
            Size::new(65, 36),
            Planes::i420(&odd, 0),
            bt709,
        ),
        ("NV12 not 2:1", Size::new(96, 54), Planes::nv12(p), bt709),
    ]
}

#[test]
fn other_shapes_are_refused() {
    let p = pattern(2, 128, 72, 4);
    let (i420, p010) = (Planes::i420(&p, 0), Planes::p010(&p));
    assert!(qualifies(
        &i420.source(ColourTags::BT709),
        Size::new(64, 36)
    ));
    for (name, out, planes, colour) in refused(&p, &i420, &p010) {
        let src = planes.source(colour);
        assert!(!qualifies(&src, out), "{name}");
        assert!(half_nv12_threads(&src, out, 2).is_none(), "{name}");
    }
    let half = Size::new(64, 36);
    let src = SourceFrame {
        format: PixelFormat::I422,
        ..i420.source(ColourTags::BT709)
    };
    assert!(!qualifies(&src, half), "4:2:2");
}

/// A source's rotation, pixel aspect and display size, none of which `scale_nv12` reads (it
/// works in the coded orientation).
fn unread<'a>(src: SourceFrame<'a>) -> [(&'static str, SourceFrame<'a>); 3] {
    [
        (
            "rotation",
            SourceFrame {
                rotation: Rotation::R90,
                ..src
            },
        ),
        (
            "pixel aspect",
            SourceFrame {
                pixel_aspect: Rational::new(4, 3).unwrap(),
                ..src
            },
        ),
        (
            "display size",
            SourceFrame {
                display: Some(Size::new(96, 72)),
                ..src
            },
        ),
    ]
}

#[test]
fn rotation_pixel_aspect_and_display_size_are_accepted() {
    let p = noise(128, 72, 4);
    let planes = Planes::i420(&p, 0);
    let src = planes.source(ColourTags::BT709);
    let half = Size::new(64, 36);
    let plain = half_nv12_threads(&src, half, 2).unwrap();
    for (name, src) in unread(src) {
        assert!(qualifies(&src, half), "{name}");
        assert_eq!(
            half_nv12_threads(&src, half, 2).as_ref(),
            Some(&plain),
            "{name}"
        );
        let want = scale_nv12(&src, half);
        for (plane, (max, m)) in ["y", "uv"].into_iter().zip(compare(&want, &plain)) {
            assert!(
                max <= 1 && passes(&m),
                "{name} {plane}: max |Δ| {max}, {m:?}"
            );
        }
    }
}

#[cfg(not(target_os = "wasi"))]
#[path = "scale_cpu/gpu.rs"]
mod gpu;
