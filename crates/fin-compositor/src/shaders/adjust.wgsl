// An adjustment layer's mix (spec §5.1 step 7; 6D Decision 10, `adjust.rs`): the adjusted copy
// of the accumulation mixed with the accumulation by the layer's weight, per premultiplied,
// display-encoded channel (alpha included): below + w·(adjusted − below). The adjusted copy is
// read texel for texel, or, when its chain ended below the frame's size (a large blur's box
// mip), sampled back bilinearly at the pixel centre. Writes the other ping-pong target.

struct Adjust {
    // The weight, and 1 when the adjusted copy is sampled.
    params: vec4f,
}

@group(0) @binding(0) var<uniform> u: Adjust;
@group(0) @binding(1) var acc: texture_2d<f32>;
@group(0) @binding(2) var adjusted: texture_2d<f32>;
@group(0) @binding(3) var bilinear: sampler;

// The mask's weight per pixel (`fs_adjust_masked`; the matte stage's output at the frame's
// size, `stages/matte.rs`).
@group(0) @binding(4) var mask: texture_2d<f32>;

fn adjusted_at(pos: vec4f, ip: vec2i) -> vec4f {
    if u.params.y > 0.5 {
        let uv = pos.xy / vec2f(textureDimensions(acc));
        return textureSampleLevel(adjusted, bilinear, uv, 0.0);
    }
    return textureLoad(adjusted, ip, 0);
}

@fragment
fn fs_adjust(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let ip = vec2i(floor(pos.xy));
    let below = textureLoad(acc, ip, 0);
    let a = adjusted_at(pos, ip);
    return below + u.params.x * (a - below);
}

// The same mix, its weight times the mask's (6D Decision 10).
@fragment
fn fs_adjust_masked(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let ip = vec2i(floor(pos.xy));
    let below = textureLoad(acc, ip, 0);
    let a = adjusted_at(pos, ip);
    let w = u.params.x * textureLoad(mask, ip, 0).r;
    return below + w * (a - below);
}
