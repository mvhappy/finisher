//! Stage ABI 1 published (plan 8H Task 3; judge rulings 1 and 9): the frozen prelude reflected
//! through `naga` against the header encoder, and `naga` validation of pack sources with the
//! pass, uniform, texture and pad limits, through manifest validation.

use fin_plugin_api::stage_abi::prelude::{Bound, Picture, StageRole, StageShape, bindings};
use fin_plugin_api::stage_abi::{self, Header, offset};
use naga::{Module, ScalarKind, TypeInner, VectorSize};
use serde_json::{Value, json};

use crate::media_files::{assemble, chunks, header_only, real_png, rgba8};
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
    let small = rgba8(256, 256);
    let four: Vec<(&str, Vec<u8>)> = (0..4).map(|_| ("noise", small.clone())).collect();
    assert_eq!(with_textures(&four), []);
    let five: Vec<(&str, Vec<u8>)> = (0..5).map(|_| ("noise", small.clone())).collect();
    assert_eq!(
        with_textures(&five),
        [(
            "/contributes/effects/0/textures".into(),
            "stageTextures".into()
        )]
    );
    // 4,096² at 16 bits is 128 MiB decoded: over the entry's 64 MiB, refused from its header.
    assert_eq!(
        with_textures(&[("big", header_only(4096, 4096, 16))]),
        [(
            "/contributes/effects/0/textures".into(),
            "stageTextures".into()
        )]
    );
    // Four 2,048² at 8 bits are exactly 64 MiB decoded: allowed.
    let quarter = rgba8(2048, 2048);
    let full: Vec<(&str, Vec<u8>)> = (0..4).map(|_| ("q", quarter.clone())).collect();
    assert_eq!(with_textures(&full), []);
    let four_bit = real_png(16, 16, png::BitDepth::Four, png::ColorType::Grayscale);
    for bad in [header_only(4097, 16, 8), four_bit, b"GIF89a".to_vec()] {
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
fn real_pngs_accepted() {
    use png::{BitDepth, ColorType};
    for (depth, colour) in [
        (BitDepth::Eight, ColorType::Rgba),
        (BitDepth::Eight, ColorType::Rgb),
        (BitDepth::Eight, ColorType::Grayscale),
        (BitDepth::Eight, ColorType::GrayscaleAlpha),
        (BitDepth::Sixteen, ColorType::Rgba),
        (BitDepth::Sixteen, ColorType::Rgb),
    ] {
        let one = real_png(3, 5, depth, colour);
        assert_eq!(with_textures(&[("t", one)]), [], "{depth:?} {colour:?}");
    }
}

#[test]
fn malformed_pngs_refused() {
    let good = rgba8(4, 4);
    let c = chunks(&good);
    let at_file = || {
        vec![(
            "/contributes/effects/0/textures/0/file".to_string(),
            "stageTextures".to_string(),
        )]
    };
    let mut bad_crc = good.clone();
    let n = bad_crc.len();
    bad_crc[n - 13] ^= 1; // the last byte of the IDAT's CRC, before IEND's 12 bytes
    let no_iend = assemble(&c[..c.len() - 1]);
    let mut short_ihdr = c.clone();
    short_ihdr[0].1.truncate(12);
    let mut long_ihdr = c.clone();
    long_ihdr[0].1.push(0);
    let mut bad_filter = c.clone();
    bad_filter[0].1[11] = 1;
    let mut bad_colour = c.clone();
    bad_colour[0].1[9] = 5;
    let mut cut_idat = c.clone();
    let idat = cut_idat.iter().position(|(t, _)| t == b"IDAT").unwrap();
    let len = cut_idat[idat].1.len();
    cut_idat[idat].1.truncate(len / 2);
    let truncated = good[..good.len() - 20].to_vec();
    for (what, bytes) in [
        ("a bad CRC", bad_crc),
        ("no IEND", no_iend),
        ("a 12-byte IHDR", assemble(&short_ihdr)),
        ("a 14-byte IHDR", assemble(&long_ihdr)),
        ("filter method 1", assemble(&bad_filter)),
        ("colour type 5", assemble(&bad_colour)),
        ("a cut IDAT", assemble(&cut_idat)),
        ("a truncated file", truncated),
        ("zero height", header_only(16, 0, 8)),
        ("zero width", header_only(0, 16, 8)),
    ] {
        assert_eq!(with_textures(&[("t", bytes)]), at_file(), "{what}");
    }
}

/// `png` with the CRC of its first `ty` chunk flipped.
fn bad_crc(png: &[u8], ty: &[u8; 4]) -> Vec<u8> {
    let mut b = png.to_vec();
    let mut at = 8;
    loop {
        let len = u32::from_be_bytes(b[at..at + 4].try_into().unwrap()) as usize;
        if &b[at + 4..at + 8] == ty {
            b[at + 8 + len] ^= 0x55;
            return b;
        }
        at += 12 + len;
    }
}

#[test]
fn every_png_checksum_verified() {
    let at_file = || {
        vec![(
            "/contributes/effects/0/textures/0/file".to_string(),
            "stageTextures".to_string(),
        )]
    };
    // An ancillary chunk's CRC: the decoder skips a bad one silently.
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, 4, 4);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.add_text_chunk("Comment".into(), "noise".into()).unwrap();
    let mut w = e.write_header().unwrap();
    w.write_image_data(&[7; 64]).unwrap();
    w.finish().unwrap();
    assert_eq!(with_textures(&[("t", out.clone())]), []);
    assert_eq!(with_textures(&[("t", bad_crc(&out, b"tEXt"))]), at_file());
    // The zlib stream's Adler-32, in a final IDAT of its own: corrupt, then missing.
    let c = chunks(&rgba8(4, 4));
    let idat = c.iter().position(|(t, _)| t == b"IDAT").unwrap();
    let data = c[idat].1.clone();
    let (body, adler) = data.split_at(data.len() - 4);
    let split = |tail: Option<Vec<u8>>| {
        let mut v = c.clone();
        v[idat].1 = body.to_vec();
        if let Some(tail) = tail {
            v.insert(idat + 1, (*b"IDAT", tail));
        }
        assemble(&v)
    };
    assert_eq!(with_textures(&[("t", split(Some(adler.to_vec())))]), []);
    let mut wrong = adler.to_vec();
    wrong[3] ^= 1;
    assert_eq!(with_textures(&[("t", split(Some(wrong)))]), at_file());
    assert_eq!(with_textures(&[("t", split(None))]), at_file());
    // Nothing after IEND.
    let mut trailing = rgba8(4, 4);
    trailing.extend(b"junk");
    assert_eq!(with_textures(&[("t", trailing)]), at_file());
}

