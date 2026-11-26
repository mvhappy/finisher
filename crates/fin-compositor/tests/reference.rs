//! The CPU reference compositor against its corpus (spec §13.2, T0): every case's output
//! BLAKE3 equals `golden/t0.json` on every OS and on wasm32 (`wasm32-wasip1`); frame ids read
//! from the output equal `frame_at`'s choice; layers it cannot draw are reported.
//!
//! `FIN_BLESS_T0=1` rewrites the goldens (native only) after a `RENDER_VERSION` bump, and refuses
//! moved hashes at the goldens' own version (`FIN_BLESS_T0=same-version` re-blesses a version
//! not yet committed); `FIN_REFERENCE_PNG=<dir>` writes each output as a PNG for inspection.

mod common;

use std::collections::{BTreeMap, HashMap};

use common::pictures::{self, PictureCase, Rasters, image_layer, picture_cases, solid};
use common::{COLOUR_CASES, Case, Patterns, SourceSpec, cases, write_png};
use fin_compositor::{
    LayerIssue, RgbaColour, SourceFrame, SourceProvider, Start, accum, base_box, layer_matrix,
    reference, transform_point,
};
use fin_core::eval::Layer;
use fin_core::{BlendMode, Rational};
use fin_media::colour::tonemap::Conversion;
use fin_media::testing::{Rect, read_id_rgba};
use fin_media::{ColourTags, PixelFormat, RENDER_VERSION, Rotation, Size, display_size};
use serde::Deserialize;
use serde_json::json;

const GOLDEN: &str = include_str!("golden/t0.json");

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Golden {
    render_version: u32,
    hashes: BTreeMap<String, String>,
}

/// Where layer `l` (unrotated) lands in the output: its base box under its transform.
fn landed(c: &Case, l: &Layer, spec: &SourceSpec) -> Rect {
    let res = c.plan.resolution;
    let display = display_size(
        Size::new(spec.pattern.width, spec.pattern.height),
        spec.rotation,
        Rational::from_int(1),
    );
    let m = layer_matrix(
        &l.transform,
        base_box(display, res, l.fit),
        res,
        Rotation::R0,
    );
    let (a, b) = (
        transform_point(&m, [0.0, 0.0]),
        transform_point(&m, [1.0, 1.0]),
    );
    let (sx, sy) = (
        c.out[0] as f64 / res.width as f64,
        c.out[1] as f64 / res.height as f64,
    );
    Rect {
        x: a[0] * sx,
        y: a[1] * sy,
        width: (b[0] - a[0]) * sx,
        height: (b[1] - a[1]) * sy,
    }
}

#[test]
fn corpus_matches_the_t0_goldens_and_frame_ids_read_back() {
    let golden: Golden = serde_json::from_str(GOLDEN).unwrap();
    let mut got = BTreeMap::new();
    for c in cases() {
        let out = Size::new(c.out[0], c.out[1]);
        let mut src = Patterns {
            sources: &c.sources,
            cache: HashMap::new(),
        };
        let r = reference::render(&c.plan, &mut src, out);
        assert_eq!(r.rgba8.len(), (out.width * out.height * 4) as usize);
        assert!(
            r.rgba8.chunks(4).all(|p| p[3] == 255),
            "{}: the frame is opaque",
            c.name
        );
        for item in &c.ids {
            let l = c.plan.layers.iter().find(|l| &l.item == item).unwrap();
            let spec = &c.sources[&l.source.as_ref().unwrap().asset];
            let want = src.index(l).unwrap();
            assert_eq!(
                read_id_rgba(&r.rgba8, out.width, out.height, landed(&c, l, spec)),
                Some(want),
                "{}: frame id of {item}",
                c.name
            );
        }
        if let Ok(dir) = std::env::var("FIN_REFERENCE_PNG") {
            write_png(&dir, &c.name, out, &r.rgba8);
        }
        got.insert(c.name.clone(), blake3::hash(&r.rgba8).to_hex().to_string());
    }
    let bless = std::env::var("FIN_BLESS_T0").ok();
    if let Some(mode) = bless
        .as_deref()
        .filter(|m| *m == "1" || *m == "same-version")
    {
        // A plain bless refuses moved hashes at the golden's own version: bump first.
        if let Err(e) = t0_verdict(&golden, &got, RENDER_VERSION) {
            assert!(
                mode == "same-version" || golden.render_version != RENDER_VERSION,
                "{e}; FIN_BLESS_T0=same-version re-blesses an unreleased version"
            );
        }
        let doc = json!({ "renderVersion": RENDER_VERSION, "hashes": got });
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/t0.json");
        std::fs::write(path, serde_json::to_string_pretty(&doc).unwrap() + "\n").unwrap();
        return;
    }
    if let Err(e) = t0_verdict(&golden, &got, RENDER_VERSION) {
        panic!("{e}");
    }
}

/// The T0 rule (spec §13.4): every hash equals the golden's, and the golden was blessed at
/// `version`. Moved hashes fail whatever the version; a bumped version with unchanged
/// goldens fails until they are re-blessed.
fn t0_verdict(golden: &Golden, got: &BTreeMap<String, String>, version: u32) -> Result<(), String> {
    let changed: Vec<&String> = got
        .iter()
        .filter(|(k, v)| golden.hashes.get(*k) != Some(*v))
        .map(|(k, _)| k)
        .collect();
    let gone: Vec<&String> = golden
        .hashes
        .keys()
        .filter(|k| !got.contains_key(*k))
        .collect();
    if !changed.is_empty() || !gone.is_empty() {
        return Err(format!(
            "T0 hashes changed for {changed:?}, gone {gone:?} (render version {}). If the change is intended, bump \
             RENDER_VERSION (fin-media) and re-bless with FIN_BLESS_T0=1; otherwise the reference drifted",
            golden.render_version
        ));
    }
    if golden.render_version != version {
        return Err(format!(
            "the goldens are at render version {}, RENDER_VERSION is {version}: re-bless the goldens \
             after bumping RENDER_VERSION",
            golden.render_version
        ));
    }
    Ok(())
}

