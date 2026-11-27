//! The front ends (plan 8C Task 6, Decisions 6 and 7): the fixed-order real DFT, the Slaney mel
//! filterbanks, whisper large-v3-turbo's log-mel and Parakeet-TDT 0.6B v2's normalised log-mel.
//! Upstream reference numbers are cited where they are used (`features/whisper_reference.rs`
//! for the filterbanks; the front-end constants in `src/features/{whisper,parakeet}.rs`).

#[path = "features/whisper_reference.rs"]
mod whisper_reference;

use fin_speech::features::dft::RealDft;
use fin_speech::features::mel::MelBank;
use fin_speech::features::{LogMel, hann_periodic, hann_symmetric, parakeet, whisper};

use whisper_reference as reference;

/// A deterministic generator for test signals (64-bit LCG, Knuth's MMIX constants).
struct Lcg(u64);

impl Lcg {
    /// A value in [-1, 1).
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        // 53 random bits -> [0, 1) -> [-1, 1).
        ((self.0 >> 11) as f64 / (1u64 << 53) as f64) * 2.0 - 1.0
    }
}

fn tone(freq_hz: f64, amplitude: f64, samples: usize) -> Vec<f32> {
    (0..samples)
        .map(|n| {
            (amplitude * libm::sin(std::f64::consts::TAU * freq_hz * n as f64 / 16_000.0)) as f32
        })
        .collect()
}

fn assert_finite(mel: &LogMel) {
    assert_eq!(mel.data.len(), mel.n_mels * mel.n_frames);
    assert!(mel.data.iter().all(|v| v.is_finite()), "non-finite feature");
}

// ---------------------------------------------------------------------------------------------
// The DFT
// ---------------------------------------------------------------------------------------------

/// Random frames against a naive `f64` sum of `x[n]·e^{-2πikn/N}` (std `cos`/`sin` per term, no
/// table): every bin within 1e-12. The naive sum reduces the phase exactly (`k·n mod N`) before
/// the angle is formed: an unreduced angle (up to ~1,250 rad at N = 400) alone carries ~3e-13 of
/// rounding per term, which would make the reference, not the DFT, the inexact side.
#[test]
fn dft_matches_direct_sum_f64() {
    let mut rng = Lcg(0x5eed_f00d);
    for &n in &[400usize, 512, 64, 7] {
        let dft = RealDft::new(n);
        assert_eq!(dft.len(), n);
        assert_eq!(dft.bins(), n / 2 + 1);
        for _ in 0..4 {
            let frame: Vec<f64> = (0..n).map(|_| rng.next()).collect();
            let mut re = vec![0.0; dft.bins()];
            let mut im = vec![0.0; dft.bins()];
            dft.transform(&frame, &mut re, &mut im);
            let mut power = vec![0.0; dft.bins()];
            dft.power(&frame, &mut power);
            for k in 0..dft.bins() {
                let (mut nr, mut ni) = (0.0f64, 0.0f64);
                for (j, x) in frame.iter().enumerate() {
                    let a = -std::f64::consts::TAU * ((k * j) % n) as f64 / n as f64;
                    nr += x * a.cos();
                    ni += x * a.sin();
                }
                assert!(
                    (re[k] - nr).abs() <= 1e-12,
                    "n {n} bin {k}: re {} vs {nr}",
                    re[k]
                );
                assert!(
                    (im[k] - ni).abs() <= 1e-12,
                    "n {n} bin {k}: im {} vs {ni}",
                    im[k]
                );
                let np = nr * nr + ni * ni;
                assert!(
                    (power[k] - np).abs() <= 1e-10 * np.max(1.0),
                    "n {n} bin {k}: power"
                );
            }
        }
    }
}

/// A frame shorter than the transform is zero-padded at its end.
#[test]
fn dft_zero_pads_short_frames() {
    let dft = RealDft::new(16);
    let short = [1.0, -0.5, 0.25];
    let mut long = [0.0f64; 16];
    long[..3].copy_from_slice(&short);
    let (mut a, mut b) = (vec![0.0; 9], vec![0.0; 9]);
    dft.power(&short, &mut a);
    dft.power(&long, &mut b);
    assert_eq!(a, b);
}

