// The stage inputs test stage (feature `testing`, `stages/testing.rs`): the picture at binding
// 1 times a LUT entry (binding 2, a 3D texture) times a matte texel (binding 3).

@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var lut: texture_3d<f32>;
@group(0) @binding(3) var matte: texture_2d<f32>;

@fragment
fn fs_inputs(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let p = vec2i(floor(pos.xy));
    let size = vec2i(textureDimensions(src));
    let n = i32(textureDimensions(lut).x);
    let ms = vec2i(textureDimensions(matte));
    let c = textureLoad(lut, vec3i(p.x % n, p.y % n, (p.x + p.y) % n), 0).rgb;
    let m = textureLoad(matte, p * ms / size, 0).r;
    return textureLoad(src, p, 0) * vec4f(c, 1.0) * m;
}
