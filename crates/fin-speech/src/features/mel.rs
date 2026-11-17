//! Slaney mel filterbanks, generated in code (Decision 6).
//!
//! The formulas are librosa's (ISC; `librosa.filters.mel` with `htk=False, norm="slaney"`,
//! and `hz_to_mel`/`mel_to_hz`/`mel_frequencies`/`fft_frequencies`, librosa 0.10–0.11), which
//! is what both upstream front ends call: whisper's `mel_filters.npz` was saved from
//! `librosa.filters.mel(sr=16000, n_fft=400, n_mels=…)` (`whisper/audio.py`) and NeMo's
//! `FilterbankFeatures` builds its bank with `librosa.filters.mel(…, norm="slaney")`. The
//! arithmetic is reproduced in the same order in `f64` (librosa rounds the stored bank to
//! `f32`; ours stays `f64`). `tests/features.rs` checks the result against the npz's numbers.

use super::idx;

/// Hz per mel below 1 kHz on the Slaney scale (`f_sp = 200 / 3`).
const F_SP: f64 = 200.0 / 3.0;
/// Where the Slaney scale turns logarithmic.
const MIN_LOG_HZ: f64 = 1_000.0;

/// The Slaney scale's mel at `MIN_LOG_HZ` (15).
fn min_log_mel() -> f64 {
    MIN_LOG_HZ / F_SP
}

/// `ln(6.4) / 27`: 27 mels per factor 6.4 above 1 kHz.
fn log_step() -> f64 {
    libm::log(6.4) / 27.0
}

/// Hz to mels on the Slaney scale (librosa `hz_to_mel(f, htk=False)`).
#[must_use]
pub fn hz_to_mel(hz: f64) -> f64 {
    if hz >= MIN_LOG_HZ {
        min_log_mel() + libm::log(hz / MIN_LOG_HZ) / log_step()
    } else {
        hz / F_SP
    }
}

/// Mels to Hz on the Slaney scale (librosa `mel_to_hz(m, htk=False)`).
#[must_use]
pub fn mel_to_hz(mel: f64) -> f64 {
    if mel >= min_log_mel() {
        MIN_LOG_HZ * libm::exp(log_step() * (mel - min_log_mel()))
    } else {
        F_SP * mel
    }
}

/// A mel filterbank: per mel row, its first non-zero FFT bin and the weights from there.
#[derive(Debug, Clone, PartialEq)]
pub struct MelBank {
    n_bins: usize,
    rows: Vec<(usize, Vec<f64>)>,
}

impl MelBank {
    /// The Slaney-normalised triangular bank over `n_fft / 2 + 1` bins of an `n_fft`-point DFT
    /// at `sample_rate`, with `n_mels` filters from `fmin` to `fmax` Hz.
    #[must_use]
    pub fn slaney(sample_rate: f64, n_fft: usize, n_mels: usize, fmin: f64, fmax: f64) -> Self {
        let n_bins = n_fft / 2 + 1;
        // fft_frequencies: np.fft.rfftfreq(n_fft, d=1/sr) = k · (1 / (n_fft · (1 / sr))).
        let val = 1.0 / (idx(n_fft) * (1.0 / sample_rate));
        let fft_hz: Vec<f64> = (0..n_bins).map(|k| idx(k) * val).collect();
        // mel_frequencies(n_mels + 2): np.linspace over the mel range, then back to Hz.
        let (lo, hi) = (hz_to_mel(fmin), hz_to_mel(fmax));
        let points = n_mels + 2;
        let step = (hi - lo) / idx(points - 1);
        let mel_hz: Vec<f64> = (0..points)
            .map(|i| {
                if i + 1 == points {
                    hi
                } else {
                    idx(i) * step + lo
                }
            })
            .map(mel_to_hz)
            .collect();
        let rows = (0..n_mels)
            .map(|i| {
                let (d0, d1) = (mel_hz[i + 1] - mel_hz[i], mel_hz[i + 2] - mel_hz[i + 1]);
                let enorm = 2.0 / (mel_hz[i + 2] - mel_hz[i]);
                let weights: Vec<f64> = fft_hz
                    .iter()
                    .map(|&f| {
                        let lower = -(mel_hz[i] - f) / d0;
                        let upper = (mel_hz[i + 2] - f) / d1;
                        lower.min(upper).max(0.0) * enorm
                    })
                    .collect();
                let first = weights.iter().position(|w| *w > 0.0).unwrap_or(0);
                let last = weights
                    .iter()
                    .rposition(|w| *w > 0.0)
                    .map_or(first, |l| l + 1);
                (first, weights[first..last].to_vec())
            })
            .collect();
        Self { n_bins, rows }
    }

    /// The number of filters.
    #[must_use]
    pub fn n_mels(&self) -> usize {
        self.rows.len()
    }

    /// The number of FFT bins each filter spans (`n_fft / 2 + 1`).
    #[must_use]
    pub fn n_bins(&self) -> usize {
        self.n_bins
    }

    /// The weight of FFT bin `bin` in filter `mel` (0 outside its support).
    #[must_use]
    pub fn weight(&self, mel: usize, bin: usize) -> f64 {
        let (first, w) = &self.rows[mel];
        bin.checked_sub(*first)
            .and_then(|j| w.get(j))
            .copied()
            .unwrap_or(0.0)
    }

    /// `out[m] = Σ_k weight(m, k) · power[k]`, `k` ascending over each filter's support.
    pub(crate) fn apply(&self, power: &[f64], out: &mut [f64]) {
        for ((first, w), o) in self.rows.iter().zip(out.iter_mut()) {
            let mut acc = 0.0f64;
            for (j, wk) in w.iter().enumerate() {
                acc += wk * power[first + j];
            }
            *o = acc;
        }
    }
}