/// A cosine at an exact bin puts its energy there: `(A·N/2)²` at bin k, numerically zero
/// elsewhere; with whisper's Hann window the main lobe is bins k−1..k+1.
#[test]
fn dft_of_tone_peaks_at_bin() {
    for &(n, k) in &[(400usize, 10usize), (400, 133), (512, 77)] {
        let dft = RealDft::new(n);
        let frame: Vec<f64> = (0..n)
            .map(|j| 0.5 * libm::cos(std::f64::consts::TAU * (k * j) as f64 / n as f64))
            .collect();
        let mut p = vec![0.0; dft.bins()];
        dft.power(&frame, &mut p);
        let want = (0.5 * n as f64 / 2.0).powi(2);
        assert!(
            (p[k] - want).abs() < 1e-9 * want,
            "n {n}: bin {k} = {} want {want}",
            p[k]
        );
        for (b, v) in p.iter().enumerate() {
            if b != k {
                assert!(*v < 1e-18 * want, "n {n}: leakage at bin {b}: {v}");
            }
        }
        let w = hann_periodic(n);
        let windowed: Vec<f64> = frame.iter().zip(&w).map(|(x, w)| x * w).collect();
        dft.power(&windowed, &mut p);
        let peak = (0..p.len()).max_by(|&a, &b| p[a].total_cmp(&p[b])).unwrap();
        assert_eq!(peak, k);
        // Periodic Hann: the main lobe is exactly bins k-1, k, k+1 (in power 1/16 : 1/4 : 1/16
        // of the unwindowed peak).
        assert!((p[k] - want / 4.0).abs() < 1e-9 * want);
        assert!((p[k - 1] - want / 16.0).abs() < 1e-9 * want);
        assert!((p[k + 1] - want / 16.0).abs() < 1e-9 * want);
    }
}

#[test]
fn hann_windows_follow_torch() {
    // torch.hann_window(400) (periodic=True, whisper): 0.5 − 0.5·cos(2πn/400).
    let p = hann_periodic(400);
    assert_eq!(p.len(), 400);
    assert_eq!(p[0], 0.0);
    assert_eq!(p[200], 1.0);
    assert!((p[100] - 0.5).abs() < 1e-15);
    assert!((p[1] - p[399]).abs() < 1e-15);
    // torch.hann_window(400, periodic=False) (NeMo): 0.5 − 0.5·cos(2πn/399).
    let s = hann_symmetric(400);
    assert_eq!(s[0], 0.0);
    assert!(s[399].abs() < 1e-15);
    assert!((s[199] - s[200]).abs() < 1e-15);
    assert!(s[199] < 1.0 && s[199] > 0.99998);
}

// ---------------------------------------------------------------------------------------------
// The mel filterbanks
// ---------------------------------------------------------------------------------------------

fn check_bank(
    bank: &MelBank,
    sums: &[f64],
    peaks: &[usize],
    support: &[(usize, usize)],
    spots: &[(usize, usize, f64)],
) {
    assert_eq!(bank.n_mels(), sums.len());
    assert_eq!(bank.n_bins(), 201);
    for m in 0..bank.n_mels() {
        let row: Vec<f64> = (0..bank.n_bins()).map(|k| bank.weight(m, k)).collect();
        let sum: f64 = row.iter().sum();
        // The reference is f32 weights; the generated bank is f64.
        assert!(
            (sum - sums[m]).abs() <= 2e-7 * sums[m],
            "row {m}: sum {sum:e} vs reference {:e}",
            sums[m]
        );
        let peak = (0..row.len())
            .max_by(|&a, &b| row[a].total_cmp(&row[b]))
            .unwrap();
        assert_eq!(peak, peaks[m], "row {m}: peak bin");
        let first = row.iter().position(|w| *w != 0.0).unwrap();
        let last = row.iter().rposition(|w| *w != 0.0).unwrap();
        assert_eq!((first, last), support[m], "row {m}: support");
        assert!(row.iter().all(|w| *w >= 0.0));
    }
    for &(m, k, w) in spots {
        let got = bank.weight(m, k);
        assert!(
            (got - w).abs() <= 1e-7 * w,
            "weight ({m}, {k}): {got:e} vs {w:e}"
        );
    }
}