/// A `w`×`h` 8-bit RGBA PNG (`adam7`: interlaced) whose IDAT chunks are `idats`, as given.
fn with_idats(w: u32, h: u32, adam7: bool, idats: &[Vec<u8>]) -> Vec<u8> {
    let mut c = chunks(&rgba8(w, h));
    c[0].1[12] = u8::from(adam7);
    c.retain(|(t, _)| t != b"IDAT");
    let end = c.pop().unwrap();
    c.extend(idats.iter().map(|d| (*b"IDAT", d.clone())));
    c.push(end);
    assemble(&c)
}

fn zlib(raw: &[u8]) -> Vec<u8> {
    miniz_oxide::deflate::compress_to_vec_zlib(raw, 6)
}

#[test]
fn png_image_data_is_exactly_the_image() {
    let at_file = || {
        vec![(
            "/contributes/effects/0/textures/0/file".to_string(),
            "stageTextures".to_string(),
        )]
    };
    let ok = |png: Vec<u8>| assert_eq!(with_textures(&[("t", png)]), []);
    let bad =
        |png: Vec<u8>, what: &str| assert_eq!(with_textures(&[("t", png)]), at_file(), "{what}");
    // 1×1 RGBA8: one row of a filter byte and 4 bytes.
    ok(with_idats(1, 1, false, &[zlib(&[0; 5])]));
    // Zero-length IDAT chunks are legal.
    let z = zlib(&[0; 5]);
    let (a, b) = z.split_at(3);
    ok(with_idats(
        1,
        1,
        false,
        &[a.to_vec(), Vec::new(), b.to_vec(), Vec::new()],
    ));
    // Compressed data after the stream's end: a stray byte, split across IDATs; a second stream.
    let mut one_more = z.clone();
    one_more.push(0);
    bad(
        with_idats(1, 1, false, &[one_more, vec![0]]),
        "trailing bytes",
    );
    let mut twice = z.clone();
    twice.extend(&z);
    bad(with_idats(1, 1, false, &[twice]), "a second zlib stream");
    bad(
        with_idats(1, 1, false, &[zlib(&[0; 10])]),
        "a second scanline",
    );
    // Adam7 3×5 RGBA8: passes 1, 3, 4, 5, 6 and 7 (pass 2 is empty) hold 5 + 5 + 10 + 9 + 15 +
    // 26 = 70 filtered bytes.
    ok(with_idats(3, 5, true, &[zlib(&[0; 70])]));
    bad(
        with_idats(3, 5, true, &[zlib(&[0; 71])]),
        "Adam7 plus one byte",
    );
    // The same as one non-interlaced image is 5 × 13 = 65 bytes.
    ok(with_idats(3, 5, false, &[zlib(&[0; 65])]));
    bad(
        with_idats(3, 5, false, &[zlib(&[0; 70])]),
        "Adam7's length, not interlaced",
    );
}

