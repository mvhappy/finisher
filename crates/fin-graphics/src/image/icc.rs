//! ICC profiles classified, never interpreted (6D Decision 12): a matrix/TRC RGB display profile
//! whose `rXYZ`/`gXYZ`/`bXYZ` colorants are within [`TOLERANCE`] of sRGB's (D50-adapted, as the
//! ICC profile connection space carries them) is sRGB; of Display P3's, Display P3. Its media
//! white (`wtpt`) must be D50 (v4) or D65 (some v2 profiles), its profile connection space XYZ,
//! and each channel's curve (`rTRC`/`gTRC`/`bTRC`) a display curve, not linear: a gamma or
//! parametric curve with gamma between 1.5 and 3, or a table whose value halfway (linearly
//! interpolated) is that of such a gamma. A grey profile is grey: sRGB. Anything else (other
//! primaries, a Lab connection space, a linear or missing curve, a profile that does not
//! parse) is refused with its reason, and the caller draws the image as sRGB with
//! `COLOUR_PROFILE_UNSUPPORTED`. LUT-only profiles (v4 `A2B0`/`B2A0` without colorants, such as
//! the ICC's own sRGB v4 preference profile) are drawn as sRGB, as they would be anyway, but
//! with the warning: `pcs` when their connection space is Lab, `noColorants` when it is XYZ.

use super::ImageColour;

/// How far each colorant or white component may lie from the reference (Decision 12).
pub const TOLERANCE: f64 = 0.002;

/// sRGB / Rec.709 primaries (CIE xy of red, green, blue).
pub const SRGB: [[f64; 2]; 3] = [[0.64, 0.33], [0.30, 0.60], [0.15, 0.06]];
/// Display P3 primaries (DCI-P3's, with the D65 white).
pub const DISPLAY_P3: [[f64; 2]; 3] = [[0.680, 0.320], [0.265, 0.690], [0.150, 0.060]];
/// The D65 white point (CIE xy).
pub const D65_XY: [f64; 2] = [0.3127, 0.3290];
/// The ICC profile connection space white (D50), XYZ.
pub const D50: [f64; 3] = [0.9642, 1.0, 0.8249];
/// D65, XYZ.
pub const D65: [f64; 3] = [0.9505, 1.0, 1.0890];

type M3 = [[f64; 3]; 3];

fn mul(a: &M3, b: &M3) -> M3 {
    let mut m = [[0.0; 3]; 3];
    for (i, row) in m.iter_mut().enumerate() {
        for (j, v) in row.iter_mut().enumerate() {
            *v = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j];
        }
    }
    m
}

fn apply(m: &M3, v: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|i| m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2])
}

fn inverse(m: &M3) -> M3 {
    let c = |r: usize, k: usize| {
        let (r1, r2, k1, k2) = ((r + 1) % 3, (r + 2) % 3, (k + 1) % 3, (k + 2) % 3);
        m[r1][k1] * m[r2][k2] - m[r1][k2] * m[r2][k1]
    };
    let det = m[0][0] * c(0, 0) + m[0][1] * c(0, 1) + m[0][2] * c(0, 2);
    // The adjugate is the transposed cofactor matrix.
    [0, 1, 2].map(|i| [0, 1, 2].map(|j| c(j, i) / det))
}

fn xyz(xy: [f64; 2]) -> [f64; 3] {
    [xy[0] / xy[1], 1.0, (1.0 - xy[0] - xy[1]) / xy[1]]
}

/// The D50-adapted (Bradford) XYZ colorants of red, green and blue for `primaries` under the
/// source `white`, as a profile's `rXYZ`, `gXYZ` and `bXYZ` tags hold them.
pub fn colorants(primaries: [[f64; 2]; 3], white: [f64; 2]) -> [[f64; 3]; 3] {
    let p = primaries.map(xyz);
    // Columns are the primaries' XYZ; scale them so that RGB 1, 1, 1 is the white.
    let m: M3 = [0, 1, 2].map(|i| [p[0][i], p[1][i], p[2][i]]);
    let w = xyz(white);
    let s = apply(&inverse(&m), w);
    let bradford: M3 = [
        [0.8951, 0.2664, -0.1614],
        [-0.7502, 1.7135, 0.0367],
        [0.0389, -0.0685, 1.0296],
    ];
    let (src, dst) = (apply(&bradford, w), apply(&bradford, D50));
    let gain: M3 = [
        [dst[0] / src[0], 0.0, 0.0],
        [0.0, dst[1] / src[1], 0.0],
        [0.0, 0.0, dst[2] / src[2]],
    ];
    let adapt = mul(&inverse(&bradford), &mul(&gain, &bradford));
    [0, 1, 2].map(|i| apply(&adapt, [p[i][0] * s[i], p[i][1] * s[i], p[i][2] * s[i]]))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn s15_at(b: &[u8], at: usize) -> Option<f64> {
    Some(f64::from(u32_at(b, at)? as i32) / 65_536.0)
}

/// A tag's data by signature, bounds-checked (`None`: absent; `Err`: outside the profile).
fn tag<'a>(p: &'a [u8], sig: &[u8; 4]) -> Result<Option<&'a [u8]>, &'static str> {
    let count = u32_at(p, 128).ok_or("truncated")? as usize;
    for i in 0..count.min(1024) {
        let e = 132 + 12 * i;
        let entry = p.get(e..e + 12).ok_or("truncated")?;
        if &entry[..4] == sig {
            let (off, len) = (u32_at(entry, 4).unwrap_or(0), u32_at(entry, 8).unwrap_or(0));
            let end = off.checked_add(len).ok_or("truncated")?;
            return p
                .get(off as usize..end as usize)
                .map(Some)
                .ok_or("truncated");
        }
    }
    Ok(None)
}

