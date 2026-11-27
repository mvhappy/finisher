//! whisper large-v3-turbo's front end (Decision 7: uk, de, es, fr and pt-BR).
//!
//! **Source** (MIT, "Copyright (c) 2022 OpenAI"): `whisper/audio.py` of `openai/whisper` at
//! commit `86098128c0b4f24f0e2aa2994de830614b474227` — `SAMPLE_RATE = 16000`, `N_FFT = 400`,
//! `HOP_LENGTH = 160`, `CHUNK_LENGTH = 30`, `N_SAMPLES = 480000`, `N_FRAMES = 3000`;
//! `log_mel_spectrogram`: `torch.stft(audio, N_FFT, HOP_LENGTH, window=torch.hann_window(N_FFT))`
//! (centred, `reflect` padding, periodic Hann), the last frame dropped (`stft[..., :-1]`),
//! power `|X|²`, the 128-bin Slaney bank (`mel_filters.npz` `mel_128`), `log10(max(x,
//! 1e-10))`, `max(x, max − 8)`, `(x + 4) / 4`; `pad_or_trim` pads or cuts the audio to 30 s
//! first. Hugging Face's `WhisperFeatureExtractor` (Apache-2.0) does the same per chunk; this
//! module follows it: the clamp's maximum is over one chunk.
//!
//! **The model's 128 bins:** `num_mel_bins: 128` in `config.json` of
//! `openai/whisper-large-v3-turbo` at `41f01f3fe87f28c78e2fbf8b568835947dd65ed9`, whose
//! `preprocessor_config.json` repeats `feature_size: 128`, `n_fft: 400`, `hop_length: 160`,
//! `n_samples: 480000`, `nb_max_frames: 3000`.

use super::dft::RealDft;
use super::mel::MelBank;
use super::{LogMel, hann_periodic, mel_energies};

/// Input sample rate (Hz).
pub const SAMPLE_RATE: u32 = 16_000;
/// DFT length and window length.
pub const N_FFT: usize = 400;
/// Hop between frames (10 ms).
pub const HOP_LENGTH: usize = 160;
/// Mel bins of large-v3 and large-v3-turbo.
pub const N_MELS: usize = 128;
/// Samples in a 30 s chunk.
pub const N_SAMPLES: usize = 480_000;
/// Frames in a 30 s chunk.
pub const N_FRAMES: usize = 3_000;
/// The floor under the mel energies before `log10`.
pub const LOG_FLOOR: f64 = 1e-10;
/// The dynamic range kept below the maximum, in log10 units (80 dB).
pub const DYNAMIC_RANGE: f64 = 8.0;

/// Frames for `n` samples: the centred STFT's `n / hop + 1` minus the dropped last frame.
#[must_use]
pub fn frames(n: usize) -> usize {
    n / HOP_LENGTH
}

/// The 128-bin Slaney bank over 0–8 kHz for a 400-point DFT.
#[must_use]
pub fn filterbank() -> MelBank {
    MelBank::slaney(
        f64::from(SAMPLE_RATE),
        N_FFT,
        N_MELS,
        0.0,
        f64::from(SAMPLE_RATE) / 2.0,
    )
}

/// `x = max(x, max − 8)`, then `x = (x + 4) / 4`, over `log10` values; the maximum is taken in
/// index order (a fixed order; `max` is exact anyway). Empty input is left alone.
pub fn clamp_and_scale(values: &mut [f64]) {
    let Some(max) = values.iter().copied().reduce(f64::max) else {
        return;
    };
    let floor = max - DYNAMIC_RANGE;
    for v in values {
        *v = (v.max(floor) + 4.0) / 4.0;
    }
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
    /// Builds the DFT tables, the window and the filterbank.
    #[must_use]
    pub fn new() -> Self {
        Self {
            dft: RealDft::new(N_FFT),
            bank: filterbank(),
            window: hann_periodic(N_FFT),
        }
    }

    /// The model input for one chunk: the samples padded with zeros or cut to 30 s
    /// (`pad_or_trim`), then [`Self::log_mel`]: always `128 × 3000`.
    #[must_use]
    pub fn log_mel_chunk(&self, samples: &[f32]) -> LogMel {
        let mut x: Vec<f64> = samples
            .iter()
            .take(N_SAMPLES)
            .map(|s| f64::from(*s))
            .collect();
        x.resize(N_SAMPLES, 0.0);
        self.log_mel_f64(&x)
    }

    /// The log-mel of `samples` as given (16 kHz mono), `128 × (len / 160)`, the clamp's maximum
    /// over all of it (`log_mel_spectrogram` with no padding).
    #[must_use]
    pub fn log_mel(&self, samples: &[f32]) -> LogMel {
        let x: Vec<f64> = samples.iter().map(|s| f64::from(*s)).collect();
        self.log_mel_f64(&x)
    }

    /// The boundary features' mel rows (`boundary::features::MelFrames`): `log10(max(power,
    /// 1e-10))` of `samples` as given, **before** the per-window clamp and scaling, frame-major
    /// (row `t` holds its [`N_MELS`] values; one row per 10 ms hop), each rounded to `f32` once.
    #[must_use]
    pub fn log_mel_rows(&self, samples: &[f32]) -> Vec<f32> {
        let x: Vec<f64> = samples.iter().map(|s| f64::from(*s)).collect();
        let n_frames = frames(x.len());
        if n_frames == 0 {
            return Vec::new();
        }
        let v = mel_energies(
            &x,
            n_frames,
            HOP_LENGTH,
            &self.window,
            &self.dft,
            &self.bank,
        );
        v.into_iter()
            .map(|e| libm::log10(e.max(LOG_FLOOR)) as f32)
            .collect()
    }

    fn log_mel_f64(&self, x: &[f64]) -> LogMel {
        let n_frames = frames(x.len());
        if n_frames == 0 {
            return LogMel {
                n_mels: N_MELS,
                n_frames: 0,
                data: Vec::new(),
            };
        }
        let mut v = mel_energies(x, n_frames, HOP_LENGTH, &self.window, &self.dft, &self.bank);
        for e in &mut v {
            *e = libm::log10(e.max(LOG_FLOOR));
        }
        clamp_and_scale(&mut v);
        LogMel::from_frame_major(N_MELS, n_frames, &v)
    }
}