/// A T0 change without a `RENDER_VERSION` bump fails, and so does a bump whose goldens were
/// not re-blessed (spec §13.4). The corpus test applies this rule to the real goldens.
#[test]
fn t0_change_without_bump_fails() {
    let golden = Golden {
        render_version: 2,
        hashes: BTreeMap::from([("a".into(), "1".into()), ("b".into(), "2".into())]),
    };
    let same = golden.hashes.clone();
    assert_eq!(t0_verdict(&golden, &same, 2), Ok(()));
    let mut moved = same.clone();
    moved.insert("b".into(), "3".into());
    let e = t0_verdict(&golden, &moved, 2).unwrap_err();
    assert!(e.contains("bump") && e.contains("[\"b\"]"), "{e}");
    // Bumping alone does not pass: the goldens must be re-blessed at the new version.
    assert!(t0_verdict(&golden, &moved, 3).is_err());
    assert!(
        t0_verdict(&golden, &same, 3)
            .unwrap_err()
            .contains("re-bless")
    );
    // A case that disappears is a change too.
    let mut fewer = same.clone();
    fewer.remove("a");
    assert!(t0_verdict(&golden, &fewer, 2).is_err());
    // The committed goldens are at the current version.
    let committed: Golden = serde_json::from_str(GOLDEN).unwrap();
    assert_eq!(committed.render_version, RENDER_VERSION);
}

/// Wide-gamut SDR and HDR sources (spec §10.1) at `RENDER_VERSION` 2: the gamut compression
/// replaced 6A's hard clip (the BT.2020 case moved off its version-1 hash) and HDR is tone-mapped by
/// the BT.2390 EETF, its source peak from the metadata. Each case's hash is in the goldens.
#[test]
fn wide_gamut_softclip_t0() {
    let golden: Golden = serde_json::from_str(GOLDEN).unwrap();
    const { assert!(RENDER_VERSION >= 2) };
    let all = cases();
    let render = |name: &str| {
        let c = all.iter().find(|c| c.name == name).unwrap();
        reference::render(&c.plan, &mut c.patterns(), c.size()).rgba8
    };
    let mut seen = BTreeMap::new();
    for name in COLOUR_CASES {
        let px = render(name);
        let hash = blake3::hash(&px).to_hex().to_string();
        assert_eq!(golden.hashes.get(name), Some(&hash), "{name}: T0 golden");
        // The pictures are not flat (a broken conversion tends to black or white).
        let levels: std::collections::BTreeSet<u8> = px.chunks(4).map(|p| p[1]).collect();
        assert!(levels.len() > 64, "{name}: {} green levels", levels.len());
        assert!(
            seen.insert(hash, name).is_none(),
            "{name} renders like another case"
        );
    }
    // 6A hard-clipped the BT.2020 case to this hash (render version 1).
    assert_ne!(
        golden.hashes["bt2020-gamut"],
        "6a1bc264337a6e3866920f0c28263e020fe530c47b7db4167cd553292ef2ca79"
    );
}

/// Owner decision 2026-11-09 (spec §10.1): what Rec.709 can show passes through. The Display P3
/// case, tagged Rec.709 instead, renders every neutral pixel (white, the greys, black) to the
/// same bytes.
#[test]
fn wide_gamut_keeps_what_rec709_shows() {
    for name in ["p3-gamut", "bt2020-gamut"] {
        let mut c = cases().into_iter().find(|c| c.name == name).unwrap();
        let wide = reference::render(&c.plan, &mut c.patterns(), c.size()).rgba8;
        for spec in c.sources.values_mut() {
            spec.colour.primaries = fin_media::Primaries::Bt709;
        }
        let narrow = reference::render(&c.plan, &mut c.patterns(), c.size()).rgba8;
        let (mut neutral, mut moved) = (0, 0);
        for (w, n) in wide.chunks(4).zip(narrow.chunks(4)) {
            if n[0] == n[1] && n[1] == n[2] {
                assert_eq!(w, n, "{name}: a neutral pixel moved");
                neutral += 1;
            } else if w != n {
                moved += 1;
            }
        }
        assert!(neutral > 1000, "{name}: {neutral} neutral pixels");
        // The coloured pixels are different colours in the two gamuts, so they differ; the
        // neutral ones are the check (white itself: fin-media's tests/gamut.rs).
        assert!(moved > 0);
    }
}

