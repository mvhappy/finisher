//! The oracle's comparisons (media spec §13.2): T1 (per-channel, PSNR) and T5 (PSNR and SSIM) of
//! two RGBA8 renders of one plan, and, when one fails, a diff image on disk so the failure can be
//! looked at, not only read.
//!
//! T1 is [`fin_compositor::compare`]'s, the same numbers the built-ins' GPU tests gate on. T5's
//! numbers are the encoded export's (PSNR ≥ 38 dB, SSIM ≥ 0.97); frame count and frame ids are
//! the export's own checks, not an image's. The measures are `fin_media::quality`'s, the ones the
//! export verifies with, so one definition serves both.

use std::path::{Path, PathBuf};

use fin_compositor::compare::{T1, diff_image, passes, t1};
use fin_media::Size;
use fin_media::quality::{psnr_rgb, ssim_luma};

/// T5's PSNR floor in dB.
pub const T5_MIN_PSNR: f64 = 38.0;
/// T5's SSIM floor.
pub const T5_MIN_SSIM: f64 = 0.97;

/// The measures T5 gates on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct T5 {
    /// Over the R, G and B channels; infinite when they are equal.
    pub psnr: f64,
    /// Mean SSIM over the luma; `None` for a frame under 8 pixels either way, which has no SSIM
    /// window and is held to PSNR alone.
    pub ssim: Option<f64>,
}

/// The bytes of an RGBA8 frame of `size`; `None` for an empty or overflowing one.
fn frame_len(size: Size) -> Option<usize> {
    (size.width as usize)
        .checked_mul(size.height as usize)
        .and_then(|n| n.checked_mul(4))
        .filter(|n| *n > 0)
}

/// Compares two RGBA8 images of `size`. Buffers that are not `size` (or not both the same
/// length) are as far apart as images can be: PSNR 0, SSIM 0.
pub fn t5(a: &[u8], b: &[u8], size: Size) -> T5 {
    if frame_len(size).is_none_or(|n| a.len() != n || b.len() != n) {
        return T5 {
            psnr: 0.0,
            ssim: Some(0.0),
        };
    }
    let psnr = psnr_rgb(a, b);
    let ssim = (size.width >= 8 && size.height >= 8).then(|| ssim_luma(a, b, size.width));
    T5 { psnr, ssim }
}

/// Whether `m` is within T5.
pub fn passes_t5(m: &T5) -> bool {
    m.psnr >= T5_MIN_PSNR && m.ssim.is_none_or(|s| s >= T5_MIN_SSIM)
}

