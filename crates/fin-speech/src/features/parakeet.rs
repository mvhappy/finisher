//! Parakeet-TDT 0.6B v2's front end (Decision 7: English).
//!
//! **The model's own config** (CC-BY-4.0): `model_config.yaml` inside
//! `parakeet-tdt-0.6b-v2.nemo` of `nvidia/parakeet-tdt-0.6b-v2` at commit
//! `ae9ad07059c7c739ffaf932226a8fe64ae2620b0` (the file's SHA-256
//! `43d879d29bf1c56a029074d08eb245e7cbd83a3c0f7798004eb2de2a38885c11`), `preprocessor:` —
//! `AudioToMelSpectrogramPreprocessor`, `sample_rate: 16000`, `normalize: per_feature`,
//! `window_size: 0.025` (400 samples), `window_stride: 0.01` (160), `window: hann`,
//! **`features: 128`** (the encoder's `feat_in: 128`; plan Decision 6 said 80), `n_fft: 512`,
//! `log: true`, `frame_splicing: 1`, `dither: 1.0e-05`, `pad_to: 0`, `pad_value: 0.0`.
//!
//! **NeMo's defaults for the keys the config leaves out** (Apache-2.0):
//! `nemo/collections/asr/modules/audio_preprocessing.py` and
//! `nemo/collections/asr/parts/preprocessing/features.py` at tag `v2.3.0`
//! (`2b03b748bb7d28e4e382df3d085078c6146d174e`, the release the model shipped with) —
//! `preemph=0.97`, `lowfreq=0`, `highfreq=None` (sr/2), `log_zero_guard_type="add"`,
//! `log_zero_guard_value=2**-24`, `mag_power=2.0`, `mel_norm="slaney"`, `exact_pad=False`;
//! `torch.hann_window(400, periodic=False)`; `torch.stft(n_fft=512, hop=160, win_length=400,
//! center=True)` (torch's default `reflect` padding; the 400-sample window sits in the middle of
//! the 512-point frame, which changes no power); `get_seq_len` = `len // 160 + 1` valid frames;
//! `CONSTANT = 1e-5` added to the per-feature std, which is the unbiased (`n − 1`) one.
//!
//! **Deterministic choices:** dither is training-only in NeMo (`if self.training and
//! self.dither > 0`) and is 0 here; a one-frame input's std (NaN in v2.3.0) is taken as 0, as
//! NeMo ≥ v2.5 does. NeMo ≥ v2.5.0 also switched the STFT to zero padding and `len // 160`
//! valid frames; this module keeps v2.3.0's behaviour (only the two edge frames differ).

use super::dft::RealDft;
use super::mel::MelBank;
use super::{LogMel, hann_symmetric, mel_energies};

/// Input sample rate (Hz).
pub const SAMPLE_RATE: u32 = 16_000;
/// DFT length.
pub const N_FFT: usize = 512;
/// Window length (`window_size: 0.025` s).
pub const WIN_LENGTH: usize = 400;
/// Hop between frames (`window_stride: 0.01` s).
pub const HOP_LENGTH: usize = 160;
/// Mel bins (`features: 128`).
pub const N_MELS: usize = 128;
/// Pre-emphasis coefficient (NeMo default `preemph`).
pub const PREEMPH: f64 = 0.97;
/// Added before the natural log (NeMo default `log_zero_guard_value`, `2⁻²⁴`).
pub const LOG_GUARD: f64 = 1.0 / 16_777_216.0;
/// Added to each feature's std (NeMo `CONSTANT`).
pub const NORM_EPS: f64 = 1e-5;
/// Dither amplitude: 0 (NeMo applies its `1e-5` only in training).
pub const DITHER: f64 = 0.0;

/// Frames for `n` samples: the centred STFT's `n / 160 + 1`, none for empty input.
#[must_use]
pub fn frames(n: usize) -> usize {
    if n == 0 { 0 } else { n / HOP_LENGTH + 1 }
}

/// `y[0] = x[0]`, `y[n] = x[n] − 0.97·x[n − 1]`.
#[must_use]
pub fn preemphasis(x: &[f32]) -> Vec<f64> {
    let mut prev = 0.0f64;
    x.iter()
        .enumerate()
        .map(|(i, s)| {
            let s = f64::from(*s);
            let y = if i == 0 { s } else { s - PREEMPH * prev };
            prev = s;
            y
        })
        .collect()
}

/// The front end with its tables (build once, reuse per chunk).
#[derive(Debug, Clone)]
pub struct FrontEnd {
    dft: RealDft,
    bank: MelBank,
    window: Vec<f64>,
}

impl Default for FrontEnd {
    fn default() -> Self {
        Self::new()
    }
}

impl FrontEnd {
    /// Builds the DFT tables, the window and the filterbank (128 Slaney mels, 0–8 kHz, 512-point).
    #[must_use]
    pub fn new() -> Self {
        Self {
            dft: RealDft::new(N_FFT),
            bank: MelBank::slaney(
                f64::from(SAMPLE_RATE),
                N_FFT,
                N_MELS,
                0.0,
                f64::from(SAMPLE_RATE) / 2.0,
            ),
            window: hann_symmetric(WIN_LENGTH),
        }
    }

    /// The model input: `128 × frames(len)`, each mel row normalised to mean 0 and unbiased
    /// std 1 (plus `1e-5`) over the input's frames.
    #[must_use]
    pub fn log_mel(&self, samples: &[f32]) -> LogMel {
        let n_frames = frames(samples.len());
        let mut v = self.ln_mel(samples, n_frames);
        normalise_per_feature(&mut v, n_frames);
        LogMel::from_frame_major(N_MELS, n_frames, &v)
    }

    /// The same before normalisation: `ln(mel + 2⁻²⁴)` (for inspection and tests).
    #[must_use]
    pub fn log_mel_unnormalised(&self, samples: &[f32]) -> LogMel {
        let n_frames = frames(samples.len());
        let v = self.ln_mel(samples, n_frames);
        LogMel::from_frame_major(N_MELS, n_frames, &v)
    }

    fn ln_mel(&self, samples: &[f32], n_frames: usize) -> Vec<f64> {
        if n_frames == 0 {
            return Vec::new();
        }
        let x = preemphasis(samples);
        let mut v = mel_energies(
            &x,
            n_frames,
            HOP_LENGTH,
            &self.window,
            &self.dft,
            &self.bank,
        );
        for e in &mut v {
            *e = libm::log(*e + LOG_GUARD);
        }
        v
    }
}

/// Per mel row over frame-major `v`: `(x − mean) / (std + 1e-5)`, the std unbiased; sums in
/// frame order. A single frame has std 0.
fn normalise_per_feature(v: &mut [f64], n_frames: usize) {
    if n_frames == 0 {
        return;
    }
    let n = super::idx(n_frames);
    for m in 0..N_MELS {
        let mut sum = 0.0f64;
        for t in 0..n_frames {
            sum += v[t * N_MELS + m];
        }
        let mean = sum / n;
        let std = if n_frames > 1 {
            let mut sq = 0.0f64;
            for t in 0..n_frames {
                let d = v[t * N_MELS + m] - mean;
                sq += d * d;
            }
            (sq / (n - 1.0)).sqrt()
        } else {
            0.0
        };
        let denom = std + NORM_EPS;
        for t in 0..n_frames {
            let x = &mut v[t * N_MELS + m];
            *x = (*x - mean) / denom;
        }
    }
}
