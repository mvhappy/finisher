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

@fragment
fn fs_adjust(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let ip = vec2i(floor(pos.xy));
    let below = textureLoad(acc, ip, 0);
    var a: vec4f;
    if u.params.y > 0.5 {
        let uv = pos.xy / vec2f(textureDimensions(acc));
        a = textureSampleLevel(adjusted, bilinear, uv, 0.0);
    } else {
        a = textureLoad(adjusted, ip, 0);
    }
    return below + u.params.x * (a - below);
}
