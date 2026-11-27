// Ingest of a premultiplied RGBA8 picture (6D Decision 3), the reference's `reference/rgba.rs`:
// read as code values, an alpha-0 texel is transparent black and colour is clamped to alpha;
// Rec.709 passes through; Display P3 is un-premultiplied (alpha > 0 here), converted to Rec.709
// by `tonemap.wgsl`'s `linear_to_709` (the video path's matrix and compression, from Rust) and
// re-premultiplied. The output is premultiplied, in an `rgba16float` level 0.

struct RgbaIngest {
    // x: 1 to convert from Display P3, 0 to pass through.
    mode: vec4f,
    // The linear-light primaries conversion, row by row; each row's w is that channel's
    // compression threshold.
    gamut0: vec4f,
    gamut1: vec4f,
    gamut2: vec4f,
    // The compression scales, per channel.
    comp: vec4f,
}

@group(0) @binding(0) var<uniform> u: RgbaIngest;
@group(0) @binding(1) var picture: texture_2d<f32>;

@fragment
fn fs_main(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let q = round(textureLoad(picture, vec2i(floor(pos.xy)), 0) * 255.0);
    if q.a <= 0.0 {
        return vec4f(0.0);
    }
    let a = q.a / 255.0;
    let c = min(q.rgb, vec3f(q.a)) / 255.0;
    if u.mode.x < 0.5 {
        return vec4f(c, a);
    }
    let s = c / a;
    let k = Compression(vec3f(u.gamut0.w, u.gamut1.w, u.gamut2.w), u.comp.xyz);
    let lin = vec3f(to_linear(s.r), to_linear(s.g), to_linear(s.b));
    let rgb = linear_to_709(lin, u.gamut0.xyz, u.gamut1.xyz, u.gamut2.xyz, k);
    return vec4f(rgb * a, a);
}

// A straight-alpha picture on the GPU (6F Task 9: a Lottie frame, `TexturePicture` with
// `premultiplied: false`), premultiplied here in float where native premultiplies to 8 bits
// (`round(c·a/255)`, 6F Decision 20: at most 0.5/255 apart, inside T1). An alpha-0 texel is
// transparent black; Display P3 is converted before the premultiply, as `fs_main` converts the
// un-premultiplied colour.
@fragment
fn fs_straight(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let q = round(textureLoad(picture, vec2i(floor(pos.xy)), 0) * 255.0);
    if q.a <= 0.0 {
        return vec4f(0.0);
    }
    let a = q.a / 255.0;
    let s = q.rgb / 255.0;
    if u.mode.x < 0.5 {
        return vec4f(s * a, a);
    }
    let k = Compression(vec3f(u.gamut0.w, u.gamut1.w, u.gamut2.w), u.comp.xyz);
    let lin = vec3f(to_linear(s.r), to_linear(s.g), to_linear(s.b));
    let rgb = linear_to_709(lin, u.gamut0.xyz, u.gamut1.xyz, u.gamut2.xyz, k);
    return vec4f(rgb * a, a);
}
