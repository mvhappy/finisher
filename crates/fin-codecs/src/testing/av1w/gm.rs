//! `global_motion_params()` (AV1 5.9.24–5.9.28) for a frame without a primary reference frame
//! (the previous parameters are the defaults, AV1 7.20's `setup_past_independence`): each
//! reference's warp model and its parameters, coded with `decode_signed_subexp_with_ref`
//! inverted.

use super::bits::BitWriter;

/// `WARPEDMODEL_PREC_BITS`.
const PREC: u32 = 16;

/// A warp model of a reference (`GmType`): its parameters as the decoder holds them
/// (`gm_params`, `WARPEDMODEL_PREC_BITS` fixed point), each one a value the syntax can code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlobalMotion {
    /// Parameters 0 and 1.
    Translation([i32; 2]),
    /// Parameters 0–3; 4 and 5 follow (`-[3]`, `[2]`).
    RotZoom([i32; 4]),
    Affine([i32; 6]),
}

impl GlobalMotion {
    /// The six parameters a decoder derives.
    pub fn params(&self) -> [i32; 6] {
        match *self {
            GlobalMotion::Translation([a, b]) => [a, b, 1 << PREC, 0, 0, 1 << PREC],
            GlobalMotion::RotZoom([a, b, c, d]) => [a, b, c, d, -d, c],
            GlobalMotion::Affine(p) => p,
        }
    }
}

/// The default parameters (identity).
fn default_param(idx: usize) -> i32 {
    if idx % 3 == 2 { 1 << PREC } else { 0 }
}

/// Writes every reference's model (`None`: `is_global` 0), for a frame with
/// `allow_high_precision_mv`.
pub fn write(w: &mut BitWriter, models: &[Option<GlobalMotion>; 7], high_precision: bool) {
    for m in models {
        let Some(m) = m else {
            w.put(0, 1); // is_global
            continue;
        };
        w.put(1, 1);
        let rot_zoom = matches!(m, GlobalMotion::RotZoom(_));
        w.bit(rot_zoom);
        if !rot_zoom {
            w.bit(matches!(m, GlobalMotion::Translation(_)));
        }
        let p = m.params();
        let translation = matches!(m, GlobalMotion::Translation(_));
        let idx: &[usize] = match m {
            GlobalMotion::Translation(_) => &[0, 1],
            GlobalMotion::RotZoom(_) => &[2, 3, 0, 1],
            GlobalMotion::Affine(_) => &[2, 3, 4, 5, 0, 1],
        };
        for &i in idx {
            param(w, i, p[i], translation, high_precision);
        }
    }
}

/// `read_global_param()` inverted for parameter `idx` of value `v`.
fn param(w: &mut BitWriter, idx: usize, v: i32, translation: bool, high_precision: bool) {
    let hp = u32::from(!high_precision);
    let (abs_bits, prec_bits) = match (idx < 2, translation) {
        (true, true) => (9 - hp, 3 - hp),
        (true, false) => (12, 6),
        (false, _) => (12, 15),
    };
    let prec_diff = PREC - prec_bits;
    let (round, sub) = match idx % 3 == 2 {
        true => (1i64 << PREC, 1i64 << prec_bits),
        false => (0, 0),
    };
    let coded = i64::from(v) - round;
    assert_eq!(
        coded % (1 << prec_diff),
        0,
        "parameter {idx} ({v}) is not codable"
    );
    let coded = coded >> prec_diff;
    let mx = 1i64 << abs_bits;
    assert!(
        (-mx..=mx).contains(&coded),
        "parameter {idx} ({v}) out of range"
    );
    let r = (i64::from(default_param(idx)) >> prec_diff) - sub;
    // decode_signed_subexp_with_ref(-mx, mx + 1, r) = x - mx, x unsigned over 2 * mx + 1.
    let (n, r, x) = (2 * mx + 1, r + mx, coded + mx);
    let v = if r << 1 <= n {
        recenter(r, x)
    } else {
        recenter(n - 1 - r, n - 1 - x)
    };
    subexp(w, n, v);
}

/// The inverse of `inverse_recenter(r, v)`.
fn recenter(r: i64, x: i64) -> i64 {
    if x > 2 * r {
        x
    } else if x >= r {
        (x - r) << 1
    } else {
        ((r - x) << 1) - 1
    }
}

/// `decode_subexp(num_syms)` inverted.
fn subexp(w: &mut BitWriter, num_syms: i64, v: i64) {
    let (mut i, mut mk, k) = (0, 0i64, 3);
    loop {
        let b2 = if i > 0 { k + i - 1 } else { k };
        let a = 1i64 << b2;
        if num_syms <= mk + 3 * a {
            ns(w, num_syms - mk, v - mk);
            return;
        }
        let more = v >= mk + a;
        w.bit(more);
        if !more {
            w.put((v - mk) as u64, b2 as usize);
            return;
        }
        i += 1;
        mk += a;
    }
}

/// `ns(n)` (AV1 4.10.7) of `v`.
fn ns(w: &mut BitWriter, n: i64, v: i64) {
    let bits = 64 - (n as u64).leading_zeros() as usize; // FloorLog2(n) + 1
    let m = (1i64 << bits) - n;
    if v < m {
        w.put(v as u64, bits - 1);
    } else {
        w.put(((v + m) >> 1) as u64, bits - 1);
        w.put(((v + m) & 1) as u64, 1);
    }
}
