// The `lut` stage (6D Decision 7, `stages/lut.rs`, which defines the arithmetic): straight
// colour mapped from the domain to [0, n − 1], trilinear over the 8 corners by explicit
// `textureLoad` (no hardware filtering), mixed with the input by `intensity`, alpha kept.

struct Lut {
    // [min_r, min_g, min_b, intensity]
    lo: vec4f,
    // [scale_r, scale_g, scale_b, n − 1]
    scale: vec4f,
}

@group(0) @binding(0) var<uniform> u: Lut;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var table: texture_3d<f32>;

fn corner(i: vec3i, d: vec3i) -> vec3f {
    return textureLoad(table, i + d, 0).rgb;
}

@fragment
fn fs_lut(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let s = textureLoad(src, vec2i(floor(pos.xy)), 0);
    var c = vec3f(0.0);
    if s.a > 0.0 {
        c = s.rgb / s.a;
    }
    let top = u.scale.w;
    let t = clamp((c - u.lo.xyz) * u.scale.xyz, vec3f(0.0), vec3f(top));
    let i0 = min(floor(t), vec3f(top - 1.0));
    let f = t - i0;
    let i = vec3i(i0);
    let c000 = corner(i, vec3i(0, 0, 0));
    let c100 = corner(i, vec3i(1, 0, 0));
    let c010 = corner(i, vec3i(0, 1, 0));
    let c110 = corner(i, vec3i(1, 1, 0));
    let c001 = corner(i, vec3i(0, 0, 1));
    let c101 = corner(i, vec3i(1, 0, 1));
    let c011 = corner(i, vec3i(0, 1, 1));
    let c111 = corner(i, vec3i(1, 1, 1));
    let x00 = c000 + (c100 - c000) * f.x;
    let x10 = c010 + (c110 - c010) * f.x;
    let x01 = c001 + (c101 - c001) * f.x;
    let x11 = c011 + (c111 - c011) * f.x;
    let y0 = x00 + (x10 - x00) * f.y;
    let y1 = x01 + (x11 - x01) * f.y;
    let v = y0 + (y1 - y0) * f.z;
    let o = c + (v - c) * u.lo.w;
    return vec4f(o * s.a, s.a);
}