/// The generated Slaney banks equal `librosa.filters.mel(sr=16000, n_fft=400, n_mels=…)` as
/// whisper ships it (`mel_filters.npz`, see `features/whisper_reference.rs`): every row's sum,
/// peak bin and support, and spot weights.
#[test]
fn whisper_mel_filters_match_reference() {
    let bank = whisper::filterbank();
    check_bank(
        &bank,
        &reference::MEL_128_ROW_SUMS,
        &reference::MEL_128_PEAK_BINS,
        &reference::MEL_128_SUPPORT,
        &reference::MEL_128_SPOT_WEIGHTS,
    );
    let bank80 = MelBank::slaney(16_000.0, 400, 80, 0.0, 8_000.0);
    check_bank(
        &bank80,
        &reference::MEL_80_ROW_SUMS,
        &reference::MEL_80_PEAK_BINS,
        &reference::MEL_80_SUPPORT,
        &reference::MEL_80_SPOT_WEIGHTS,
    );
}

/// The Slaney scale's published anchors (librosa `hz_to_mel`, `htk=False`): linear below 1 kHz
/// at 200/3 Hz per mel, so 1 kHz is mel 15, then logarithmic with 27 mels per factor 6.4.
#[test]
fn slaney_scale_anchors() {
    use fin_speech::features::mel::{hz_to_mel, mel_to_hz};
    assert_eq!(hz_to_mel(0.0), 0.0);
    assert!((hz_to_mel(1_000.0) - 15.0).abs() < 1e-12);
    assert!((hz_to_mel(6_400.0) - 42.0).abs() < 1e-12);
    for hz in [0.0, 50.0, 999.0, 1_000.0, 2_500.0, 8_000.0] {
        assert!((mel_to_hz(hz_to_mel(hz)) - hz).abs() < 1e-9 * hz.max(1.0));
    }
}

// ---------------------------------------------------------------------------------------------
// whisper large-v3-turbo
// ---------------------------------------------------------------------------------------------

/// `N_FRAMES = 3000` for a 30 s chunk (`audio.py`): the chunk is padded or trimmed to 480,000
/// samples and the centred STFT's last frame is dropped.
#[test]
fn whisper_frames_for_30s_is_3000() {
    assert_eq!(whisper::N_SAMPLES, 480_000);
    assert_eq!(whisper::N_FRAMES, 3_000);
    assert_eq!(whisper::frames(480_000), 3_000);
    assert_eq!(whisper::frames(160), 1);
    assert_eq!(whisper::frames(159), 0);
    let fe = whisper::FrontEnd::new();
    for len in [480_000usize, 16_000, 500_000] {
        let mel = fe.log_mel_chunk(&tone(440.0, 0.3, len));
        assert_eq!((mel.n_mels, mel.n_frames), (128, 3_000), "len {len}");
        assert_finite(&mel);
    }
    // A shorter chunk equals the same samples zero-padded to 30 s (`pad_or_trim`).
    let short = tone(300.0, 0.2, 32_000);
    let mut padded = short.clone();
    padded.resize(480_000, 0.0);
    assert_eq!(fe.log_mel_chunk(&short), fe.log_mel_chunk(&padded));
    // Unpadded: len / 160 frames.
    let free = fe.log_mel(&tone(300.0, 0.2, 16_160));
    assert_eq!(free.n_frames, 101);
}

