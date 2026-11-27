//! A0 cases of the front ends (plan 8C Task 6): generated signals through whisper's and
//! Parakeet's log-mel, hashed as `LogMel::to_le_bytes`.

use fin_speech::features::{parakeet, whisper};

const SR: f64 = 16_000.0;

/// An exponential sine sweep 50 Hz → 7.5 kHz over 8 s in four amplitude steps (0.9, 0.3, 0.05,
/// 0.005), then 2 s of silence; through whisper's 30 s chunk (`128 × 3000`, so the zero padding
/// and the max − 8 clamp are both covered).
pub fn a0_whisper_mel_tone_sweep() -> Vec<u8> {
    let (f0, f1, secs) = (50.0f64, 7_500.0f64, 8.0f64);
    let k = libm::log(f1 / f0);
    let n_sweep = (secs * SR) as usize;
    let mut x = Vec::with_capacity(n_sweep + 32_000);
    for n in 0..n_sweep {
        let t = n as f64 / SR;
        // Phase of an exponential sweep: 2π·f0·T/k·(e^{k t / T} − 1).
        let phase = core::f64::consts::TAU * f0 * secs / k * (libm::exp(k * t / secs) - 1.0);
        let amp = [0.9, 0.3, 0.05, 0.005][(n * 4) / n_sweep];
        x.push((amp * libm::sin(phase)) as f32);
    }
    x.resize(n_sweep + 32_000, 0.0);
    whisper::FrontEnd::new().log_mel_chunk(&x).to_le_bytes()
}

/// A speech-like signal: a glottal pulse train (f0 gliding 110 → 190 Hz) shaped by two moving
/// formant-like resonances, under a 4 Hz syllable envelope, with LCG-noise "fricatives" between
/// syllables; 4 s through Parakeet's normalised log-mel (`128 × 401`).
pub fn a0_parakeet_mel_speechlike() -> Vec<u8> {
    let n_total = 64_000usize;
    let mut state = 0x0a0_5eed_u64;
    let mut noise = move || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((state >> 11) as f64 / (1u64 << 53) as f64) * 2.0 - 1.0
    };
    let mut x = Vec::with_capacity(n_total);
    let mut phase = 0.0f64;
    for n in 0..n_total {
        let t = n as f64 / SR;
        let f0 = 110.0 + 80.0 * t / 4.0;
        phase += core::f64::consts::TAU * f0 / SR;
        // Harmonics 1..=24 below 8 kHz, weighted by two formant bumps.
        let (fa, fb) = (
            500.0 + 300.0 * libm::sin(t * 3.1),
            1_500.0 + 700.0 * libm::cos(t * 2.3),
        );
        let mut voiced = 0.0f64;
        for h in 1..=24u32 {
            let fh = f0 * f64::from(h);
            if fh >= 7_800.0 {
                break;
            }
            let ga = 1.0 / (1.0 + ((fh - fa) / 150.0) * ((fh - fa) / 150.0));
            let gb = 0.6 / (1.0 + ((fh - fb) / 250.0) * ((fh - fb) / 250.0));
            voiced += (ga + gb + 0.02) * libm::sin(phase * f64::from(h));
        }
        let env = libm::sin(core::f64::consts::PI * 4.0 * t);
        let (v, f) = if env > 0.0 {
            (env * 0.12, 0.0)
        } else {
            (0.0, -env * 0.03)
        };
        x.push((v * voiced + f * noise()) as f32);
    }
    parakeet::FrontEnd::new().log_mel(&x).to_le_bytes()
}

/// The boundary features' mel rows (plan 8C Task 12): the sweep of
/// [`a0_whisper_mel_tone_sweep`] without the 30 s padding, through `log_mel_rows` (whisper's
/// log10 mel power before the clamp, frame-major), as little-endian `f32`.
pub fn a0_whisper_boundary_rows() -> Vec<u8> {
    let (f0, f1, secs) = (50.0f64, 7_500.0f64, 4.0f64);
    let k = libm::log(f1 / f0);
    let n = (secs * SR) as usize;
    let mut x: Vec<f32> = (0..n)
        .map(|i| {
            let t = i as f64 / SR;
            let phase = core::f64::consts::TAU * f0 * secs / k * (libm::exp(k * t / secs) - 1.0);
            (0.4 * libm::sin(phase)) as f32
        })
        .collect();
    x.resize(n + 8_000, 0.0);
    whisper::FrontEnd::new()
        .log_mel_rows(&x)
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect()
}
