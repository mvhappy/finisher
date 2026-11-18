//! Log-mel front ends (plan 8C Task 6, Decisions 6 and 7), computed so that every output bit is
//! the same on every target (A0):
//!
//! - [`dft`]: a real DFT from precomputed `libm` tables, summed in `f64` in a fixed order (no
//!   FFT crate, whose SIMD paths would round differently per architecture);
//! - [`mel`]: Slaney mel filterbanks generated from librosa's published formulas;
//! - [`whisper`]: whisper large-v3-turbo's 128-bin log10 front end over 30 s chunks;
//! - [`parakeet`]: Parakeet-TDT 0.6B v2's 128-bin, per-feature normalised natural-log front end.
//!
//! Everything is scalar `f64` with no hand-written FMA (Rust never contracts `a * b + c`), and
//! the transcendentals are `libm::` (`sqrt` is IEEE-exact everywhere). Features leave as `f32`,
//! the models' input type; the `f64` → `f32` rounding is exact-to-nearest on every target.

pub mod dft;
pub mod mel;
pub mod parakeet;
pub mod whisper;

/// A log-mel spectrogram, mel-major (`data[mel * n_frames + frame]`), the `(n_mels, n_frames)`
/// layout both models take as their input tensor.
#[derive(Debug, Clone, PartialEq)]
pub struct LogMel {
    /// Rows: mel bins.
    pub n_mels: usize,
    /// Columns: frames (hop 10 ms at 16 kHz for both models).
    pub n_frames: usize,
    /// `n_mels * n_frames` values.
    pub data: Vec<f32>,
}

impl LogMel {
    /// The value of mel bin `mel` in frame `frame`.
    #[must_use]
    pub fn get(&self, mel: usize, frame: usize) -> f32 {
        self.data[mel * self.n_frames + frame]
    }

    /// The A0 byte form: `n_mels` and `n_frames` as `u64` little-endian, then every value's
    /// `f32` bits little-endian in `data` order.
    #[must_use]
    pub fn to_le_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(16 + 4 * self.data.len());
        out.extend_from_slice(&(self.n_mels as u64).to_le_bytes());
        out.extend_from_slice(&(self.n_frames as u64).to_le_bytes());
        for v in &self.data {
            out.extend_from_slice(&v.to_bits().to_le_bytes());
        }
        out
    }

    /// Builds the mel-major output from frame-major `f64` values (`frames[t * n_mels + m]`).
    pub(crate) fn from_frame_major(n_mels: usize, n_frames: usize, frames: &[f64]) -> Self {
        let mut data = vec![0.0f32; n_mels * n_frames];
        for t in 0..n_frames {
            for m in 0..n_mels {
                // Round-to-nearest, the same on every target.
                data[m * n_frames + t] = frames[t * n_mels + m] as f32;
            }
        }
        Self {
            n_mels,
            n_frames,
            data,
        }
    }
}

/// The periodic Hann window, `0.5 − 0.5·cos(2πn/N)` (`torch.hann_window(N)`, whisper).
#[must_use]
pub fn hann_periodic(n: usize) -> Vec<f64> {
    hann(n, n)
}

/// The symmetric Hann window, `0.5 − 0.5·cos(2πn/(N − 1))`
/// (`torch.hann_window(N, periodic=False)`, NeMo).
#[must_use]
pub fn hann_symmetric(n: usize) -> Vec<f64> {
    hann(n, n.saturating_sub(1).max(1))
}

fn hann(n: usize, denom: usize) -> Vec<f64> {
    (0..n)
        .map(|i| 0.5 - 0.5 * libm::cos(core::f64::consts::TAU * idx(i) / idx(denom)))
        .collect()
}

/// An index as `f64` (exact below 2⁵³).
pub(crate) fn idx(i: usize) -> f64 {
    i as f64
}

/// The sample at signed position `i` of `x` under `torch`'s and numpy's `reflect` padding
/// (`x[-1] = x[1]`, `x[n] = x[n − 2]`), folded repeatedly so any position of any non-empty
/// signal is defined (torch refuses a pad as long as the signal; a one-sample signal reflects
/// onto itself).
pub(crate) fn reflect(x: &[f64], i: i64) -> f64 {
    let n = x.len() as i64;
    if n == 1 {
        return x[0];
    }
    let period = 2 * (n - 1);
    let mut j = i.rem_euclid(period);
    if j >= n {
        j = period - j;
    }
    // `j` is in 0..n.
    x[j as usize]
}

/// The centred STFT power frames of `x` (frame `t` covers `x[t·hop − win/2 ..][..win]`, with
/// reflect padding at both ends, multiplied by `window`), each through the DFT and the mel bank:
/// frame-major `n_frames × n_mels` mel energies, in `f64`.
pub(crate) fn mel_energies(
    x: &[f64],
    n_frames: usize,
    hop: usize,
    window: &[f64],
    dft: &dft::RealDft,
    bank: &mel::MelBank,
) -> Vec<f64> {
    let win = window.len();
    let half = (win / 2) as i64;
    let mut frame = vec![0.0f64; win];
    let mut power = vec![0.0f64; dft.bins()];
    let mut mels = vec![0.0f64; n_frames * bank.n_mels()];
    for t in 0..n_frames {
        let start = (t * hop) as i64 - half;
        for (j, f) in frame.iter_mut().enumerate() {
            *f = reflect(x, start + j as i64) * window[j];
        }
        dft.power(&frame, &mut power);
        bank.apply(
            &power,
            &mut mels[t * bank.n_mels()..(t + 1) * bank.n_mels()],
        );
    }
    mels
}
