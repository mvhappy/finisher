// The mask's choke (6D Decision 9, `stages/matte.rs`; the stage ABI of `stages/mod.rs`): one
// axis of a separable min filter of a whole-texel radius on the matte's alpha picture, samples
// outside it clamped to its edge. The reference twin is `reference/matte.rs`'s.

struct Choke {
    // x: the radius in texels (1…64).
    head: vec4f,
}

@group(0) @binding(0) var<uniform> u: Choke;
@group(0) @binding(1) var src: texture_2d<f32>;

fn choke(p: vec2i, d: vec2i) -> vec4f {
    let last = vec2i(textureDimensions(src)) - vec2i(1);
    let n = i32(u.head.x);
    var acc = textureLoad(src, p, 0);
    for (var i = 1; i <= n; i++) {
        let a = textureLoad(src, clamp(p - d * i, vec2i(0), last), 0);
        let b = textureLoad(src, clamp(p + d * i, vec2i(0), last), 0);
        acc = min(acc, min(a, b));
    }
    return acc;
}

@fragment
fn fs_choke_h(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    return choke(vec2i(floor(pos.xy)), vec2i(1, 0));
}

@fragment
fn fs_choke_v(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    return choke(vec2i(floor(pos.xy)), vec2i(0, 1));
}
