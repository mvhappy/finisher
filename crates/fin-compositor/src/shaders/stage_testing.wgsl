// Stages tests use (feature `testing`, `stages/testing.rs`; the stage ABI of `stages/mod.rs`:
// binding 1 is the picture).

struct Nearest {
    // The size this pass writes (its picture's is the texture's).
    written: vec4f,
}

@group(0) @binding(0) var<uniform> u: Nearest;
@group(0) @binding(1) var src: texture_2d<f32>;

// Each texel as it is (no uniforms).
@fragment
fn fs_identity(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    return textureLoad(src, vec2i(floor(pos.xy)), 0);
}

// Texel (⌊x·sw/w⌋, ⌊y·sh/h⌋) of the picture, `w × h` the size written.
@fragment
fn fs_nearest(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let p = vec2i(floor(pos.xy));
    let s = vec2i(textureDimensions(src));
    let t = vec2i(u.written.xy);
    return textureLoad(src, p * s / t, 0);
}
