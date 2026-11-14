// `colorAdjust` (6D Decision 6): `stages/colour_adjust.rs` defines it and builds the uniforms,
// `reference/colour_adjust.rs` is the twin (the same operations in the same order). On straight
// colour (un-premultiplied, guarded): BT.1886 to linear light, exposure, the white-balance
// gains, saturation about Rec.709 luminance, negatives clamped to 0, re-encoded (values above 1
// kept), contrast about mid-grey in encoded space (clamped at 0, values above 1 kept); alpha
// unchanged, re-premultiplied.

struct ColourAdjust {
    // x: 2^exposure; yzw: the gains of r, g and b.
    gain: vec4f,
    // x: saturation; y: 1 + contrast.
    tone: vec4f,
}

@group(0) @binding(0) var<uniform> u: ColourAdjust;
@group(0) @binding(1) var src: texture_2d<f32>;

@fragment
fn fs_colour_adjust(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let p = textureLoad(src, vec2i(floor(pos.xy)), 0);
    let a = p.a;
    var s = vec3f(0.0);
    if a > 0.0 {
        s = p.rgb / a;
    }
    var l = vec3f(to_linear(s.r), to_linear(s.g), to_linear(s.b));
    l = l * u.gain.x;
    l = l * u.gain.yzw;
    let y = 0.2126 * l.r + 0.7152 * l.g + 0.0722 * l.b;
    l = max(vec3f(y) + (l - vec3f(y)) * u.tone.x, vec3f(0.0));
    let e = vec3f(from_linear(l.r), from_linear(l.g), from_linear(l.b));
    let c = max((e - vec3f(0.5)) * u.tone.y + vec3f(0.5), vec3f(0.0));
    return vec4f(c * a, a);
}