fn xyz_tag(p: &[u8], sig: &[u8; 4]) -> Result<[f64; 3], &'static str> {
    let d = tag(p, sig)?.ok_or("noColorants")?;
    if d.len() < 20 || &d[..4] != b"XYZ " {
        return Err("noColorants");
    }
    let v = [8, 12, 16].map(|at| s15_at(d, at).unwrap_or(f64::NAN));
    Ok(v)
}

/// Whether a curve tag is a display curve (`Err("trc")` for a linear or odd one).
fn trc(p: &[u8], sig: &[u8; 4]) -> Result<(), &'static str> {
    let d = tag(p, sig)?.ok_or("noTrc")?;
    let display = |g: f64| (1.5..=3.0).contains(&g);
    let ok = match d.get(..4) {
        Some(b"curv") => match u32_at(d, 8) {
            Some(0) | None => false,
            Some(1) => d
                .get(12..14)
                .is_some_and(|g| display(f64::from(u16::from_be_bytes([g[0], g[1]])) / 256.0)),
            Some(n) => {
                // The table's value `y` at input ½, a display gamma `g` when `y = ½^g`.
                let entry = |i: usize| {
                    d.get(12 + 2 * i..14 + 2 * i)
                        .map(|v| f64::from(u16::from_be_bytes([v[0], v[1]])) / 65_535.0)
                };
                let mid = f64::from(n - 1) / 2.0;
                let (i, f) = (mid.floor() as usize, mid.fract());
                match (entry(i), entry(i + usize::from(f > 0.0))) {
                    (Some(a), Some(b)) => {
                        let y = a + (b - a) * f;
                        // ½^g for g in [1.5, 3]: no transcendental, so no platform's libm
                        // can tip a boundary case.
                        (0.125..=std::f64::consts::FRAC_1_SQRT_2 / 2.0).contains(&y)
                    }
                    _ => false,
                }
            }
        },
        Some(b"para") => s15_at(d, 12).is_some_and(display),
        _ => false,
    };
    if ok { Ok(()) } else { Err("trc") }
}

fn near(a: [f64; 3], b: [f64; 3]) -> bool {
    a.iter().zip(&b).all(|(x, y)| (x - y).abs() <= TOLERANCE)
}

/// The colour of an image carrying `profile`, or why it is not one Finisher honours.
pub fn classify(profile: &[u8]) -> Result<ImageColour, &'static str> {
    if profile.get(36..40) != Some(b"acsp") {
        return Err("notIcc");
    }
    let size = u32_at(profile, 0).ok_or("truncated")? as usize;
    if size > profile.len() || size < 132 {
        return Err("truncated");
    }
    let p = &profile[..size];
    if &p[20..24] != b"XYZ " {
        return Err("pcs");
    }
    match &p[16..20] {
        b"GRAY" => return Ok(ImageColour::Srgb),
        b"RGB " => {}
        _ => return Err("colourSpace"),
    }
    let rgb = [
        xyz_tag(p, b"rXYZ")?,
        xyz_tag(p, b"gXYZ")?,
        xyz_tag(p, b"bXYZ")?,
    ];
    for sig in [b"rTRC", b"gTRC", b"bTRC"] {
        trc(p, sig)?;
    }
    let white = xyz_tag(p, b"wtpt").map_err(|_| "whitePoint")?;
    if !near(white, D50) && !near(white, D65) {
        return Err("whitePoint");
    }
    let matches = |primaries| {
        let want = colorants(primaries, D65_XY);
        (0..3).all(|i| near(rgb[i], want[i]))
    };
    if matches(SRGB) {
        Ok(ImageColour::Srgb)
    } else if matches(DISPLAY_P3) {
        Ok(ImageColour::DisplayP3)
    } else {
        Err("primaries")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The computed colorants agree with the values profiles publish (sRGB IEC 61966-2.1 as
    /// in common v2/v4 profiles) to the s15Fixed16 rounding.
    #[test]
    fn srgb_colorants_match_published() {
        let c = colorants(SRGB, D65_XY);
        let published = [
            [0.436_07, 0.222_50, 0.013_93],
            [0.385_15, 0.716_87, 0.097_07],
            [0.143_07, 0.060_61, 0.714_10],
        ];
        for i in 0..3 {
            assert!(near(c[i], published[i]), "{i}: {:?}", c[i]);
        }
        // The white is the sum of the colorants: D50.
        let sum = [0, 1, 2].map(|k| c[0][k] + c[1][k] + c[2][k]);
        assert!(near(sum, D50), "{sum:?}");
    }
}
