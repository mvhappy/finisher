//! Stage ABI 1 published (plan 8H Task 3; judge rulings 1 and 9): the frozen prelude reflected
//! through `naga` against the header encoder, and `naga` validation of pack sources with the
//! pass, uniform, texture and pad limits, through manifest validation.

use fin_plugin_api::stage_abi::prelude::{Bound, Picture, StageRole, StageShape, bindings};
use fin_plugin_api::stage_abi::{self, Header, offset};
use naga::{Module, ScalarKind, TypeInner, VectorSize};
use serde_json::{Value, json};

use crate::media_manifest::{EFFECT_WGSL, TRANSITION_WGSL, errors, files, media_ctx, pack, run};
use crate::support::{MemFiles, check_with, set};
use fin_plugin_api::StructuralChecks;

fn shape(role: StageRole, params: usize) -> StageShape {
    StageShape {
        role,
        params,
        passes: 1,
        textures: 0,
        inputs: 0,
    }
}

fn parse(shape: &StageShape) -> Module {
    let (text, _) = stage_abi::prelude::module_source(shape, "");
    naga::front::wgsl::parse_str(&text).unwrap()
}

/// `(name, offset, kind)` of each member of struct `name`, and its size.
fn reflect(m: &Module, name: &str) -> (Vec<(String, u32, &'static str)>, u32) {
    let ty = m
        .types
        .iter()
        .find(|(_, t)| t.name.as_deref() == Some(name))
        .unwrap()
        .1;
    let TypeInner::Struct { members, span } = &ty.inner else {
        panic!("{name} is a struct")
    };
    let kind = |h| match m.types[h].inner {
        TypeInner::Scalar(s) if s.kind == ScalarKind::Float && s.width == 4 => "f32",
        TypeInner::Scalar(s) if s.kind == ScalarKind::Uint && s.width == 4 => "u32",
        TypeInner::Vector {
            size: VectorSize::Bi,
            scalar,
        } if scalar.kind == ScalarKind::Float && scalar.width == 4 => "vec2f",
        TypeInner::Struct { .. } => "struct",
        TypeInner::Array { .. } => "array",
        ref other => panic!("unexpected member type {other:?}"),
    };
    let list = members
        .iter()
        .map(|mb| (mb.name.clone().unwrap(), mb.offset, kind(mb.ty)))
        .collect();
    (list, *span)
}

fn f32_at(b: &[u8], at: u32) -> f32 {
    let at = at as usize;
    f32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

fn u32_at(b: &[u8], at: u32) -> u32 {
    let at = at as usize;
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

fn sample_header() -> Header {
    Header {
        out_size: [1920.0, 1080.0],
        in_size: [960.0, 540.0],
        axis_scale: [0.5, 0.25],
        item_time: 1.5,
        frame: 45,
        seed: 0xdead_beef,
        progress: 0.375,
        duration: 4.0,
        source_time: 12.25,
    }
}

#[test]
fn prelude_header_matches_encode_header() {
    // The prelude's `StageHeader`, laid out by naga, is exactly what `encode_header` writes:
    // every member at its offset, scalar packing, and the reserved members zero up to 64.
    let m = parse(&shape(StageRole::Generator, 0));
    let (members, size) = reflect(&m, stage_abi::prelude::HEADER_STRUCT);
    assert_eq!(size as usize, stage_abi::HEADER_BYTES);
    let want: Vec<(String, u32, &str)> = [
        ("outSize", offset::OUT_SIZE, "vec2f"),
        ("inSize", offset::IN_SIZE, "vec2f"),
        ("axisScale", offset::AXIS_SCALE, "vec2f"),
        ("itemTime", offset::ITEM_TIME, "f32"),
        ("frame", offset::FRAME, "u32"),
        ("seed", offset::SEED, "u32"),
        ("progress", offset::PROGRESS, "f32"),
        ("duration", offset::DURATION, "f32"),
        ("sourceTime", offset::SOURCE_TIME, "f32"),
        ("_reserved0", 48, "u32"),
        ("_reserved1", 52, "u32"),
        ("_reserved2", 56, "u32"),
        ("_reserved3", 60, "u32"),
    ]
    .into_iter()
    .map(|(n, o, k)| (n.to_string(), u32::try_from(o).unwrap(), k))
    .collect();
    assert_eq!(members, want);
    let h = sample_header();
    let bytes = stage_abi::encode_header(&h);
    let f = |name: &str| members.iter().find(|m| m.0 == name).unwrap().1;
    for (name, v) in [
        ("outSize", h.out_size),
        ("inSize", h.in_size),
        ("axisScale", h.axis_scale),
    ] {
        assert_eq!(
            [f32_at(&bytes, f(name)), f32_at(&bytes, f(name) + 4)],
            v,
            "{name}"
        );
    }
    assert_eq!(f32_at(&bytes, f("itemTime")), h.item_time);
    assert_eq!(u32_at(&bytes, f("frame")), h.frame);
    assert_eq!(u32_at(&bytes, f("seed")), h.seed);
    assert_eq!(f32_at(&bytes, f("progress")), h.progress);
    assert_eq!(f32_at(&bytes, f("duration")), h.duration);
    assert_eq!(f32_at(&bytes, f("sourceTime")), h.source_time);
    for r in 0..4 {
        assert_eq!(u32_at(&bytes, f(&format!("_reserved{r}"))), 0);
    }
    // The parameters follow the header at 64 in `vec4f` slots; the block is 64 bytes bare.
    let m = parse(&shape(StageRole::Effect, 3));
    let (block, size) = reflect(&m, "StageBlock");
    assert_eq!(block[0], ("header".into(), 0, "struct"));
    assert_eq!(
        block[1],
        ("params".into(), stage_abi::PARAMS_OFFSET as u32, "array")
    );
    assert_eq!(size, 64 + 3 * 16);
    let (_, bare) = reflect(&parse(&shape(StageRole::Effect, 0)), "StageBlock");
    assert_eq!(bare, 64);
}

#[test]
fn prelude_bytes_frozen() {
    // Stage ABI 1's prelude is frozen with this task: a change to its bytes is `stageAbi: 2`.
    use sha2::{Digest, Sha256};
    let digest: String = Sha256::digest(stage_abi::PRELUDE.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(
        digest,
        "dd88ac292d6d1f9fbe5a1dcea811b52167b4215814200af1ad62730bbb7c1410"
    );
}

#[test]
fn progress_and_duration_follow_seed() {
    // Ruling 1: `progress` at 36 and `duration` at 40, right after `seed`, no padding.
    assert_eq!(offset::PROGRESS, offset::SEED + 4);
    assert_eq!(offset::DURATION, offset::PROGRESS + 4);
    assert_eq!((offset::PROGRESS, offset::DURATION), (36, 40));
    let bytes = stage_abi::encode_header(&sample_header());
    assert_eq!(bytes[36..40], 0.375f32.to_le_bytes());
    assert_eq!(bytes[40..44], 4.0f32.to_le_bytes());
}

#[test]
fn source_time_follows_duration() {
    // Ruling 9: `sourceTime` at 44; 48…63 stay reserved and zero, whatever the values.
    assert_eq!(offset::SOURCE_TIME, 44);
    assert_eq!(offset::RESERVED, 48);
    let bytes = stage_abi::encode_header(&sample_header());
    assert_eq!(bytes[44..48], 12.25f32.to_le_bytes());
    assert!(bytes[48..].iter().all(|b| *b == 0));
}

/// The pack with its effect's WGSL replaced.
fn with_effect_wgsl(src: &str) -> Vec<(String, String)> {
    let f = files().with("shaders/glow.wgsl", src.as_bytes());
    errors(check_with(&pack(), &f, &media_ctx(&StructuralChecks)))
}

const MAIN: &str = "@fragment\nfn main(@builtin(position) p: vec4f) -> @location(0) vec4f {\n    return textureLoad(input, vec2i(p.xy), 0);\n}\n";

#[test]
fn pack_binding_refused() {
    for decl in [
        "@group(0) @binding(9) var extra: texture_2d<f32>;",
        "@group(1) @binding(0) var<uniform> mine: vec4f;",
    ] {
        let errs = with_effect_wgsl(&format!("{decl}\n{MAIN}"));
        assert_eq!(
            errs,
            [("/contributes/effects/0/wgsl".into(), "stageBinding".into())],
            "{decl}"
        );
    }
}

#[test]
fn storage_buffer_refused() {
    let src = format!("@group(0) @binding(7) var<storage, read> data: array<f32>;\n{MAIN}");
    assert_eq!(
        with_effect_wgsl(&src),
        [("/contributes/effects/0/wgsl".into(), "stageBinding".into())]
    );
}

#[test]
fn atomic_refused() {
    let src = format!("var<private> counter: atomic<u32>;\n{MAIN}");
    let errs = check_with(
        &pack(),
        &files().with("shaders/glow.wgsl", src.as_bytes()),
        &media_ctx(&StructuralChecks),
    )
    .unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("stageSource"));
    assert!(errs[0].message.contains("atomic"), "{}", errs[0].message);
}

#[test]
fn derivative_refused() {
    let src = "@fragment\nfn main(@builtin(position) p: vec4f) -> @location(0) vec4f {\n    return vec4f(dpdx(p.x));\n}\n";
    let errs = check_with(
        &pack(),
        &files().with("shaders/glow.wgsl", src.as_bytes()),
        &media_ctx(&StructuralChecks),
    )
    .unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("stageSource"));
    assert!(
        errs[0].message.contains("derivative"),
        "{}",
        errs[0].message
    );
    assert_eq!(errs[0].details["line"], 3);
}

#[test]
fn uniform_block_over_limit_refused() {
    let params: Vec<Value> = (0..=stage_abi::MAX_STAGE_PARAMS)
        .map(|i| json!({ "name": format!("p{i}"), "type": "bool", "default": false }))
        .collect();
    let v = set(pack(), "/contributes/generators/0/params", json!(params));
    assert_eq!(
        errors(run(&v)),
        [(
            "/contributes/generators/0/params".into(),
            "stageUniform".into()
        )]
    );
    let v = set(
        pack(),
        "/contributes/generators/0/params",
        json!(params[..stage_abi::MAX_STAGE_PARAMS]),
    );
    assert!(run(&v).is_ok());
}

/// The effect with `passes` and a source defining `fs_<i>` for each, pass `i` returning what
/// `bodies[i]` reads.
fn effect_passes(passes: Value, bodies: &[&str]) -> Vec<(String, String)> {
    let src: String = bodies
        .iter()
        .enumerate()
        .map(|(i, body)| {
            format!(
                "@fragment\nfn fs_{i}(@builtin(position) p: vec4f) -> @location(0) vec4f {{\n    let at = vec2i(p.xy);\n    return {body};\n}}\n"
            )
        })
        .collect();
    let v = set(pack(), "/contributes/effects/0/passes", passes);
    let f = files().with("shaders/glow.wgsl", src.as_bytes());
    errors(check_with(&v, &f, &media_ctx(&StructuralChecks)))
}

#[test]
fn passes_over_eight_refused() {
    let n = stage_abi::MAX_PASSES + 1;
    let passes: Vec<Value> = (0..n)
        .map(|i| json!({ "entry": format!("fs_{i}") }))
        .collect();
    let bodies = vec!["textureLoad(input, at, 0)"; n];
    assert_eq!(
        effect_passes(json!(passes), &bodies),
        [("/contributes/effects/0/passes".into(), "stagePasses".into())]
    );
    let passes: Vec<Value> = (0..n - 1)
        .map(|i| json!({ "entry": format!("fs_{i}") }))
        .collect();
    assert_eq!(effect_passes(json!(passes), &bodies[..n - 1]), []);
}

#[test]
fn pass_finer_than_input_refused() {
    let passes = json!([
        { "entry": "fs_0", "size": { "level": 1 } },
        { "entry": "fs_1" }
    ]);
    // A `same` pass reading a level-1 pass would upscale.
    assert_eq!(
        effect_passes(
            passes.clone(),
            &["textureLoad(input, at, 0)", "textureLoad(pass_0, at, 0)"]
        ),
        [(
            "/contributes/effects/0/passes/1/size".into(),
            "stagePasses".into()
        )]
    );
    // Reading the stage's input at a coarser level is a box down, allowed; so is a pass at
    // level 2 reading level 1.
    let passes = json!([
        { "entry": "fs_0", "size": { "level": 1 } },
        { "entry": "fs_1", "size": { "level": 2 } }
    ]);
    assert_eq!(
        effect_passes(
            passes,
            &["textureLoad(input, at, 0)", "textureLoad(pass_0, at, 0)"]
        ),
        []
    );
}

#[test]
fn pass_graph_cycle_refused() {
    let passes = json!([{ "entry": "fs_0" }, { "entry": "fs_1" }, { "entry": "fs_2" }]);
    // Pass 0 reads pass 1's output: not an earlier pass.
    assert_eq!(
        effect_passes(
            passes.clone(),
            &[
                "textureLoad(pass_1, at, 0)",
                "textureLoad(pass_0, at, 0)",
                "textureLoad(pass_1, at, 0)"
            ]
        ),
        [(
            "/contributes/effects/0/passes/0".into(),
            "stagePasses".into()
        )]
    );
    // A pass reading itself.
    assert_eq!(
        effect_passes(
            passes.clone(),
            &[
                "textureLoad(input, at, 0)",
                "textureLoad(pass_1, at, 0)",
                "textureLoad(pass_1, at, 0)"
            ]
        ),
        [(
            "/contributes/effects/0/passes/1".into(),
            "stagePasses".into()
        )]
    );
    // An entry the module does not have.
    assert_eq!(
        effect_passes(json!([{ "entry": "nope" }]), &["textureLoad(input, at, 0)"]),
        [(
            "/contributes/effects/0/passes/0/entry".into(),
            "stagePasses".into()
        )]
    );
}

/// A PNG header of `w`×`h` RGBA at `depth` bits (the IHDR is all validation reads).
fn png(w: u32, h: u32, depth: u8) -> Vec<u8> {
    let mut b = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR".to_vec();
    b.extend(w.to_be_bytes());
    b.extend(h.to_be_bytes());
    b.extend([depth, 6, 0, 0, 0, 0, 0, 0, 0]);
    b
}

fn with_textures(list: &[(&str, Vec<u8>)]) -> Vec<(String, String)> {
    let mut f: MemFiles = files();
    let mut entries = Vec::new();
    for (i, (name, bytes)) in list.iter().enumerate() {
        let file = format!("textures/{i}.png");
        f = f.with(&file, bytes);
        entries.push(json!({ "name": name, "file": file }));
    }
    let v = set(pack(), "/contributes/effects/0/textures", json!(entries));
    errors(check_with(&v, &f, &media_ctx(&StructuralChecks)))
}

#[test]
fn static_textures_over_four_or_64mib_refused() {
    let small = || png(256, 256, 8);
    let four: Vec<(&str, Vec<u8>)> = (0..4).map(|_| ("noise", small())).collect();
    assert_eq!(with_textures(&four), []);
    let five: Vec<(&str, Vec<u8>)> = (0..5).map(|_| ("noise", small())).collect();
    assert_eq!(
        with_textures(&five),
        [(
            "/contributes/effects/0/textures".into(),
            "stageTextures".into()
        )]
    );
    // 4,096² at 16 bits is 128 MiB decoded: over the entry's 64 MiB.
    assert_eq!(
        with_textures(&[("big", png(4096, 4096, 16))]),
        [(
            "/contributes/effects/0/textures".into(),
            "stageTextures".into()
        )]
    );
    // 4,096² at 8 bits is exactly 64 MiB: allowed.
    assert_eq!(with_textures(&[("big", png(4096, 4096, 8))]), []);
    for bad in [png(4097, 16, 8), png(16, 16, 4), b"GIF89a".to_vec()] {
        assert_eq!(
            with_textures(&[("bad", bad)]),
            [(
                "/contributes/effects/0/textures/0/file".into(),
                "stageTextures".into()
            )]
        );
    }
}

#[test]
fn pad_over_512_refused() {
    let v = set(
        pack(),
        "/contributes/effects/0/bounds",
        json!({ "pad": 512.0 }),
    );
    assert!(run(&v).is_ok());
    let v = set(
        pack(),
        "/contributes/effects/0/bounds",
        json!({ "pad": 513.0 }),
    );
    assert_eq!(
        errors(run(&v)),
        [(
            "/contributes/effects/0/bounds/pad".into(),
            "stageBounds".into()
        )]
    );
    // A pad parameter's range bounds it; `amount` ranges 0 to 2.
    let v = set(
        pack(),
        "/contributes/effects/0/bounds",
        json!({ "padParam": "amount" }),
    );
    assert!(run(&v).is_ok());
    let v = set(pack(), "/contributes/effects/0/params/0/max", json!(600.0));
    let v = set(
        v,
        "/contributes/effects/0/bounds",
        json!({ "padParam": "amount" }),
    );
    assert_eq!(
        errors(run(&v)),
        [(
            "/contributes/effects/0/bounds/padParam".into(),
            "stageBounds".into()
        )]
    );
}

#[test]
fn transition_reads_a_and_b_by_role() {
    // Bindings 1 and 2 are the outgoing and incoming sides, by role, then the passes.
    let b = bindings(&StageShape {
        role: StageRole::Transition,
        params: 0,
        passes: 2,
        textures: 1,
        inputs: 0,
    });
    let named: Vec<(u32, &str, Bound)> = b
        .iter()
        .map(|b| (b.index, b.name.as_str(), b.bound))
        .collect();
    assert_eq!(
        named,
        [
            (0, "stage", Bound::Block),
            (1, "side_a", Bound::Picture(Picture::SideA)),
            (2, "side_b", Bound::Picture(Picture::SideB)),
            (3, "pass_0", Bound::Pass(0)),
            (4, "texture_0", Bound::Texture(0)),
        ]
    );
    // The dissolve fixture reads both sides; validation reports them per pass.
    let shape = StageShape {
        role: StageRole::Transition,
        params: 0,
        passes: 1,
        textures: 0,
        inputs: 0,
    };
    let decl = [stage_abi::PassDecl {
        entry: "main".into(),
        size: Default::default(),
    }];
    let m = stage_abi::validate_source(&shape, &decl, TRANSITION_WGSL).unwrap();
    assert_eq!(m.reads.len(), 1);
    assert!(m.reads[0].contains(&Bound::Picture(Picture::SideA)));
    assert!(m.reads[0].contains(&Bound::Picture(Picture::SideB)));
    // An effect has no sides: its source cannot name them.
    let v = set(
        pack(),
        "/contributes/effects/0/wgsl",
        json!("shaders/wipe.wgsl"),
    );
    assert_eq!(
        errors(run(&v)),
        [("/contributes/effects/0/wgsl".into(), "stageSource".into())]
    );
    // And the effect fixture reads its input.
    let effect = StageShape {
        role: StageRole::Effect,
        params: 6,
        ..shape
    };
    let m = stage_abi::validate_source(&effect, &decl, EFFECT_WGSL).unwrap();
    assert!(m.reads[0].contains(&Bound::Picture(Picture::Input)));
}

#[test]
fn fin_plugin_validate_prints_naga_span() {
    // An unknown name on line 3, column 12 of the pack's file: the problem names the file, line and
    // column naga reports, relative to the pack's own source (not the prelude).
    let src = "@fragment\nfn main(@builtin(position) p: vec4f) -> @location(0) vec4f {\n    return nope;\n}\n";
    let errs = check_with(
        &pack(),
        &files().with("shaders/glow.wgsl", src.as_bytes()),
        &media_ctx(&StructuralChecks),
    )
    .unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    let e = &errs[0];
    assert_eq!(e.reason(), Some("stageSource"));
    let at = ["file", "line", "column"].map(|k| e.details.get(k).cloned());
    assert_eq!(
        at,
        [
            Some(json!("shaders/glow.wgsl")),
            Some(json!(3)),
            Some(json!(12))
        ],
        "{e:?}"
    );
    assert!(
        e.message.starts_with("shaders/glow.wgsl:3:12: "),
        "{}",
        e.message
    );
    // Not UTF-8: the source rule, with no span.
    let errs = check_with(
        &pack(),
        &files().with("shaders/glow.wgsl", b"\xff\xfe"),
        &media_ctx(&StructuralChecks),
    )
    .unwrap_err();
    assert_eq!(errs[0].reason(), Some("stageSource"));
}