#[test]
fn decoded_bytes_checked() {
    use fin_plugin_api::stage_abi::PngInfo;
    let huge = PngInfo {
        width: u32::MAX,
        height: u32::MAX,
        bit_depth: 16,
    };
    assert_eq!(huge.decoded_bytes(), None);
    let small = PngInfo {
        width: 2048,
        height: 2048,
        bit_depth: 8,
    };
    assert_eq!(small.decoded_bytes(), Some(16 << 20));
}

/// The pack with its effect's `main` declared as `signature` (its body returns `ret`).
fn with_main(signature: &str, ret: &str) -> Vec<(String, String)> {
    with_effect_wgsl(&format!(
        "{signature} {{\n    let c = textureLoad(input, vec2i(0, 0), 0);\n    return {ret};\n}}\n"
    ))
}

#[test]
fn fragment_interface_matches_host_vertex_stage() {
    let at_wgsl = || {
        vec![(
            "/contributes/effects/0/wgsl".to_string(),
            "stageSource".to_string(),
        )]
    };
    // The host's vertex stage gives position only: no @location input.
    for signature in [
        "@fragment\nfn main(@location(0) uv: vec2f) -> @location(0) vec4f",
        "struct In { @builtin(position) p: vec4f, @location(1) uv: vec2f }\n@fragment\nfn main(i: In) -> @location(0) vec4f",
    ] {
        assert_eq!(with_main(signature, "c"), at_wgsl(), "{signature}");
    }
    // One colour target, rgba16float: a vec4<f32> at @location(0) and nothing else.
    for (signature, ret) in [
        ("@fragment\nfn main() -> @location(1) vec4f", "c"),
        ("@fragment\nfn main() -> @location(0) vec4i", "vec4i(c)"),
        ("@fragment\nfn main() -> @location(0) vec4u", "vec4u(c)"),
        ("@fragment\nfn main() -> @location(0) f32", "c.r"),
        ("@fragment\nfn main() -> @location(0) vec3f", "c.rgb"),
        (
            "struct Out { @location(0) c: vec4f, @location(1) d: vec4f }\n@fragment\nfn main() -> Out",
            "Out(c, c)",
        ),
        (
            "struct Out { @location(0) c: vec4f, @builtin(frag_depth) z: f32 }\n@fragment\nfn main() -> Out",
            "Out(c, 0.5)",
        ),
        ("@fragment\nfn main()", ""),
    ] {
        let src = if ret.is_empty() {
            format!("{signature} {{\n    _ = textureLoad(input, vec2i(0, 0), 0);\n}}\n")
        } else {
            String::new()
        };
        let errs = if src.is_empty() {
            with_main(signature, ret)
        } else {
            with_effect_wgsl(&src)
        };
        assert_eq!(errs, at_wgsl(), "{signature}");
    }
    // What the pipeline itself supplies, and a struct output of the one target, are fine.
    for (signature, ret) in [
        (
            "@fragment\nfn main(@builtin(position) p: vec4f, @builtin(front_facing) f: bool) -> @location(0) vec4f",
            "c",
        ),
        ("@fragment\nfn main() -> @location(0) vec4f", "c"),
        (
            "struct Out { @location(0) c: vec4f }\n@fragment\nfn main() -> Out",
            "Out(c)",
        ),
    ] {
        assert_eq!(with_main(signature, ret), [], "{signature}");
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