/// `log10(max(mel, 1e-10))`, then `max(x, max − 8)`, then `(x + 4) / 4` (`audio.py`
/// `log_mel_spectrogram`; HF `WhisperFeatureExtractor._np_extract_fbank_features`).
#[test]
fn whisper_log_mel_clamp_and_scale() {
    // The clamp and scale on their own.
    let mut v = vec![-10.0, -3.0, 1.0, 2.0, -6.5];
    whisper::clamp_and_scale(&mut v);
    // max 2 → floor −6: [−6, −3, 1, 2, −6] → (x + 4) / 4.
    assert_eq!(v, vec![-0.5, 0.25, 1.25, 1.5, -0.5]);

    let fe = whisper::FrontEnd::new();
    // Silence: every mel is the 1e-10 floor → log10 = −10, which is the max → (−10 + 4)/4.
    let silent = fe.log_mel_chunk(&[]);
    assert!(silent.data.iter().all(|v| *v == -1.5));

    // A tone in the first second, silence after: the silent frames sit exactly at the clamp
    // floor `(max − 8 + 4) / 4`, and nothing is below it.
    let mel = fe.log_mel_chunk(&tone(1_000.0, 0.5, 16_000));
    let max = mel.data.iter().copied().fold(f32::MIN, f32::max);
    let floor = ((f64::from(max) * 4.0 - 4.0 - 8.0 + 4.0) / 4.0) as f32;
    assert!(mel.data.iter().all(|v| *v >= floor - 1e-6));
    assert!((mel.get(0, 2_000) - floor).abs() < 1e-6);
    // The tone's mel row is the peak in a frame inside the tone: 1 kHz is mel 15 on the Slaney
    // scale, so the row whose centre is nearest 15 mels.
    let frame = 50;
    let best = (0..128)
        .max_by(|&a, &b| mel.get(a, frame).total_cmp(&mel.get(b, frame)))
        .unwrap();
    let centre = |m: usize| {
        let top = fin_speech::features::mel::hz_to_mel(8_000.0);
        top * (m + 1) as f64 / 129.0
    };
    let nearest = (0..128)
        .min_by(|&a, &b| {
            (centre(a) - 15.0)
                .abs()
                .total_cmp(&(centre(b) - 15.0).abs())
        })
        .unwrap();
    assert!(
        best.abs_diff(nearest) <= 1,
        "peak row {best}, expected near {nearest}"
    );
}

// ---------------------------------------------------------------------------------------------
// Parakeet-TDT 0.6B v2
// ---------------------------------------------------------------------------------------------

/// The model's preprocessor (`model_config.yaml` in the `.nemo`; see `src/features/parakeet.rs`):
/// 512-point DFT over a 400-sample symmetric Hann window, hop 160, 128 Slaney mels,
/// pre-emphasis 0.97, `ln(x + 2⁻²⁴)`, per-feature normalisation over the frames.
#[test]
fn parakeet_window_hop_and_normalisation() {
    assert_eq!(
        (parakeet::N_FFT, parakeet::WIN_LENGTH, parakeet::HOP_LENGTH),
        (512, 400, 160)
    );
    assert_eq!(parakeet::N_MELS, 128);
    assert_eq!(parakeet::PREEMPH, 0.97);
    assert_eq!(parakeet::LOG_GUARD, 2f64.powi(-24));
    assert_eq!(parakeet::NORM_EPS, 1e-5);
    assert_eq!(parakeet::DITHER, 0.0);
    // Frames: the centred STFT's `len / hop + 1`.
    assert_eq!(parakeet::frames(0), 0);
    assert_eq!(parakeet::frames(1), 1);
    assert_eq!(parakeet::frames(16_000), 101);
    assert_eq!(parakeet::frames(16_159), 101);

    // Pre-emphasis: y[0] = x[0], y[n] = x[n] − 0.97·x[n−1].
    let y = parakeet::preemphasis(&[1.0, 1.0, 0.5, 0.0]);
    assert_eq!(y, vec![1.0, 1.0 - 0.97, 0.5 - 0.97, -0.97 * 0.5]);

    let fe = parakeet::FrontEnd::new();
    // The window and hop: an impulse at sample 4,000 touches exactly the frames whose
    // 400-sample window (centred on t·160, starting at t·160 − 200) covers samples 4,000 and
    // 4,001 (pre-emphasis spreads it over two samples).
    let mut x = vec![0.0f32; 8_000];
    x[4_000] = 1.0;
    let raw = fe.log_mel_unnormalised(&x);
    assert_eq!((raw.n_mels, raw.n_frames), (128, 51));
    let silent = libm::log(parakeet::LOG_GUARD) as f32;
    for t in 0..raw.n_frames {
        let start = t as i64 * 160 - 200;
        let covers =
            (start + 1..start + 399).contains(&4_000) || (start + 1..start + 399).contains(&4_001);
        let any = (0..128).any(|m| raw.get(m, t) != silent);
        assert_eq!(any, covers, "frame {t} (window {start}..{})", start + 400);
    }

    // Normalisation: every mel row has mean 0 and unbiased std 1 (up to the 1e-5 guard).
    let mut rng = Lcg(7);
    let noise: Vec<f32> = (0..24_000)
        .map(|n| (0.1 * rng.next() + 0.3 * libm::sin(n as f64 * 0.07)) as f32)
        .collect();
    let mel = fe.log_mel(&noise);
    assert_eq!(mel.n_frames, 151);
    for m in 0..128 {
        let row: Vec<f64> = (0..mel.n_frames)
            .map(|t| f64::from(mel.get(m, t)))
            .collect();
        let n = row.len() as f64;
        let mean = row.iter().sum::<f64>() / n;
        let var = row.iter().map(|v| (v - mean) * (v - mean)).sum::<f64>() / (n - 1.0);
        assert!(mean.abs() < 1e-5, "mel {m}: mean {mean}");
        assert!(
            (var.sqrt() - 1.0).abs() < 1e-3,
            "mel {m}: std {}",
            var.sqrt()
        );
    }
}

