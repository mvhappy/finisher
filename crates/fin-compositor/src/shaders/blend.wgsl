// Shader blends (spec §5.1 step 6; 6D Decision 4, `accum.rs`): `multiply`, `overlay`, `darken`
// and `lighten` (every mode under `set_shader_blends`) read the accumulation and the layer's
// scratch target (both premultiplied RGBA) and write the other ping-pong target. Over an opaque
// backdrop: cb·(1 − a) + a·B(cb, cs), `add` as cb + a·cs, alpha 1; otherwise the W3C general
// formula a·(1 − ab)·cs + a·ab·B(Cb, cs) + (1 − a)·cb (`add`: a·cs + cb), alpha a + ab·(1 − a).
// `fs_mix` closes a transition (spec §5.1 step 8, `transition.rs`): the lower side's composite
// (`acc`) and the upper side's (`layer`), both over the same backdrop, mixed by the upper
// side's weight, display-encoded under a crossfade and in premultiplied linear light under a
// dissolve: L = (1 − w)·αlo·lin(Clo) + w·αup·lin(Cup), αm = mix(αlo, αup, w), the texel
// from_linear(L / αm)·αm (0 where αm is 0). `fs_output` converts the accumulation
// for the 8-bit output target.

// The blend mode, per pipeline: 0 normal, 1 multiply, 2 screen, 3 overlay, 4 add, 5 darken,
// 6 lighten.
override MODE: u32 = 0u;

struct Mix {
    // The upper side's weight, and 1 under a dissolve.
    params: vec4f,
}

@group(0) @binding(0) var<uniform> u: Mix;
@group(0) @binding(1) var acc: texture_2d<f32>;
@group(0) @binding(2) var layer: texture_2d<f32>;

// One assignment per case and a single return: with `MODE` substituted, FXC (D3D12) rejects
// returns inside the switch ("X3507: not all control paths return a value").
fn mode_of(cb: f32, cs: f32) -> f32 {
    var r = cs;
    switch MODE {
        case 1u: {
            r = cb * cs;
        }
        case 2u: {
            r = cb + cs - cb * cs;
        }
        case 3u: {
            r = select(1.0 - 2.0 * (1.0 - cb) * (1.0 - cs), 2.0 * cb * cs, cb <= 0.5);
        }
        case 5u: {
            r = min(cb, cs);
        }
        case 6u: {
            r = max(cb, cs);
        }
        default: {}
    }
    return r;
}

fn mix_linear(d: f32, b: f32, w: f32) -> f32 {
    let dl = to_linear(d);
    return from_linear(dl + w * (to_linear(b) - dl));
}

// Straight colour of a premultiplied value (0 where alpha is 0: an explicit branch, no NaN).
fn straight(p: vec4f) -> vec3f {
    if p.a > 0.0 {
        return p.rgb / p.a;
    }
    return vec3f(0.0);
}

@fragment
fn fs_blend(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let ip = vec2i(floor(pos.xy));
    let dst = textureLoad(acc, ip, 0);
    let l = textureLoad(layer, ip, 0);
    let a = l.a;
    // Nothing of the layer here; also the guard of the un-premultiplying division.
    if a <= 0.0 {
        return dst;
    }
    let cs = l.rgb / a;
    let ab = dst.a;
    var out: vec4f;
    if ab >= 1.0 {
        var rgb: vec3f;
        if MODE == 4u {
            rgb = dst.rgb + a * cs;
        } else {
            let b = vec3f(mode_of(dst.r, cs.r), mode_of(dst.g, cs.g), mode_of(dst.b, cs.b));
            rgb = dst.rgb * (1.0 - a) + a * b;
        }
        out = vec4f(rgb, 1.0);
    } else {
        var rgb: vec3f;
        if MODE == 4u {
            rgb = a * cs + dst.rgb;
        } else {
            let cb = straight(dst);
            let b = vec3f(mode_of(cb.r, cs.r), mode_of(cb.g, cs.g), mode_of(cb.b, cs.b));
            rgb = a * (1.0 - ab) * cs + a * ab * b + (1.0 - a) * dst.rgb;
        }
        out = vec4f(rgb, a + ab * (1.0 - a));
    }
    return out;
}

@fragment
fn fs_mix(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let ip = vec2i(floor(pos.xy));
    let lo = textureLoad(acc, ip, 0);
    let up = textureLoad(layer, ip, 0);
    let w = u.params.x;
    if u.params.y > 0.5 {
        // Premultiplied linear light (`accum::mix_linear`, RENDER-5): the straight linear
        // colours lerped by `w·αup / αm`, so each side weighs by its alpha.
        let am = lo.a + w * (up.a - lo.a);
        if am <= 0.0 {
            return vec4f(0.0);
        }
        let wc = select(w * up.a / am, w, lo.a == up.a);
        let d = straight(lo);
        let o = straight(up);
        let c = vec3f(mix_linear(d.r, o.r, wc), mix_linear(d.g, o.g, wc), mix_linear(d.b, o.b, wc));
        return vec4f(c * am, am);
    }
    return lo + w * (up - lo);
}

@fragment
fn fs_output(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let c = textureLoad(acc, vec2i(floor(pos.xy)), 0);
    return clamp(c, vec4f(0.0), vec4f(1.0));
}
