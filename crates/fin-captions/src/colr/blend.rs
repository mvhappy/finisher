//! Compositing a `COLR` layer down (module docs of [`super`]): the Porter-Duff operators on
//! premultiplied colour and the W3C compositing blend modes.

use skrifa::color::CompositeMode;

/// `s` over `d` (premultiplied 0…1) with `mode` (module docs).
pub(super) fn composite(s: [f32; 4], d: [f32; 4], mode: CompositeMode) -> [f32; 4] {
    use CompositeMode as M;
    let (sa, da) = (s[3], d[3]);
    let pd = |fa: f32, fb: f32| [0, 1, 2, 3].map(|k| s[k] * fa + d[k] * fb);
    match mode {
        M::Clear => [0.0; 4],
        M::Src => s,
        M::Dest => d,
        M::DestOver => pd(1.0 - da, 1.0),
        M::SrcIn => pd(da, 0.0),
        M::DestIn => pd(0.0, sa),
        M::SrcOut => pd(1.0 - da, 0.0),
        M::DestOut => pd(0.0, 1.0 - sa),
        M::SrcAtop => pd(da, 1.0 - sa),
        M::DestAtop => pd(1.0 - da, sa),
        M::Xor => pd(1.0 - da, 1.0 - sa),
        M::Plus => [0, 1, 2, 3].map(|k| (s[k] + d[k]).min(1.0)),
        M::Screen
        | M::Overlay
        | M::Darken
        | M::Lighten
        | M::ColorDodge
        | M::ColorBurn
        | M::HardLight
        | M::SoftLight
        | M::Difference
        | M::Exclusion
        | M::Multiply
        | M::HslHue
        | M::HslSaturation
        | M::HslColor
        | M::HslLuminosity => blend(s, d, mode),
        _ => pd(1.0, 1.0 - sa),
    }
}

/// The W3C blend: `co = cs·(1 − αd) + cd·(1 − αs) + αs·αd·B(Cs, Cd)`, `αo = αs + αd − αs·αd`.
fn blend(s: [f32; 4], d: [f32; 4], mode: CompositeMode) -> [f32; 4] {
    let (sa, da) = (s[3], d[3]);
    let un = |c: [f32; 4], a: f32| {
        if a > 0.0 {
            [c[0] / a, c[1] / a, c[2] / a]
        } else {
            [0.0; 3]
        }
    };
    let (cs, cd) = (un(s, sa), un(d, da));
    let b = blend_colour(cs, cd, mode);
    let mut out = [0.0; 4];
    for k in 0..3 {
        out[k] = s[k] * (1.0 - da) + d[k] * (1.0 - sa) + sa * da * b[k];
    }
    out[3] = sa + da - sa * da;
    out
}

fn blend_colour(cs: [f32; 3], cd: [f32; 3], mode: CompositeMode) -> [f32; 3] {
    use CompositeMode as M;
    let each = |f: &dyn Fn(f32, f32) -> f32| [f(cs[0], cd[0]), f(cs[1], cd[1]), f(cs[2], cd[2])];
    let multiply = |s: f32, d: f32| s * d;
    let screen = |s: f32, d: f32| s + d - s * d;
    let hard = |s: f32, d: f32| {
        if s <= 0.5 {
            multiply(d, 2.0 * s)
        } else {
            screen(d, 2.0 * s - 1.0)
        }
    };
    match mode {
        M::Multiply => each(&multiply),
        M::Screen => each(&screen),
        M::Overlay => each(&|s, d| hard(d, s)),
        M::Darken => each(&|s: f32, d: f32| s.min(d)),
        M::Lighten => each(&|s: f32, d: f32| s.max(d)),
        M::ColorDodge => each(&|s, d| {
            if d == 0.0 {
                0.0
            } else if s >= 1.0 {
                1.0
            } else {
                (d / (1.0 - s)).min(1.0)
            }
        }),
        M::ColorBurn => each(&|s, d| {
            if d >= 1.0 {
                1.0
            } else if s == 0.0 {
                0.0
            } else {
                1.0 - ((1.0 - d) / s).min(1.0)
            }
        }),
        M::HardLight => each(&hard),
        M::SoftLight => each(&|s, d| {
            if s <= 0.5 {
                d - (1.0 - 2.0 * s) * d * (1.0 - d)
            } else {
                let dd = if d <= 0.25 {
                    ((16.0 * d - 12.0) * d + 4.0) * d
                } else {
                    libm::sqrtf(d)
                };
                d + (2.0 * s - 1.0) * (dd - d)
            }
        }),
        M::Difference => each(&|s: f32, d: f32| (s - d).abs()),
        M::Exclusion => each(&|s, d| s + d - 2.0 * s * d),
        M::HslHue => set_lum(set_sat(cs, sat(cd)), lum(cd)),
        M::HslSaturation => set_lum(set_sat(cd, sat(cs)), lum(cd)),
        M::HslColor => set_lum(cs, lum(cd)),
        M::HslLuminosity => set_lum(cd, lum(cs)),
        _ => cs,
    }
}

fn lum(c: [f32; 3]) -> f32 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}

fn clip_colour(c: [f32; 3]) -> [f32; 3] {
    let l = lum(c);
    let n = c[0].min(c[1]).min(c[2]);
    let x = c[0].max(c[1]).max(c[2]);
    let mut c = c;
    if n < 0.0 && l - n != 0.0 {
        c = c.map(|v| l + (v - l) * l / (l - n));
    }
    if x > 1.0 && x - l != 0.0 {
        c = c.map(|v| l + (v - l) * (1.0 - l) / (x - l));
    }
    c
}

fn set_lum(c: [f32; 3], l: f32) -> [f32; 3] {
    let d = l - lum(c);
    clip_colour(c.map(|v| v + d))
}

fn sat(c: [f32; 3]) -> f32 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}

fn set_sat(c: [f32; 3], s: f32) -> [f32; 3] {
    let (mx, mn) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
    if mx > mn {
        c.map(|v| (v - mn) * s / (mx - mn))
    } else {
        [0.0; 3]
    }
}
