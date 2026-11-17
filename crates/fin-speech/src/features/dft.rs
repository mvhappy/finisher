//! The fixed-order real DFT (Decision 6).
//!
//! `X_k = Σ_{n=0}^{N−1} x[n]·(cos(2πkn/N) − i·sin(2πkn/N))` for `k = 0..=N/2`, with the
//! twiddles read from one table of `N` angles (`(k·n) mod N`, computed by `libm` once) and each
//! sum accumulated in `f64` with `n` ascending. Scalar code, no reassociation, no FMA: the
//! same bits on every target. About `2·N·(N/2 + 1)` multiply-adds per frame (≈ 160 k for
//! whisper's 400-point frame, ≈ 205 k for Parakeet's 400 non-zero samples of a 512-point frame).

use super::idx;

/// A real-input DFT of length `N` with its twiddle tables.
#[derive(Debug, Clone)]
pub struct RealDft {
    n: usize,
    cos: Vec<f64>,
    sin: Vec<f64>,
}

impl RealDft {
    /// The tables for an `n`-point transform (`n ≥ 1`).
    ///
    /// # Panics
    /// If `n` is 0.
    #[must_use]
    pub fn new(n: usize) -> Self {
        assert!(n > 0, "a DFT needs at least one point");
        let angle = |m: usize| core::f64::consts::TAU * idx(m) / idx(n);
        Self {
            n,
            cos: (0..n).map(|m| libm::cos(angle(m))).collect(),
            sin: (0..n).map(|m| libm::sin(angle(m))).collect(),
        }
    }

    /// The transform length `N`.
    #[must_use]
    pub fn len(&self) -> usize {
        self.n
    }

    /// Never: a transform has at least one point.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        false
    }

    /// The number of non-negative frequency bins, `N/2 + 1`.
    #[must_use]
    pub fn bins(&self) -> usize {
        self.n / 2 + 1
    }

    /// The real and imaginary parts of bins `0..=N/2`. A `frame` shorter than `N` is
    /// zero-padded at its end (the zero terms are skipped, which adds exactly nothing).
    ///
    /// # Panics
    /// If `frame` is longer than `N` or `re`/`im` are shorter than [`Self::bins`].
    pub fn transform(&self, frame: &[f64], re: &mut [f64], im: &mut [f64]) {
        assert!(frame.len() <= self.n, "frame longer than the transform");
        for k in 0..self.bins() {
            let (r, i) = self.bin(frame, k);
            re[k] = r;
            im[k] = i;
        }
    }

    /// The power `re² + im²` of bins `0..=N/2` (see [`Self::transform`]).
    ///
    /// # Panics
    /// As [`Self::transform`].
    pub fn power(&self, frame: &[f64], out: &mut [f64]) {
        assert!(frame.len() <= self.n, "frame longer than the transform");
        for (k, o) in out.iter_mut().enumerate().take(self.bins()) {
            let (r, i) = self.bin(frame, k);
            *o = r * r + i * i;
        }
    }

    fn bin(&self, frame: &[f64], k: usize) -> (f64, f64) {
        let (mut re, mut im) = (0.0f64, 0.0f64);
        // (k·n) mod N, advanced by k each step: no multiplication overflow, no float index.
        let mut m = 0usize;
        for &x in frame {
            re += x * self.cos[m];
            im -= x * self.sin[m];
            m += k;
            if m >= self.n {
                m -= self.n;
            }
        }
        (re, im)
    }
}