#[test]
fn layers_it_cannot_draw_are_reported() {
    let c = cases()
        .into_iter()
        .find(|c| c.name == "skips-non-clip-and-effects")
        .unwrap();
    // A layer that is never drawn gets exactly one skip, never its effects' too: an image
    // layer with an effect (a plain `SourceProvider` has no picture for it) and a clip with an
    // effect but no source.
    let mut plan = c.plan.clone();
    // colorAdjust landed (Task 9); a kind no stage knows keeps the drawn-layer skip covered.
    plan.layers[0].effects[0].kind = "glow".into();
    let with_effect = plan.layers[0].clone();
    assert!(!with_effect.effects.is_empty());
    let mut image = with_effect.clone();
    image.item = "img1".into();
    image.kind = fin_core::eval::ItemKind::Image;
    let mut sourceless = with_effect;
    sourceless.item = "c0".into();
    sourceless.source = None;
    plan.layers.extend([image, sourceless]);
    let mut src = Patterns {
        sources: &c.sources,
        cache: HashMap::new(),
    };
    let r = reference::render(&plan, &mut src, Size::new(c.out[0], c.out[1]));
    let got: Vec<(&str, &str, serde_json::Value)> = r
        .skipped
        .iter()
        .map(|s| (s.item.as_str(), s.code.as_str(), s.details.clone()))
        .collect();
    assert_eq!(
        got,
        [
            (
                "c1",
                "LAYER_UNAVAILABLE",
                json!({ "reason": "notYet", "effect": "fx1", "effectKind": "glow" })
            ),
            ("cap1", "LAYER_UNAVAILABLE", json!({ "reason": "notYet" })),
            ("c9", "ORIGINALS_MISSING", json!({ "asset": "missing" })),
            ("img1", "LAYER_UNAVAILABLE", json!({ "reason": "notYet" })),
            ("c0", "LAYER_UNAVAILABLE", json!({ "reason": "noSource" })),
        ]
    );
    // The clip with an effect is still drawn: the frame is not black.
    assert!(r.rgba8.chunks(4).any(|p| p[0] > 40));
}

#[test]
fn transitions_at_their_ends_equal_the_single_layers() {
    let all = cases();
    let by = |n: &str| all.iter().find(|c| c.name == n).unwrap();
    let render = |c: &Case| {
        let mut src = Patterns {
            sources: &c.sources,
            cache: HashMap::new(),
        };
        reference::render(&c.plan, &mut src, Size::new(c.out[0], c.out[1])).rgba8
    };
    // Progress 0 shows only the outgoing layer; crossfade and dissolve agree there and at 1.
    assert_eq!(render(by("crossfade-0.0")), render(by("dissolve-0.0")));
    assert_eq!(render(by("crossfade-1.0")), render(by("dissolve-1.0")));
    assert_ne!(
        render(by("crossfade-0.5")),
        render(by("dissolve-0.5")),
        "the two looks differ mid-way"
    );
}

/// A provider of one fixed picture.
struct Fixed {
    format: PixelFormat,
    planes: [Vec<u8>; 3],
    size: Size,
}

impl SourceProvider for Fixed {
    fn frame(&mut self, _: &Layer) -> Result<SourceFrame<'_>, LayerIssue> {
        Ok(SourceFrame {
            format: self.format,
            size: self.size,
            planes: [&self.planes[0], &self.planes[1], &self.planes[2]],
            strides: [
                self.size.width as usize,
                self.size.width.div_ceil(2) as usize,
                self.size.width.div_ceil(2) as usize,
            ],
            colour: ColourTags::BT709,
            hdr: None,
            rotation: Rotation::R0,
            pixel_aspect: Rational::from_int(1),
            display: None,
        })
    }
}

/// Review item 8: pictures the reference cannot read (other formats, a monochrome picture
/// with empty chroma, planes shorter than their size) are skipped, never a panic.
#[test]
fn unreadable_pictures_are_skipped_not_a_panic() {
    let c = cases()
        .into_iter()
        .find(|c| c.name == "single-clip")
        .unwrap();
    let size = Size::new(320, 180);
    for (format, planes) in [
        (
            PixelFormat::I444,
            [
                vec![0; 320 * 180],
                vec![128; 320 * 180],
                vec![128; 320 * 180],
            ],
        ),
        (
            PixelFormat::I420p10,
            [
                vec![0; 2 * 320 * 180],
                vec![0; 2 * 160 * 90],
                vec![0; 2 * 160 * 90],
            ],
        ),
        (PixelFormat::I420, [vec![0; 320 * 180], vec![], vec![]]),
        (
            PixelFormat::I420,
            [vec![0; 10], vec![128; 160 * 90], vec![128; 160 * 90]],
        ),
    ] {
        let r = reference::render(
            &c.plan,
            &mut Fixed {
                format,
                planes,
                size,
            },
            size,
        );
        assert_eq!(r.skipped.len(), 1, "{format:?}");
        assert_eq!(r.skipped[0].code, "UNSUPPORTED_PIXEL_FORMAT");
        assert!(
            r.rgba8.chunks(4).all(|p| p[..3] == [0, 0, 0]),
            "nothing drawn"
        );
    }
}

// 6D Task 2: premultiplied RGBA pictures and accumulation.

const PICTURES: &str = include_str!("golden/pictures.json");

/// 6A's T0 hashes, frozen: `golden/t0.json` as it was before 6D (render version 2), never
/// re-blessed. Premultiplied accumulation over the opaque frame keeps every one of them except
/// [`MOVED_FROM_6A`].
const FROZEN_6A_T0: &str = include_str!("golden/t0-6a-frozen.json");

/// The 6A cases 6D moves on purpose, with the hashes they move to, and why. Every other case
/// keeps its frozen 6A hash: the window's ends (`*-0.0`, `*-1.0`) draw one side alone, and two
/// opaque clips under a linear curve (`crossfade-0.5`, `dissolve-0.5`) are the lerp 6A drew
/// (for an opaque full-frame incoming clip the pro dissolve is 6A's mix, to the bit).
const MOVED_FROM_6A: [(&str, &str, &str); 1] = [(
    "crossfade-equal-power",
    "020c8efca37c86eb099945a290342c9425ed6930865987f9e38b85fe5beae06f",
    PRO_DISSOLVE,
)];

const PRO_DISSOLVE: &str =
    "6D owner decision 2026-11-15: pro dissolve (shared backdrop, weights sum to 1, ease)";

