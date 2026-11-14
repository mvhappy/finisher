// The picture-input test stage (feature `testing`, `stages/testing.rs`): binding 1 as it is;
// binding 2 (another picture of the chain) is bound and read, and adds nothing.

@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var other: texture_2d<f32>;

@fragment
fn fs_pick(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    return textureLoad(src, vec2i(floor(pos.xy)), 0) + textureLoad(other, vec2i(0), 0) * 0.0;
}
