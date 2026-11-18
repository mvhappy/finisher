// The mask's matte stage (6D Decision 9, `stages/matte.rs`; the stage ABI of `stages/mod.rs`).
// `fs_matte`: the matte's range-expanded luma read bilinearly at each texel centre through the
// affine map Rust built (texel centre → matte pixel coordinates), written in every channel.
// `fs_matte_apply`: that alpha (choked and feathered by the passes between), clamped, inverted
// when asked, multiplying the stage's input (or written as the adjustment layer's weight).
// The reference twins are `reference/matte.rs`'s.

// One block for both entries (they share the module's bindings). `fs_matte`: row0 = a, b, c
// (mx = a·x + b·y + c), row1 = d, e, f (my = d·x + e·y + f), flags = limited range, centres
// outside the matte read 0. `fs_matte_apply`: row0 = invert, the alpha is sampled (it lies
// below the input's size), weight only (an adjustment layer's mask), the alpha is a part's
// domain; row1 = the domain's texels before the input (x, y), then 1 / 2^k (x, y), k the
// levels the alpha lies below the input; flags unused.
struct Matte {
    row0: vec4f,
    row1: vec4f,
    flags: vec4f,
}

@group(0) @binding(0) var<uniform> u: Matte;
@group(0) @binding(1) var src: texture_2d<f32>;
// The matte's luma (`r8unorm`) for `fs_matte`, the alpha picture for `fs_matte_apply`.
@group(0) @binding(2) var matte: texture_2d<f32>;

// Texel `p` of the matte (clamped to its edge), range-expanded.
fn luma(p: vec2i) -> f32 {
    let last = vec2i(textureDimensions(matte)) - vec2i(1);
    let v = textureLoad(matte, clamp(p, vec2i(0), last), 0).r;
    if u.flags.x > 0.5 {
        return clamp((v * 255.0 - 16.0) / 219.0, 0.0, 1.0);
    }
    return v;
}

@fragment
fn fs_matte(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    // The picture at binding 1 sets the size written; its texels are not read.
    _ = textureDimensions(src);
    let c = floor(pos.xy) + vec2f(0.5);
    let m = vec2f(
        u.row0.x * c.x + u.row0.y * c.y + u.row0.z,
        u.row1.x * c.x + u.row1.y * c.y + u.row1.z,
    );
    let ms = vec2f(textureDimensions(matte));
    if u.flags.y > 0.5 && (m.x < 0.0 || m.y < 0.0 || m.x >= ms.x || m.y >= ms.y) {
        return vec4f(0.0);
    }
    let q = m - vec2f(0.5);
    let q0 = floor(q);
    let t = q - q0;
    let i = vec2i(q0);
    let a = luma(i);
    let b = luma(i + vec2i(1, 0));
    let cc = luma(i + vec2i(0, 1));
    let d = luma(i + vec2i(1, 1));
    let top = a + (b - a) * t.x;
    let bottom = cc + (d - cc) * t.x;
    return vec4f(top + (bottom - top) * t.y);
}

// The alpha at texel `p` of a picture of `size` texels: its own texel, or bilinear at the
// texel centre in the alpha's texel space (clamped to its edge); a part's domain at the
// centre moved by the texels before it, scaled to its level.
fn alpha_at(p: vec2i, size: vec2f) -> f32 {
    if u.row0.w < 0.5 && u.row0.y < 0.5 {
        return textureLoad(matte, p, 0).r;
    }
    let ms = vec2f(textureDimensions(matte));
    let last = vec2i(ms) - vec2i(1);
    var q = (vec2f(p) + vec2f(0.5)) * ms / size - vec2f(0.5);
    if u.row0.w > 0.5 {
        q = ((vec2f(p) + vec2f(0.5)) + u.row1.xy) * u.row1.zw - vec2f(0.5);
    }
    let q0 = floor(q);
    let t = q - q0;
    let i = vec2i(q0);
    let a = textureLoad(matte, clamp(i, vec2i(0), last), 0).r;
    let b = textureLoad(matte, clamp(i + vec2i(1, 0), vec2i(0), last), 0).r;
    let c = textureLoad(matte, clamp(i + vec2i(0, 1), vec2i(0), last), 0).r;
    let d = textureLoad(matte, clamp(i + vec2i(1, 1), vec2i(0), last), 0).r;
    let top = a + (b - a) * t.x;
    let bottom = c + (d - c) * t.x;
    return top + (bottom - top) * t.y;
}

@fragment
fn fs_matte_apply(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let p = vec2i(floor(pos.xy));
    var m = clamp(alpha_at(p, vec2f(textureDimensions(src))), 0.0, 1.0);
    if u.row0.x > 0.5 {
        m = 1.0 - m;
    }
    let s = textureLoad(src, p, 0);
    if u.row0.z > 0.5 {
        return vec4f(m);
    }
    return s * m;
}