/// Every existing T0 golden, re-rendered through the premultiplied RGBA accumulator from an
/// opaque black start: the same bytes (the opaque-backdrop branch keeps 6A's operation order),
/// and every 6A hash kept but the ones [`MOVED_FROM_6A`] pins.
#[test]
fn opaque_backdrop_hashes_unchanged() {
    let golden: Golden = serde_json::from_str(GOLDEN).unwrap();
    for c in cases() {
        let a = reference::render(&c.plan, &mut c.patterns(), c.size()).rgba8;
        let b =
            reference::render_with(&c.plan, &mut c.patterns(), c.size(), Start::OpaqueBlack).rgba8;
        assert_eq!(a, b, "{}: render is the opaque start", c.name);
        let hash = blake3::hash(&a).to_hex().to_string();
        assert_eq!(golden.hashes.get(&c.name), Some(&hash), "{}", c.name);
    }
    // Re-blessing `t0.json` cannot hide a change: its hashes are 6A's, the version moved, and
    // only the cases pinned here (each with its reason) moved with it.
    let frozen: Golden = serde_json::from_str(FROZEN_6A_T0).unwrap();
    assert_eq!(frozen.render_version, 2);
    let mut want = frozen.hashes.clone();
    for (name, hash, why) in MOVED_FROM_6A {
        let was = want.insert(name.to_string(), hash.to_string());
        assert!(
            was.is_some_and(|w| w != hash),
            "{name}: a 6A case whose hash moved ({why})"
        );
    }
    assert_eq!(
        golden.hashes, want,
        "t0.json differs from 6A's frozen hashes and the moves pinned in MOVED_FROM_6A"
    );
}

/// The W3C general formula (6D Decision 4) by hand: `Cs = 0.25`, `Cb = 0.75`, `αs = 0.5`
/// (every value exact in binary). Over `αb = 0` every mode is the source alone; over
/// `αb = 0.5`, `co = 0.25 + 0.25·B`; `add` is `αs·Cs + cb`; `αo = αs + αb·(1 − αs)`.
#[test]
fn transparent_backdrop_general_formula() {
    let (cs, cb, a) = (0.25f32, 0.75f32, 0.5f32);
    // B(cb, cs) per mode, and the premultiplied result over αb = 0.5.
    let want = [
        (BlendMode::Normal, 0.25, 0.3125),
        (BlendMode::Multiply, 0.1875, 0.296875),
        (BlendMode::Screen, 0.8125, 0.453125),
        (BlendMode::Overlay, 0.625, 0.40625),
        (BlendMode::Darken, 0.25, 0.3125),
        (BlendMode::Lighten, 0.75, 0.4375),
        (BlendMode::Add, 1.0, 0.5),
    ];
    for (m, b, half) in want {
        let clear = accum::composite(m, [0.0; 4], [cs; 3], a);
        assert_eq!(clear, [0.125, 0.125, 0.125, 0.5], "{m:?} over αb = 0");
        let dst = [cb * 0.5, cb * 0.5, cb * 0.5, 0.5];
        let got = accum::composite(m, dst, [cs; 3], a);
        assert_eq!(got, [half, half, half, 0.75], "{m:?} over αb = 0.5");
        // Opaque: 6A's `cb·(1 − a) + a·B` (`add`: `cb + a·cs`), alpha 1.
        let opaque = accum::composite(m, [cb, cb, cb, 1.0], [cs; 3], a);
        let b6a = match m {
            BlendMode::Add => cb + a * cs,
            _ => cb * (1.0 - a) + a * b,
        };
        assert_eq!(opaque, [b6a, b6a, b6a, 1.0], "{m:?} over αb = 1");
    }
    // A darker backdrop with distinct channels (`Cb = (0.25, 0.125, 0.375)`, so overlay takes
    // its `cb ≤ 0.5` branch) under distinct source channels `Cs = (0.5, 0.75, 0.25)`, both at
    // α = 0.5: `co = 0.25·Cs + 0.25·B + 0.25·Cb` per channel, `add` `0.5·Cs + 0.5·Cb`.
    let (cb2, cs2) = ([0.25f32, 0.125, 0.375], [0.5f32, 0.75, 0.25]);
    let dst2 = [cb2[0] * 0.5, cb2[1] * 0.5, cb2[2] * 0.5, 0.5];
    let want2: [(BlendMode, [f32; 3]); 7] = [
        (BlendMode::Normal, [0.3125, 0.40625, 0.21875]),
        (BlendMode::Multiply, [0.21875, 0.2421875, 0.1796875]),
        (BlendMode::Screen, [0.34375, 0.4140625, 0.2890625]),
        (BlendMode::Overlay, [0.25, 0.265625, 0.203125]),
        (BlendMode::Darken, [0.25, 0.25, 0.21875]),
        (BlendMode::Lighten, [0.3125, 0.40625, 0.25]),
        (BlendMode::Add, [0.375, 0.4375, 0.3125]),
    ];
    for (m, [r, g, b]) in want2 {
        let got = accum::composite(m, dst2, cs2, 0.5);
        assert_eq!(got, [r, g, b, 0.75], "{m:?} over Cb ≈ 0.25");
    }
    // Nothing of the source keeps the backdrop exactly, transparent or not.
    for dst in [[0.0; 4], [0.1, 0.2, 0.3, 0.4], [0.5, 0.25, 0.0, 1.0]] {
        for m in common::pictures::MODES {
            assert_eq!(accum::composite(m, dst, [0.9, 0.1, 0.4], 0.0), dst, "{m:?}");
        }
    }
}

