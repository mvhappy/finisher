// The mask list's passes (arch D47, #314; `stages/mask_shape.rs`, `stages/mask_combine.rs`;
// the stage ABI of `stages/mod.rs`). `fs_mask_shape`: a rectangle's or ellipse's analytic
// coverage at each texel centre. `fs_mask_track`: a track matte's composite read through the
// layer's placement, its alpha or premultiplied linear luma. `fs_mask_first`, `fs_mask_fold`:
// a coverage folded into the accumulated value by its mode. The reference twins are
// `reference/mask.rs`'s.

// One block for every entry, four rows (`stages/mask_shape.rs` documents each entry's).
struct Mask {
    row0: vec4f,
    row1: vec4f,
    row2: vec4f,
    row3: vec4f,
}

@group(0) @binding(0) var<uniform> u: Mask;
@group(0) @binding(1) var src: texture_2d<f32>;
// The composite (`fs_mask_track`) or the coverage (`fs_mask_first`, `fs_mask_fold`).
@group(0) @binding(2) var cov: texture_2d<f32>;
// The accumulated value (`fs_mask_fold`).
@group(0) @binding(3) var acc: texture_2d<f32>;

// erfc(x), Numerical Recipes' Chebyshev fit (the fit's fractional error is below 1.2e-7;
// `exp` adds a few ULP).
fn erfc_approx(x: f32) -> f32 {
    let z = min(abs(x), 10.0);
    let t = 1.0 / (1.0 + 0.5 * z);
    let p = -1.26551223 + t * (1.00002368 + t * (0.37409196 + t * (0.09678418
        + t * (-0.18628806 + t * (0.27886807 + t * (-1.13520398 + t * (1.48851587
        + t * (-0.82215223 + t * 0.17087277))))))));
    let r = t * exp(-z * z + p);
    if x >= 0.0 {
        return r;
    }
    return 2.0 - r;
}

// The texel centre at `pos` through row0.xyz, row1.xyz.
fn mapped(pos: vec4f) -> vec2f {
    let c = floor(pos.xy) + vec2f(0.5);
    return vec2f(
        u.row0.x * c.x + u.row0.y * c.y + u.row0.z,
        u.row1.x * c.x + u.row1.y * c.y + u.row1.z,
    );
}

@fragment
fn fs_mask_shape(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    // The picture at binding 1 sets the size written; its texels are not read.
    _ = textureDimensions(src);
    let d = mapped(pos) - u.row2.xy;
    let q = vec2f(u.row3.x * d.x + u.row3.y * d.y, u.row3.x * d.y - u.row3.y * d.x);
    let h = u.row2.zw;
    var dist = 3.0e38;
    // `MIN_HALF`: a side below 1e-4 box px is no side.
    if h.x >= 1.0e-4 && h.y >= 1.0e-4 {
        if u.row0.w > 0.5 {
            let k0 = length(q / h);
            let k1 = length(q / (h * h));
            if k1 > 0.0 {
                dist = k0 * (k0 - 1.0) / k1;
            } else {
                dist = -min(h.x, h.y);
            }
        } else {
            let r = u.row1.w;
            let k = abs(q) - h + vec2f(r);
            dist = length(max(k, vec2f(0.0))) + min(max(k.x, k.y), 0.0) - r;
        }
    }
    dist = dist + u.row3.z;
    var v = clamp(0.5 - dist, 0.0, 1.0);
    if u.row3.w > 0.0 {
        v = 0.5 * erfc_approx(dist / (u.row3.w * 1.4142135));
    }
    return vec4f(v);
}

// Texel `i` of the composite as a coverage: transparent outside it; its alpha, or the Rec. 709
// luma of its premultiplied linear colour.
fn tap(i: vec2i) -> f32 {
    let s = vec2i(textureDimensions(cov));
    if i.x < 0 || i.y < 0 || i.x >= s.x || i.y >= s.y {
        return 0.0;
    }
    let t = textureLoad(cov, i, 0);
    if u.row0.w < 0.5 {
        return t.a;
    }
    if t.a <= 0.0 {
        return 0.0;
    }
    let y = 0.2126 * to_linear(t.r / t.a) + 0.7152 * to_linear(t.g / t.a)
        + 0.0722 * to_linear(t.b / t.a);
    return t.a * y;
}

@fragment
fn fs_mask_track(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    _ = textureDimensions(src);
    let q = mapped(pos) - vec2f(0.5);
    let q0 = floor(q);
    let t = q - q0;
    let i = vec2i(q0);
    let a = tap(i);
    let b = tap(i + vec2i(1, 0));
    let c = tap(i + vec2i(0, 1));
    let d = tap(i + vec2i(1, 1));
    let top = a + (b - a) * t.x;
    let bottom = c + (d - c) * t.x;
    return vec4f(top + (bottom - top) * t.y);
}

// The coverage at texel `p` of a picture of `size` texels, as `matte.wgsl`'s `alpha_at`:
// its own texel, bilinear below the input's size (row0.y), or a part's domain (row0.z, row1).
fn coverage_at(p: vec2i, size: vec2f) -> f32 {
    if u.row0.z < 0.5 && u.row0.y < 0.5 {
        return textureLoad(cov, p, 0).r;
    }
    let ms = vec2f(textureDimensions(cov));
    let last = vec2i(ms) - vec2i(1);
    var q = (vec2f(p) + vec2f(0.5)) * ms / size - vec2f(0.5);
    if u.row0.z > 0.5 {
        q = ((vec2f(p) + vec2f(0.5)) + u.row1.xy) * u.row1.zw - vec2f(0.5);
    }
    let q0 = floor(q);
    let t = q - q0;
    let i = vec2i(q0);
    let a = textureLoad(cov, clamp(i, vec2i(0), last), 0).r;
    let b = textureLoad(cov, clamp(i + vec2i(1, 0), vec2i(0), last), 0).r;
    let c = textureLoad(cov, clamp(i + vec2i(0, 1), vec2i(0), last), 0).r;
    let d = textureLoad(cov, clamp(i + vec2i(1, 1), vec2i(0), last), 0).r;
    let top = a + (b - a) * t.x;
    let bottom = c + (d - c) * t.x;
    return top + (bottom - top) * t.y;
}

// The coverage at `p`, clamped and inverted when asked.
fn folded_coverage(p: vec2i) -> f32 {
    var c = clamp(coverage_at(p, vec2f(textureDimensions(src))), 0.0, 1.0);
    if u.row0.x > 0.5 {
        c = 1.0 - c;
    }
    return c;
}

fn combine(m: f32, c: f32) -> f32 {
    if u.row0.w < 0.5 {
        return m * c;
    }
    if u.row0.w < 1.5 {
        return m * (1.0 - c);
    }
    return m + c - m * c;
}

@fragment
fn fs_mask_first(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let p = vec2i(floor(pos.xy));
    return vec4f(combine(u.row2.x, folded_coverage(p)));
}

@fragment
fn fs_mask_fold(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let p = vec2i(floor(pos.xy));
    let m = textureLoad(acc, p, 0).r;
    return vec4f(combine(m, folded_coverage(p)));
}
