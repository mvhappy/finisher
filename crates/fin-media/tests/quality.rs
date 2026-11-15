//! `fin_media::quality` (6E plan Task 1): the PSNR and SSIM the worker's export verification and
//! the T5 tests share, moved from `fin-workers`' test support with the same values.

use fin_media::Size;
use fin_media::quality::{psnr_nv12, psnr_rgb, ssim_luma};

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