/// Over an opaque backdrop the accumulator is 6A's blend to the bit, not the general formula
/// with `αb = 1` substituted (which rounds differently in `f32`): every mode on a grid of
/// backdrops, sources and alphas that are not exact in binary.
#[test]
fn opaque_backdrop_is_6a_bit_exact() {
    let mode_6a = |m: BlendMode, cb: f32, cs: f32| match m {
        BlendMode::Normal => cs,
        BlendMode::Multiply => cb * cs,
        BlendMode::Screen => cb + cs - cb * cs,
        BlendMode::Overlay if cb <= 0.5 => 2.0 * cb * cs,
        BlendMode::Overlay => 1.0 - 2.0 * (1.0 - cb) * (1.0 - cs),
        BlendMode::Darken => cb.min(cs),
        BlendMode::Lighten => cb.max(cs),
        BlendMode::Add => cb + cs,
    };
    let grid: Vec<f32> = (0..=13).map(|i| i as f32 / 13.0).collect();
    for m in common::pictures::MODES {
        for &cb in &grid {
            for &cs in &grid {
                for &a in &grid {
                    let want = match m {
                        BlendMode::Add => cb + a * cs,
                        _ => cb * (1.0 - a) + a * mode_6a(m, cb, cs),
                    };
                    let got = accum::composite(m, [cb, cb, cb, 1.0], [cs; 3], a);
                    assert_eq!(
                        got.map(f32::to_bits),
                        [want, want, want, 1.0].map(f32::to_bits),
                        "{m:?} cb {cb} cs {cs} a {a}"
                    );
                }
            }
        }
    }
}

fn render_case(c: &PictureCase) -> fin_compositor::RenderOutput {
    reference::render_with(&c.plan, &mut c.rasters.clone(), c.out, c.start)
}

fn picture_case(name: &str) -> PictureCase {
    picture_cases()
        .into_iter()
        .find(|c| c.name == name)
        .unwrap()
}

/// The picture cases' T0 hashes (`golden/pictures.json`, blessed with the corpus by
/// `FIN_BLESS_T0`).
#[test]
fn picture_cases_match_their_t0_goldens() {
    let golden: Golden = serde_json::from_str(PICTURES).unwrap();
    let got: BTreeMap<String, String> = picture_cases()
        .iter()
        .map(|c| {
            let r = render_case(c);
            assert!(r.skipped.is_empty(), "{}: {:?}", c.name, r.skipped);
            if let Ok(dir) = std::env::var("FIN_REFERENCE_PNG") {
                write_png(&dir, &c.name, c.out, &r.rgba8);
            }
            (c.name.clone(), blake3::hash(&r.rgba8).to_hex().to_string())
        })
        .collect();
    if matches!(
        std::env::var("FIN_BLESS_T0").as_deref(),
        Ok("1" | "same-version")
    ) {
        let doc = json!({ "renderVersion": RENDER_VERSION, "hashes": got });
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/pictures.json");
        std::fs::write(path, serde_json::to_string_pretty(&doc).unwrap() + "\n").unwrap();
        return;
    }
    if let Err(e) = t0_verdict(&golden, &got, RENDER_VERSION) {
        panic!("{e}");
    }
}

/// A half-transparent red square minified by 0.37 (mip level ≈ 1.43): premultiplied mips and
/// sampling never darken its edge, so every pixel of the transparent-start render has red
/// equal to alpha and no green or blue, edges included.
#[test]
fn rgba_picture_premultiplied_edges() {
    let c = picture_case("rgba-edges-transparent");
    let r = render_case(&c);
    let mut edge = 0;
    for p in r.rgba8.chunks(4) {
        assert_eq!((p[0], p[1], p[2]), (p[3], 0, 0), "a dark fringe: {p:?}");
        if p[3] > 0 && p[3] < 128 {
            edge += 1;
        }
    }
    assert!(edge > 20, "{edge} edge pixels");
    assert!(
        r.rgba8.chunks(4).any(|p| p[3] == 128),
        "the inside is drawn"
    );
    // Over the opaque frame the square is (128, 0, 0) inside and the frame stays opaque.
    let r = render_case(&picture_case("rgba-edges-over-black"));
    assert!(
        r.rgba8
            .chunks(4)
            .all(|p| p[3] == 255 && p[1] == 0 && p[2] == 0)
    );
    assert!(r.rgba8.chunks(4).any(|p| p[0] == 128));
}

/// The 2×2 box of `[1, 0, 0, 1]` and `[0, 0, 0, 0]` texels is `[0.5, 0, 0, 0.5]`: a 2×2
/// picture (left column opaque red, right column transparent) drawn into a 1×1 frame samples
/// its 1×1 level alone.
#[test]
fn premultiplied_mip_of_transparent_texels() {
    let mut red = solid(2, 2, [255, 0, 0, 255], RgbaColour::Rec709Encoded);
    for i in [1, 3] {
        red.data[i * 4..i * 4 + 4].copy_from_slice(&[0, 0, 0, 0]);
    }
    let p = pictures::plan(
        1,
        1,
        vec![image_layer(
            "i1",
            "r",
            BlendMode::Normal,
            1.0,
            1.0,
            [0.0, 0.0],
        )],
    );
    let mut src = Rasters(BTreeMap::from([("r".into(), red)]));
    let r = reference::render_with(&p, &mut src, Size::new(1, 1), Start::Transparent);
    // 0.5 · 255 = 127.5, rounded half to even. Averaging straight colour would give 64.
    assert_eq!(r.rgba8, [128, 0, 0, 128]);
}

