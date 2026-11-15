// `blur` (6D Decision 8, `stages/blur.rs`; the stage ABI of `stages/mod.rs`): one axis of a
// separable Gaussian on premultiplied values, samples outside the picture clamped to its edge.
// The taps come from Rust (centre first, normalised), so the reference (`reference/blur.rs`)
// takes the same weights in the same order: `centre·w₀ + Σᵢ (left_i + right_i)·wᵢ`.

struct Blur {
    // x: the tap count (1…65).
    head: vec4f,
    taps: array<vec4f, 17>,
}

@group(0) @binding(0) var<uniform> u: Blur;
@group(0) @binding(1) var src: texture_2d<f32>;

fn tap(i: i32) -> f32 {
    return u.taps[i / 4][i % 4];
}

fn blur(p: vec2i, d: vec2i) -> vec4f {
    let last = vec2i(textureDimensions(src)) - vec2i(1);
    let n = i32(u.head.x);
    var acc = textureLoad(src, p, 0) * tap(0);
    for (var i = 1; i < n; i++) {
        let a = textureLoad(src, clamp(p - d * i, vec2i(0), last), 0);
        let b = textureLoad(src, clamp(p + d * i, vec2i(0), last), 0);
        acc += (a + b) * tap(i);
    }
    return acc;
}

@fragment
fn fs_blur_h(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    return blur(vec2i(floor(pos.xy)), vec2i(1, 0));
}

@fragment
fn fs_blur_v(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    return blur(vec2i(floor(pos.xy)), vec2i(0, 1));
}
