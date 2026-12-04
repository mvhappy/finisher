// Finisher stage ABI 1: the public prelude of every pack effect, transition and generator
// (plugins spec §10.4; plan 8H Task 3). Frozen: a change to these bytes, to the binding rule
// below or to the header's meaning is `stageAbi: 2`; header additions take reserved bytes only.
//
// The host compiles one module per entry: this prelude, then the entry's bindings, then the
// pack's source, which declares no resource of its own (no binding, storage buffer, atomic or
// derivative). Bindings, all `@group(0)`, in this order:
//   0  `stage: StageBlock`, `var<uniform>`: the header below, then `params`, one `vec4f` per
//      parameter in the entry's declared order (no `params` member when it has none);
//   effects:     1 `input` (the stage's input), 2 `chain` (the chain's input);
//   transitions: 1 `side_a` (the outgoing composite), 2 `side_b` (the incoming one), by role;
//   generators:  no picture input;
//   views:       1 `source` (the frame a pane's view runs over; one `same` pass);
//   then `pass_0`, `pass_1`, …: each pass's output but the last's, a pass reading only earlier
//   ones; then `texture_0` … the static textures, then `asset_0` … the asset inputs, each in
//   declaration order. Every picture is `texture_2d<f32>`, premultiplied linear, read with
//   `textureLoad`; a pass writes premultiplied `rgba16float` at `@location(0)`.

// Binding 0's first 64 bytes. Sizes in texels, times in seconds.
struct StageHeader {
    // The pass's output.
    outSize: vec2f,
    // The pass's input (the frame for a generator's first pass).
    inSize: vec2f,
    // Timeline pixels to the pass's texels.
    axisScale: vec2f,
    // Since the item's start; a transition's since its window's start.
    itemTime: f32,
    // The frame index on the timeline.
    frame: u32,
    // An effect's from its id, a transition's from its id, a generator's its stored seed.
    seed: u32,
    // Over the edit span: `local / duration`; a transition's through its curve.
    progress: f32,
    // The item's edited duration, or the transition window's.
    duration: f32,
    // Content time: a clip's `sourceIn + local × speed`, a graphic's, nested's or generator's
    // `sourceIn + local`, else `itemTime`.
    sourceTime: f32,
    _reserved0: u32,
    _reserved1: u32,
    _reserved2: u32,
    _reserved3: u32,
}

// Straight to premultiplied alpha.
fn fin_premultiply(c: vec4f) -> vec4f {
    return vec4f(c.rgb * c.a, c.a);
}

// Premultiplied to straight alpha; transparent black stays zero.
fn fin_unpremultiply(c: vec4f) -> vec4f {
    if c.a > 0.0 {
        return vec4f(c.rgb / c.a, c.a);
    }
    return vec4f(0.0);
}

// The host's full-screen triangle; a pass's scissor limits it to the pixels it writes.
@vertex
fn fin_stage_vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let x = f32(i32(i & 1u) * 4 - 1);
    let y = f32(i32(i >> 1u) * 4 - 1);
    return vec4f(x, y, 0.0, 1.0);
}