/// A Display P3 picture's colour goes through the video path's conversion
/// (`Conversion::for_source` of P3-tagged tags): P3 red lands where a P3 video's red does, and
/// a half-transparent texel converts its straight colour.
#[test]
fn display_p3_rgba_converted() {
    let tags = ColourTags {
        primaries: fin_media::Primaries::DisplayP3,
        ..ColourTags::BT709
    };
    let video = Conversion::for_source(&tags, None).apply([1.0, 0.0, 0.0]);
    assert_ne!(video, [1.0, 0.0, 0.0], "P3 red is outside Rec.709");
    let want: Vec<u8> = video
        .iter()
        .map(|c| fin_compositor::scale::code8(*c))
        .collect();
    for (texel, alpha) in [([255, 0, 0, 255], 255), ([128, 0, 0, 128], 128)] {
        let p = pictures::plan(
            4,
            4,
            vec![image_layer(
                "i1",
                "p3",
                BlendMode::Normal,
                1.0,
                1.0,
                [0.0, 0.0],
            )],
        );
        let mut src = Rasters(BTreeMap::from([(
            "p3".into(),
            solid(4, 4, texel, RgbaColour::DisplayP3Encoded),
        )]));
        let r = reference::render_with(&p, &mut src, Size::new(4, 4), Start::Transparent);
        for px in r.rgba8.chunks(4) {
            assert_eq!(px[3], alpha);
            let a = f32::from(alpha) / 255.0;
            for k in 0..3 {
                let premultiplied = fin_compositor::scale::code8(video[k] * a);
                assert_eq!(px[k], premultiplied, "{texel:?} channel {k}");
            }
        }
        if alpha == 255 {
            assert_eq!(&r.rgba8[..3], &want[..]);
        }
    }
}

/// Alpha-0 texels (with colour left in them, in Display P3, which un-premultiplies) render
/// nothing and never a NaN (the reference asserts finite values in debug builds).
#[test]
fn unpremultiply_guard_no_nan() {
    let c = picture_case("rgba-alpha-zero");
    let r = render_case(&c);
    assert!(r.rgba8.iter().all(|&b| b == 0), "{:?}", &r.rgba8[..16]);
    for m in common::pictures::MODES {
        let got = accum::composite(m, [0.0; 4], [0.0; 3], 0.0);
        assert!(
            got.iter().all(|v| v.is_finite()) && got == [0.0; 4],
            "{m:?}"
        );
    }
}

/// Image layers ask the provider for a picture; a 6A `SourceProvider` (through the adapter)
/// answers `LAYER_UNAVAILABLE {reason: notYet}` for them and is never asked for a frame.
#[test]
fn image_layers_ask_for_a_picture() {
    struct Clips(u32);
    impl SourceProvider for Clips {
        fn frame(&mut self, _: &Layer) -> Result<SourceFrame<'_>, LayerIssue> {
            self.0 += 1;
            Err(LayerIssue {
                code: "ORIGINALS_MISSING".into(),
                details: json!({}),
            })
        }
    }
    let p = pictures::plan(
        8,
        8,
        vec![image_layer(
            "i1",
            "x",
            BlendMode::Normal,
            1.0,
            1.0,
            [0.0, 0.0],
        )],
    );
    let mut src = Clips(0);
    let r = reference::render(&p, &mut src, Size::new(8, 8));
    assert_eq!(src.0, 0);
    assert_eq!(r.skipped.len(), 1);
    assert_eq!(
        (r.skipped[0].code.as_str(), &r.skipped[0].details),
        ("LAYER_UNAVAILABLE", &json!({ "reason": "notYet" }))
    );
    // A provider of pictures draws it.
    let mut rasters = Rasters(BTreeMap::from([(
        "x".into(),
        solid(8, 8, [10, 200, 30, 255], RgbaColour::Rec709Encoded),
    )]));
    let r = reference::render(&p, &mut rasters, Size::new(8, 8));
    assert!(r.skipped.is_empty());
    assert!(r.rgba8.chunks(4).all(|px| px == [10, 200, 30, 255]));
}

/// 6D renders what 6A could not (effects, masks, nested groups, images, SVG, Lottie,
/// captions): render version 3; the alpha-weighted `dissolve` (RENDER-5): 4; `COLR` emoji (#203): 5.
#[test]
fn render_version_is_five() {
    assert_eq!(RENDER_VERSION, 5);
    let committed: Golden = serde_json::from_str(PICTURES).unwrap();
    assert_eq!(committed.render_version, RENDER_VERSION);
}

/// 6D Task 8: a 4:3 picture with `fit: cover` in a 9:16 frame fills it (every pixel opaque,
/// the picture's centre columns cropped by the frame), `none` shows it at one texel per pixel
/// (its middle 36 of 48 columns), and both are pinned by their T0 goldens.
#[test]
fn fit_cover_reference_t0() {
    let golden: Golden = serde_json::from_str(PICTURES).unwrap();
    let cover = render_case(&picture_case("fit-cover"));
    assert!(cover.skipped.is_empty(), "{:?}", cover.skipped);
    assert!(cover.rgba8.chunks(4).all(|p| p[3] == 255), "bars left");
    // Red grows with the source column. 48 × 36 covering 36 × 64 scales by 64 / 36 = 1.778 to
    // 85.33 wide at x = −24.67, so the frame's left edge shows source column ≈ 13.9 and its
    // right edge ≈ 34.1: the overflow is cropped, neither the picture's first nor last column.
    let red = |x: usize, y: usize| cover.rgba8[(y * 36 + x) * 4];
    let (width, left) = (48.0 * 64.0 / 36.0, (36.0 - 48.0 * 64.0 / 36.0) / 2.0);
    // The ramp's red at a texel-space column (centres at k + ½), bilinear between columns.
    let ramp = |c: f64| {
        let k = (c - 0.5).floor().clamp(0.0, 46.0);
        let f = (c - 0.5 - k).clamp(0.0, 1.0);
        let v = |i: f64| f64::from(i as u32 * 255 / 47);
        v(k) * (1.0 - f) + v(k + 1.0) * f
    };
    for x in [0, 35] {
        let column = (x as f64 + 0.5 - left) / width * 48.0;
        let want = ramp(column);
        let got = f64::from(red(x, 32));
        assert!(
            (got - want).abs() <= 2.0,
            "x = {x}: red {got}, want {want:.1}"
        );
    }
    let none = render_case(&picture_case("fit-none"));
    // Unscaled, the 36-row picture leaves bars: the top row is transparent.
    let at = |x: usize, y: usize| &none.rgba8[(y * 36 + x) * 4..][..4];
    assert_eq!(at(0, 0)[3], 0, "above the 36-row picture");
    assert_eq!(at(0, 32)[3], 255);
    // 1:1 and centred: output x = 0 is source column 6 of 48 (red 6 * 255 / 47 = 32).
    assert_eq!(at(0, 32)[0], 32);
    for name in ["fit-cover", "fit-none"] {
        let r = render_case(&picture_case(name));
        assert_eq!(
            golden.hashes.get(name),
            Some(&blake3::hash(&r.rgba8).to_hex().to_string()),
            "{name}"
        );
    }
}

