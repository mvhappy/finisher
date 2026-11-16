//! Flash/beep sync pairs (spec §13.3; 6E plan Task 17): a white frame and a 1 kHz beep that
//! start at the same exact time, and the detectors that find them again in a decoded export,
//! so the A/V start offset is measured on what a player shows and plays.
//!
//! - **The flash** is a whole frame of BT.709 limited-range white (Y 235, neutral chroma); every
//!   other frame of a sync clip is black (Y 16). [`flash_frames`] finds the frames whose mean
//!   luma is above the midpoint.
//! - **The beep** is a 1 kHz cosine burst: its first sample is the burst's full amplitude, so
//!   its onset is one sample, not a ramp a detector has to guess the start of. [`beep_onsets`]
//!   finds each burst's first sample at or above half the signal's peak; a lossy codec smears
//!   an onset by a few samples at most, far below the 1 ms (48 samples) the A/V check allows.
//!
//! Integer and `libm` arithmetic only: the same arguments give the same samples everywhere.

use super::Yuv420;

/// The beep's frequency.
pub const BEEP_HZ: f64 = 1000.0;
/// A flash frame's luma (BT.709 limited-range white).
pub const FLASH_Y: u8 = 235;
/// Every other frame's luma (BT.709 limited-range black).
pub const DARK_Y: u8 = 16;

/// A whole `width × height` frame of a sync clip: white when `flash`, else black.
pub fn sync_picture(width: u32, height: u32, flash: bool) -> Yuv420 {
    let (w, h) = (width as usize, height as usize);
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    Yuv420 {
        width,
        height,
        y: vec![if flash { FLASH_Y } else { DARK_Y }; w * h],
        u: vec![128; cw * ch],
        v: vec![128; cw * ch],
    }
}

/// Adds a [`BEEP_HZ`] cosine burst of `len` frames at amplitude `amp` to every channel of the
/// interleaved `pcm` (`channels` a frame), its first frame at `at`. Frames past the end of
/// `pcm` are dropped.
pub fn beep(pcm: &mut [f32], channels: usize, at: usize, len: usize, rate: u32, amp: f32) {
    let frames = pcm.len() / channels;
    for i in 0..len.min(frames.saturating_sub(at)) {
        let phase = core::f64::consts::TAU * BEEP_HZ * i as f64 / f64::from(rate);
        let v = amp * libm::cos(phase) as f32;
        for c in 0..channels {
            pcm[(at + i) * channels + c] += v;
        }
    }
}

/// The mean of a luma plane.
pub fn mean_luma(y: &[u8]) -> f64 {
    if y.is_empty() {
        return 0.0;
    }
    y.iter().map(|v| u64::from(*v)).sum::<u64>() as f64 / y.len() as f64
}

/// The indices of the flash frames among per-frame mean lumas: those above the midpoint of
/// black and white.
pub fn flash_frames(means: &[f64]) -> Vec<usize> {
    let mid = (f64::from(FLASH_Y) + f64::from(DARK_Y)) / 2.0;
    (0..means.len()).filter(|&i| means[i] > mid).collect()
}

/// The first sample of each beep in `x` (one channel): a sample at or above half of `x`'s peak
/// magnitude with none in the `gap` samples before it. Empty for silence.
pub fn beep_onsets(x: &[f32], gap: usize) -> Vec<usize> {
    let peak = x.iter().fold(0f32, |m, v| m.max(v.abs()));
    if peak == 0.0 {
        return Vec::new();
    }
    let threshold = peak / 2.0;
    let mut onsets = Vec::new();
    let mut last: Option<usize> = None;
    for (i, v) in x.iter().enumerate() {
        if v.abs() < threshold {
            continue;
        }
        if last.is_none_or(|l| i - l > gap) {
            onsets.push(i);
        }
        last = Some(i);
    }
    onsets
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_beep_starts_at_full_amplitude_and_is_found_there() {
        let rate = 48_000;
        let mut pcm = vec![0f32; 2 * 2 * rate as usize];
        beep(&mut pcm, 2, 4_801, 4_800, rate, 0.25);
        beep(&mut pcm, 2, 52_000, 4_800, rate, 0.25);
        assert_eq!(pcm[2 * 4_801], 0.25);
        assert_eq!(pcm[2 * 4_800], 0.0);
        let left: Vec<f32> = pcm.iter().step_by(2).copied().collect();
        assert_eq!(beep_onsets(&left, 2_400), [4_801, 52_000]);
        assert!(beep_onsets(&[0.0; 16], 4).is_empty());
    }

    #[test]
    fn flashes_are_found_by_mean_luma() {
        let lit = sync_picture(64, 36, true);
        let dark = sync_picture(64, 36, false);
        assert_eq!(mean_luma(&lit.y), 235.0);
        assert_eq!(mean_luma(&dark.y), 16.0);
        assert_eq!(flash_frames(&[16.0, 230.0, 17.0, 126.0, 125.0]), [1, 3]);
    }
}