/// Zero, empty and one-sample inputs give finite, defined features (no NaN): whisper's silence
/// is −1.5 everywhere, Parakeet's normalised silence is 0 (to rounding).
#[test]
fn features_zero_input_defined() {
    let w = whisper::FrontEnd::new();
    for len in [0usize, 1, 400, 16_000] {
        let mel = w.log_mel_chunk(&vec![0.0; len]);
        assert_finite(&mel);
        assert!(
            mel.data.iter().all(|v| *v == -1.5),
            "whisper chunk len {len}"
        );
        let free = w.log_mel(&vec![0.0; len]);
        assert_eq!(free.n_frames, len / 160);
        assert_finite(&free);
    }
    let p = parakeet::FrontEnd::new();
    for len in [0usize, 1, 2, 159, 160, 16_000] {
        let mel = p.log_mel(&vec![0.0; len]);
        assert_eq!(mel.n_frames, parakeet::frames(len), "len {len}");
        assert_finite(&mel);
        // Constant rows normalise to ~0 (the mean of equal values carries one rounding).
        assert!(
            mel.data.iter().all(|v| v.abs() < 1e-6),
            "parakeet len {len}"
        );
    }
    // One non-zero sample (a single frame: the std is undefined, taken as 0).
    let one = p.log_mel(&[0.25]);
    assert_eq!(one.n_frames, 1);
    assert_finite(&one);
    // A full-scale square wave stays finite too.
    let loud: Vec<f32> = (0..16_000)
        .map(|n| if n % 40 < 20 { 1.0 } else { -1.0 })
        .collect();
    assert_finite(&w.log_mel_chunk(&loud));
    assert_finite(&p.log_mel(&loud));
}

/// The front ends are pure: the same input twice gives the same bits, and the byte form used
/// by the A0 corpus covers the shape.
#[test]
fn features_repeatable_and_serialised() {
    let x = tone(523.25, 0.4, 8_000);
    let p = parakeet::FrontEnd::new();
    let a = p.log_mel(&x);
    assert_eq!(a, p.log_mel(&x));
    let bytes = a.to_le_bytes();
    assert_eq!(bytes.len(), 16 + 4 * a.data.len());
}

/// The boundary features' mel rows (Task 9's `MelFrames`; plan 8C Task 12): whisper's log10
/// mel power before the per-window clamp and scaling, frame-major, one row per 10 ms hop. The
/// model input is exactly these values through `clamp_and_scale`.
#[test]
fn whisper_boundary_rows_are_the_unclamped_log_mel() {
    let fe = whisper::FrontEnd::new();
    let mut x = tone(440.0, 0.5, 8_000);
    x.extend(vec![0.0f32; 8_000]);
    let rows = fe.log_mel_rows(&x);
    let mel = fe.log_mel(&x);
    assert_eq!(rows.len(), whisper::N_MELS * whisper::frames(x.len()));
    assert_eq!(mel.n_frames, whisper::frames(x.len()));
    // Silence reaches the floor, which the clamp would have lifted.
    assert!(rows.iter().any(|&v| v == -10.0), "no floor value");
    let mut scaled: Vec<f64> = rows.iter().map(|&v| f64::from(v)).collect();
    whisper::clamp_and_scale(&mut scaled);
    for t in 0..mel.n_frames {
        for m in 0..whisper::N_MELS {
            let want = mel.get(m, t);
            let got = scaled[t * whisper::N_MELS + m] as f32;
            // The rows are rounded to f32 before the clamp, the model input after it.
            assert!(
                (want - got).abs() <= 1e-6,
                "mel {m} frame {t}: {want} vs {got}"
            );
        }
    }
    assert!(fe.log_mel_rows(&[0.0; 100]).is_empty());
}