// 6D owner decision 2026-11-15: the pro dissolve (both sides over one backdrop, weights that
// sum to 1, an eased curve).

/// The video weights: the incoming side `s(p)`, `p` linear and smoothstep `3p² − 2p³` under
/// `equalPower` (true equal power is audio's only), the outgoing side `1 − s(p)`; they sum to 1,
/// `s` is 0 at 0, ½ at ½, 1 at 1, and never decreases.
#[test]
fn transition_weights_sum_to_one_and_ease() {
    use common::transitions::{CURVES, ease, transition};
    use fin_compositor::placement::weight;

    let w = |curve, p, role| f64::from(weight(&transition("crossfade", curve, p, role)));
    for curve in CURVES {
        assert_eq!(w(curve, 0.0, "in"), 0.0, "{curve}: s(0)");
        assert_eq!(w(curve, 0.5, "in"), 0.5, "{curve}: s(0.5)");
        assert_eq!(w(curve, 1.0, "in"), 1.0, "{curve}: s(1)");
        assert_eq!(w(curve, 0.0, "out"), 1.0, "{curve}: 1 − s(0)");
        assert_eq!(w(curve, 1.0, "out"), 0.0, "{curve}: 1 − s(1)");
        let mut last = 0.0;
        for k in 0..=1000 {
            let p = f64::from(k) / 1000.0;
            let (o, i) = (w(curve, p, "out"), w(curve, p, "in"));
            assert!((i - ease(curve, p)).abs() < 1e-6, "{curve} at {p}: {i}");
            assert!((o + i - 1.0).abs() < 1e-6, "{curve} at {p}: {o} + {i}");
            assert!(i >= last, "{curve} at {p}: monotone");
            last = i;
        }
    }
}

/// Two opaque clips never dip: at `p = 0.5` under both curves the frame is the mean of A and B
/// (the weights sum to 1), and at every `p` inside the window it is the lerp
/// `(1 − s)·A + s·B`, encoded for `crossfade`, in linear light for `dissolve`. The window's
/// start is A alone, bit-exact, its end within T1 of B alone.
#[test]
fn opaque_clips_never_dip() {
    use common::transitions::{CURVES, END, KINDS, MID, SIZE, a_to_b, every_pixel, expected};
    use common::transitions::{only, rasters};
    use fin_compositor::compare::{passes, t1};

    let render = |p: &fin_core::eval::FramePlan| {
        let r = reference::render(p, &mut rasters(), SIZE);
        assert!(r.skipped.is_empty(), "{:?}", r.skipped);
        r.rgba8
    };
    let (a, b) = (render(&only("a")), render(&only("b")));
    for kind in KINDS {
        let half = expected(kind, "linear", 0.5);
        for curve in CURVES {
            let case = format!("{kind} {curve}");
            assert_eq!(render(&a_to_b(kind, curve, 0.0)), a, "{case}: A at 0");
            let m = t1(&render(&a_to_b(kind, curve, END)), &b);
            assert!(passes(&m), "{case}: B at the end: {m:?}");
            if let Err(got) = every_pixel(&render(&a_to_b(kind, curve, 0.5)), half, 1) {
                panic!("{case} at 0.5: {got:?}, want the mean {half:?} (no dip)");
            }
            for p in MID {
                let want = expected(kind, curve, p);
                if let Err(got) = every_pixel(&render(&a_to_b(kind, curve, p)), want, 1) {
                    panic!("{case} at {p}: {got:?}, want {want:?}");
                }
            }
        }
    }
}

/// Every stack (partly transparent and small sides over a non-black backdrop, a layer between
/// the two sides, the incoming side below the outgoing one, a lone side) is
/// `(1 − s)·A′ + s·B′`, `A′` the frame without the incoming side and `B′` the frame without the
/// outgoing one; at progress 0 and 1 it is `A′` and `B′` bit-exact.
#[test]
fn transitions_mix_both_sides_over_one_backdrop() {
    use common::transitions::{SIZE, first_off, mix, pro_cases, rasters};

    let render = |p: &fin_core::eval::FramePlan| {
        let r = reference::render(p, &mut rasters(), SIZE);
        assert!(r.skipped.is_empty(), "{:?}", r.skipped);
        r.rgba8
    };
    for c in pro_cases(&[0.0, 0.25, 0.5, 0.75, 1.0]) {
        let (got, a, b) = (render(&c.plan), render(&c.a), render(&c.b));
        match c.p {
            0.0 => assert_eq!(got, a, "{}: A′ at 0", c.name),
            1.0 => assert_eq!(got, b, "{}: B′ at 1", c.name),
            _ => {
                let want = mix(c.kind, &a, &b, c.w());
                let tol = if c.kind == "dissolve" { 2 } else { 1 };
                if let Some(off) = first_off(&got, &want, tol) {
                    panic!(
                        "{}: texel {} is {:?}, want {:?}",
                        c.name, off.0, off.1, off.2
                    );
                }
            }
        }
    }
}

