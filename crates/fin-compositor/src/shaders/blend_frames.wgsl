// Frame blending (6D Decision 26, `blend_frames.rs`): a blended clip's two ingested frames
// (premultiplied, display-encoded `rgba16float`, the same size) mixed texel for texel by the
// second frame's weight, a + w·(b − a) (`blend_frames::mix`, the crossfade's mix). Writes the
// draw's level 0.

struct Blend {
    // The second frame's weight `w`, padded.
    params: vec4f,
}

@group(0) @binding(0) var<uniform> u: Blend;
@group(0) @binding(1) var first: texture_2d<f32>;
@group(0) @binding(2) var second: texture_2d<f32>;

@fragment
fn fs_blend_frames(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let ip = vec2i(floor(pos.xy));
    let a = textureLoad(first, ip, 0);
    let b = textureLoad(second, ip, 0);
    return a + u.params.x * (b - a);
}
