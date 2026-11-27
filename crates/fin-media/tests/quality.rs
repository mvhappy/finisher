//! `fin_media::quality` (6E plan Task 1): the PSNR and SSIM the worker's export verification and
//! the T5 tests share, moved from `fin-workers`' test support with the same values.

use fin_media::Size;
use fin_media::quality::{premultiply_rgba8, psnr_nv12, psnr_rgb, psnr_rgba8, ssim_luma};

/// A fixed 16 × 16 RGBA8 pair (alpha differs too, and is ignored).
fn pair() -> (Vec<u8>, Vec<u8>) {
    let a: Vec<u8> = (0..16 * 16 * 4u32)
        .map(|i| ((i * 37 + i / 64 * 11) % 256) as u8)
        .collect();
    let b: Vec<u8> = a
        .iter()
        .enumerate()
        .map(|(i, &v)| v.wrapping_add((i % 7) as u8))
        .collect();
    (a, b)
}

#[test]
fn psnr_equal_is_infinite() {
    let (a, _) = pair();
    assert_eq!(psnr_rgb(&a, &a), f64::INFINITY);
    assert_eq!(ssim_luma(&a, &a, 16), 1.0);
    let y = [16u8, 40, 200, 235];
    let uv = [128u8, 90];
    let size = Size {
        width: 2,
        height: 2,
    };
    assert_eq!(psnr_nv12(size, &y, &uv, &y, &uv), f64::INFINITY);
}

/// The values `crates/fin-workers/tests/media_support/mod.rs`' `psnr_rgb` and `ssim_luma` gave on
/// this pair before the move, bit for bit.
#[test]
fn ssim_matches_the_test_support() {
    let (a, b) = pair();
    assert_eq!(
        psnr_rgb(&a, &b).to_bits(),
        0x4033_5edb_eacf_97fa,
        "{}",
        psnr_rgb(&a, &b)
    );
    let s = ssim_luma(&a, &b, 16);
    assert_eq!(s.to_bits(), 0x3fec_a4b3_35aa_0af7, "{s}");
}

/// Every sample of both planes counts once: a 2 × 2 frame with one luma sample off by 4 and one
/// chroma sample off by 2 has MSE (16 + 4) / 6, so 10 · log10(255² · 6 / 20) dB.
#[test]
fn psnr_nv12_hand_computed() {
    let size = Size {
        width: 2,
        height: 2,
    };
    let db = psnr_nv12(
        size,
        &[16, 16, 16, 16],
        &[128, 128],
        &[16, 16, 16, 20],
        &[128, 126],
    );
    assert!((db - 42.902_016_155_875_73).abs() < 1e-12, "{db}");
    // Odd sizes: the chroma plane holds ⌈w/2⌉ × ⌈h/2⌉ pairs.
    let odd = Size {
        width: 3,
        height: 1,
    };
    let db = psnr_nv12(odd, &[0, 0, 0], &[0, 0, 0, 0], &[0, 0, 10], &[0, 0, 0, 0]);
    assert!(
        (db - 10.0 * (255.0f64 * 255.0 * 7.0 / 100.0).log10()).abs() < 1e-12,
        "{db}"
    );
}

#[test]
#[should_panic(expected = "plane")]
fn psnr_nv12_refuses_wrong_plane_sizes() {
    let size = Size {
        width: 2,
        height: 2,
    };
    psnr_nv12(size, &[0; 4], &[0; 4], &[0; 4], &[0; 4]);
}

/// T2's PSNR (6F Decision 20 (2)) counts all four channels: two 2 × 1 RGBA8 pictures with one
/// colour sample off by 6 and the alpha of the other pixel off by 2 have MSE (36 + 4) / 8, so
/// 10 · log10(255² · 8 / 40) dB; equal pictures are infinite.
#[test]
fn psnr_rgba8_hand_computed() {
    let a = [10u8, 20, 30, 255, 0, 0, 0, 128];
    let b = [16u8, 20, 30, 255, 0, 0, 0, 130];
    let db = psnr_rgba8(&a, &b);
    let want = 10.0 * (255.0f64 * 255.0 * 8.0 / 40.0).log10();
    assert!((db - want).abs() < 1e-12, "{db} vs {want}");
    assert_eq!(psnr_rgba8(&a, &a), f64::INFINITY);
    // Alpha alone counts: only the alpha differs here, which `psnr_rgb` would call equal.
    let c = [10u8, 20, 30, 254, 0, 0, 0, 128];
    assert_eq!(psnr_rgb(&a, &c), f64::INFINITY);
    let one = 10.0 * (255.0f64 * 255.0 * 8.0).log10();
    assert!((psnr_rgba8(&a, &c) - one).abs() < 1e-12);
}

/// One rounding, `round(c · a / 255)` (no ties: 255 is odd), alpha kept; the browser's straight
/// buffer and a straight native answer go through this one function (6F Decision 20 (2)).
#[test]
fn premultiply_rounding_defined() {
    let mut px = [
        255u8, 128, 0, 255, // opaque: unchanged
        255, 128, 1,
        128, // 255·128/255 = 128; 128·128/255 = 64.25 → 64; 1·128/255 → 1 (0.502)
        200, 100, 3, 1, // 200/255 → 1 (0.784); 100/255 → 0 (0.392); 3/255 → 0
        77, 200, 9, 0, // transparent: colour to 0
        51, 153, 255, 3, // 51·3/255 = 0.6 → 1; 153·3/255 = 1.8 → 2; 255·3/255 = 3
    ];
    premultiply_rgba8(&mut px);
    assert_eq!(
        px,
        [
            255, 128, 0, 255, 128, 64, 1, 128, 1, 0, 0, 1, 0, 0, 0, 0, 1, 2, 3, 3
        ]
    );
    // Exhaustively the nearest integer of c · a / 255.
    for a in 0..=255u32 {
        for c in 0..=255u32 {
            let mut p = [c as u8, 0, 0, a as u8];
            premultiply_rgba8(&mut p);
            let exact = f64::from(c * a) / 255.0;
            assert!(
                (f64::from(p[0]) - exact).abs() < 0.5,
                "c {c} a {a}: {}",
                p[0]
            );
            assert_eq!(p[3], a as u8);
        }
    }
}