/// Where failing comparisons write their diff images: `FIN_ORACLE_DIFF_DIR`, else a folder of the
/// temp directory (CI uploads the former).
pub fn diff_dir() -> PathBuf {
    std::env::var_os("FIN_ORACLE_DIFF_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("fin-oracle-diff"))
}

/// `name` as a file name: anything but ASCII letters, digits, `-` and `_` becomes `_`.
fn file_stem(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Writes the diff of `want` and `got` (each pixel's largest channel difference ×32 in red over a
/// dimmed grey copy of `want`) as `<dir>/<name>-diff.png`; `None` when the two are not the same
/// size, which has no pixel-wise diff.
pub fn write_diff(dir: &Path, name: &str, size: Size, want: &[u8], got: &[u8]) -> Option<PathBuf> {
    let diff = diff_image(want, got);
    if diff.is_empty() || diff.len() != size.width as usize * size.height as usize * 4 {
        return None;
    }
    std::fs::create_dir_all(dir).expect("the diff folder is made");
    let stem = format!("{}-diff", file_stem(name));
    crate::common::write_png(
        dir.to_str().expect("a UTF-8 diff folder"),
        &stem,
        size,
        &diff,
    );
    Some(dir.join(format!("{stem}.png")))
}

/// `Err` unless both buffers are exactly an RGBA8 frame of `size`: two buffers truncated alike
/// would otherwise be equal, and pass.
fn check_len(name: &str, size: Size, want: &[u8], got: &[u8]) -> Result<(), String> {
    match frame_len(size) {
        Some(n) if want.len() == n && got.len() == n => Ok(()),
        expected => Err(format!(
            "{name}: buffers of {} and {} bytes are not a {}×{} RGBA8 frame ({}); no diff image",
            want.len(),
            got.len(),
            size.width,
            size.height,
            expected.map_or("empty".to_string(), |n| format!("{n} bytes"))
        )),
    }
}

/// `want` (the oracle's render) against `got` at T1. `Err` names the measures and the diff image.
pub fn check_t1(dir: &Path, name: &str, size: Size, want: &[u8], got: &[u8]) -> Result<T1, String> {
    check_len(name, size, want, got)?;
    let m = t1(want, got);
    if passes(&m) {
        return Ok(m);
    }
    Err(format!(
        "{name}: outside T1 (PSNR {:.2} dB, max |Δ| {}/255, {:.4} of pixels over 2/255); {}",
        m.psnr,
        m.max_abs,
        m.over_2,
        diff_note(write_diff(dir, name, size, want, got))
    ))
}

/// `want` (the oracle's render) against `got` at T5. `Err` names the measures and the diff image.
pub fn check_t5(dir: &Path, name: &str, size: Size, want: &[u8], got: &[u8]) -> Result<T5, String> {
    check_len(name, size, want, got)?;
    let m = t5(want, got, size);
    if passes_t5(&m) {
        return Ok(m);
    }
    Err(format!(
        "{name}: outside T5 (PSNR {:.2} dB, floor {T5_MIN_PSNR}; SSIM {}, floor {T5_MIN_SSIM}); {}",
        m.psnr,
        m.ssim
            .map_or("not measured".to_string(), |s| format!("{s:.4}")),
        diff_note(write_diff(dir, name, size, want, got))
    ))
}

fn diff_note(path: Option<PathBuf>) -> String {
    match path {
        Some(p) => format!("diff image {}", p.display()),
        None => "no diff image (the sizes differ)".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(size: Size, rgb: u8) -> Vec<u8> {
        [rgb, rgb, rgb, 255].repeat(size.width as usize * size.height as usize)
    }

    #[test]
    fn truncated_buffers_fail_both_tiers_even_when_equal() {
        let dir = std::env::temp_dir().join(format!("fin-oracle-len-{}", std::process::id()));
        let size = Size::new(64, 64);
        for buf in [&[][..], &[7u8; 4][..]] {
            let e = check_t1(&dir, "short", size, buf, buf).expect_err("not a 64×64 frame");
            assert!(e.contains("not a 64×64 RGBA8 frame"), "{e}");
            let e = check_t5(&dir, "short", size, buf, buf).expect_err("not a 64×64 frame");
            assert!(e.contains("not a 64×64 RGBA8 frame"), "{e}");
        }
        // An empty frame size has no frame to score either.
        let zero = Size::new(0, 8);
        assert!(check_t1(&dir, "zero", zero, &[], &[]).is_err());
        assert!(check_t5(&dir, "zero", zero, &[], &[]).is_err());
        assert!(!dir.exists(), "no diff image for a wrong length");
    }

    #[test]
    fn small_frames_are_held_to_psnr_alone() {
        struct Guard(PathBuf);
        impl Drop for Guard {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let guard =
            Guard(std::env::temp_dir().join(format!("fin-oracle-small-{}", std::process::id())));
        let size = Size::new(4, 4);
        // RGB 100 against 101: 48.13 dB, over T5's 38 dB; there is no SSIM window to fail.
        let m = check_t5(
            &guard.0,
            "off-by-one",
            size,
            &flat(size, 100),
            &flat(size, 101),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(m.ssim, None);
        assert!((m.psnr - 48.13).abs() < 0.01, "{m:?}");
        // Black against white fails, and says where the diff is.
        let e = check_t5(
            &guard.0,
            "black-white",
            size,
            &flat(size, 0),
            &flat(size, 255),
        )
        .expect_err("black against white is outside T5");
        assert!(
            e.contains("outside T5") && e.contains("black-white-diff.png"),
            "{e}"
        );
        assert!(guard.0.join("black-white-diff.png").is_file(), "{e}");
    }
}
