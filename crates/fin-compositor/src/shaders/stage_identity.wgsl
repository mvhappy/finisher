// The no-op stage (tests only, feature `testing`): each texel as it is (the stage ABI of
// `stages/mod.rs`: binding 1 is the picture; it has no uniforms).

@group(0) @binding(1) var src: texture_2d<f32>;

@fragment
fn fs_identity(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    return textureLoad(src, vec2i(floor(pos.xy)), 0);
}