/// Arch D47 (#314): a pack transition is not drawn until 8H. It closes as a plain cut at the
/// window's midpoint (the outgoing side before it, the incoming one from it) and both sides
/// report `LAYER_UNAVAILABLE {reason: notYet, transition}`, so an export refuses it.
#[test]
fn pack_transition_is_a_cut_with_an_issue() {
    use common::transitions::{SIZE, a_to_b, only, rasters};
    let render = |plan: &fin_core::eval::FramePlan| reference::render(plan, &mut rasters(), SIZE);
    let pack = |p: f64| {
        let mut plan = a_to_b("dissolve", "linear", p);
        for l in &mut plan.layers {
            let t = l.transition.as_mut().unwrap();
            t.kind = serde_json::from_value(json!("@acme/fx:wipe")).unwrap();
        }
        plan
    };
    let (a, b) = (render(&only("a")).rgba8, render(&only("b")).rgba8);
    for (p, shown) in [(0.0, "c1"), (0.25, "c1"), (0.5, "c2"), (0.75, "c2")] {
        let r = render(&pack(p));
        let want = if shown == "c1" { &a } else { &b };
        assert!(&r.rgba8 == want, "a cut at the midpoint, at {p}");
        let got: Vec<(&str, &str, serde_json::Value, bool)> = r
            .skipped
            .iter()
            .map(|s| (s.item.as_str(), s.code.as_str(), s.details.clone(), s.drawn))
            .collect();
        let issue = json!({ "reason": "notYet", "transition": "tr1",
                            "transitionKind": "@acme/fx:wipe" });
        assert_eq!(
            got,
            [
                ("c1", "LAYER_UNAVAILABLE", issue.clone(), shown == "c1"),
                ("c2", "LAYER_UNAVAILABLE", issue, shown == "c2"),
            ],
            "at {p}"
        );
    }
    // Built-in kinds are unchanged: mid-way they mix, with no skip.
    let mid = render(&a_to_b("dissolve", "linear", 0.5));
    assert!(mid.skipped.is_empty());
    assert!(mid.rgba8 != a && mid.rgba8 != b);
}

/// A pack-transition side that is not drawn for its own reason (no source) keeps exactly one
/// skip, that reason; a lone outgoing pack side at progress ≥ ½ (past the cut) draws nothing.
#[test]
fn pack_transition_sides_keep_one_skip_and_a_lone_side_past_the_cut_draws_nothing() {
    use common::transitions::{SIZE, a_to_b, rasters};
    let render = |plan: &fin_core::eval::FramePlan| reference::render(plan, &mut rasters(), SIZE);
    let pack = |p: f64| {
        let mut plan = a_to_b("dissolve", "linear", p);
        for l in &mut plan.layers {
            let t = l.transition.as_mut().unwrap();
            t.kind = serde_json::from_value(json!("@acme/fx:wipe")).unwrap();
        }
        plan
    };
    let issue = json!({ "reason": "notYet", "transition": "tr1",
                        "transitionKind": "@acme/fx:wipe" });
    let mut sourceless = pack(0.25);
    sourceless.layers[1].source = None;
    let got: Vec<(String, String, serde_json::Value, bool)> = render(&sourceless)
        .skipped
        .into_iter()
        .map(|s| (s.item, s.code, s.details, s.drawn))
        .collect();
    let row = |item: &str, details: &serde_json::Value, drawn| {
        (
            item.to_string(),
            "LAYER_UNAVAILABLE".to_string(),
            details.clone(),
            drawn,
        )
    };
    assert_eq!(
        got,
        [
            row("c1", &issue, true),
            row("c2", &json!({ "reason": "noSource" }), false),
        ]
    );
    let empty = {
        let mut plan = pack(0.0);
        plan.layers.clear();
        render(&plan).rgba8
    };
    for p in [0.5, 0.75] {
        let mut lone = pack(p);
        lone.layers.truncate(1);
        let r = render(&lone);
        assert!(r.rgba8 == empty, "nothing drawn at {p}");
        let got: Vec<bool> = r.skipped.iter().map(|s| s.drawn).collect();
        assert_eq!(got, [false], "one skip, not drawn, at {p}");
    }
}

/// Design D: a built-in with parameters (an internal apply's, or a later release's) draws as
/// the built-in and ignores them, with no skip.
#[test]
fn a_builtin_transition_with_params_draws_as_the_builtin() {
    use common::transitions::{SIZE, a_to_b, rasters};
    let render = |plan: &fin_core::eval::FramePlan| reference::render(plan, &mut rasters(), SIZE);
    for p in [0.25, 0.5, 0.75] {
        let plain = a_to_b("dissolve", "linear", p);
        let mut with = plain.clone();
        for l in &mut with.layers {
            let t = l.transition.as_mut().unwrap();
            t.params
                .insert("softness".into(), fin_core::ParamValue::Number(0.5));
        }
        let (a, b) = (render(&plain), render(&with));
        assert!(b.skipped.is_empty(), "{:?}", b.skipped);
        assert!(a.rgba8 == b.rgba8, "at {p}");
    }
}
