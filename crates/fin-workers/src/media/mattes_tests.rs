//! `mattes.rs`: the matte frame at the plan's matte time by the nearest-frame rule, the matte
//! file's rotation applied, and each way a matte can be missing.

use std::io::Write;
use std::path::Path;
use std::time::UNIX_EPOCH;

use fin_codecs::ProbeResult;
use fin_codecs::fixture::{ClipSpec, pattern_clip};
use fin_core::eval::ItemKind;
use fin_core::model::Resolution;
use fin_core::{Rational, eval::SourceRef};
use fin_media::Range;
use fin_media::jobs::{
    BoundFile, InputName, LayerReads, MANIFEST_VERSION, ManifestAsset, RenderManifest,
};
use fin_media::testing::read_id_y;

use super::*;
use crate::media::fonts::Fonts;
use crate::media::open_cache::OpenCache;

const FRAMES: u32 = 8;

fn write(path: &Path, bytes: &[u8]) -> BoundFile {
    let mut f = std::fs::File::create(path).unwrap();
    f.write_all(bytes).unwrap();
    f.sync_all().unwrap();
    let m = f.metadata().unwrap();
    let ns = m.modified().unwrap().duration_since(UNIX_EPOCH).unwrap();
    BoundFile {
        path: path.to_str().unwrap().into(),
        size: m.len(),
        mtime_ns: ns.as_nanos().to_string(),
        file_id: None,
    }
}

fn asset(
    id: &str,
    kind: AssetKind,
    original: Option<BoundFile>,
) -> (ManifestAsset, Option<BoundFile>) {
    let a = ManifestAsset {
        asset: id.into(),
        kind,
        fingerprint: format!("fp-{id}"),
        input: InputName::asset(id).unwrap(),
        proxies: Vec::new(),
    };
    (a, original)
}

/// A pattern clip of [`FRAMES`] frames at 30 fps (frame-id luma), shown with `rotation`.
fn matte_file(dir: &Path, name: &str, rotation: Rotation) -> BoundFile {
    let spec = ClipSpec {
        frames: FRAMES,
        size: Size::new(160, 96),
        keyint: 4,
        crf: 12,
        rotation,
        ..ClipSpec::default()
    };
    write(&dir.join(name), &pattern_clip(&spec).unwrap())
}

/// A layer of `kind` at `local`, its source at `source` (a clip's), masked by `matte` at
/// `time`.
fn layer(kind: ItemKind, matte: &str, time: Rational) -> Layer {
    let mut l: Layer = serde_json::from_value(json!({
        "item": "c1", "kind": "clip", "track": "t1", "local": "0",
        "transform": { "position": [0, 0], "scale": [1, 1], "rotation": 0, "anchor": [0.5, 0.5] },
        "crop": { "left": 0, "right": 0, "top": 0, "bottom": 0 },
        "opacity": 1, "blend": "normal"
    }))
    .unwrap();
    l.kind = kind;
    l.source = Some(SourceRef {
        asset: "v".into(),
        time: Rational::zero(),
        r#in: None,
        out: None,
    });
    l.mask = Some(MaskPlan {
        matte: matte.into(),
        feather: 0.0,
        choke: 0.0,
        invert: false,
        time,
    });
    l
}

/// Runs `f` with a frame's context and sources over `assets`.
fn with_sources<T>(
    assets: Vec<(ManifestAsset, Option<BoundFile>)>,
    f: impl FnOnce(&mut State, &Ctx<'_>, &mut Sources<'_>) -> T,
) -> T {
    let inputs = crate::media::bound::inputs_for(&assets);
    let manifest = RenderManifest {
        version: MANIFEST_VERSION,
        assets: assets.into_iter().map(|(a, _)| a).collect(),
        fonts: Default::default(),
        pcm: Default::default(),
    };
    let fonts = Fonts::new();
    let project = fin_core::new_project("p1".into(), "p".into(), fin_core::Rational::from_int(30))
        .expect("a project");
    let svg_checks = Default::default();
    let template_checks = Default::default();
    let ctx = Ctx {
        manifest: &manifest,
        inputs: &inputs,
        fonts: &fonts,
        project: &project,
        reads: LayerReads::Originals,
        svg_checks: &svg_checks,
        template_checks: &template_checks,
        template_sizes: None,
        out: Size::new(64, 36),
        frame: Resolution {
            width: 64,
            height: 36,
        },
    };
    let caps = ProbeResult::software_only();
    let mut cache = OpenCache::default();
    cache.set_inputs(inputs.clone());
    let mut sources = Sources::new(&manifest, &mut cache, &caps);
    f(&mut State::default(), &ctx, &mut sources)
}

fn id_of(m: &MattePicture) -> u32 {
    read_id_y(&m.luma, m.size.width, m.size.height).expect("a frame id")
}

/// The matte's frame follows the plan's matte time by the nearest-frame rule on its own table
/// (ties to the earlier frame): a clip at half speed over frames 0, 1, 2, 3 of the timeline
/// reads matte frames 0, 0, 1, 1 (its matte times are its source times, 0, 1/60, 1/30, 1/20,
/// from eval); the same matte frame is handed over as the same `Arc`.
#[test]
fn matte_read_at_source_time_nearest_frame() {
    let dir = tempfile::tempdir().unwrap();
    let o = matte_file(dir.path(), "m.mp4", Rotation::R0);
    let assets = vec![asset("m1", AssetKind::Matte, Some(o))];
    with_sources(assets, |state, ctx, sources| {
        let mut got = Vec::new();
        let mut arcs = Vec::new();
        for k in 0..4i64 {
            let time = Rational::new(k, 60).unwrap();
            let l = layer(ItemKind::Clip, "m1", time);
            let m = matte(state, ctx, sources, &l, l.mask.as_ref().unwrap()).unwrap();
            assert_eq!((m.size, m.range), (Size::new(160, 96), Range::Limited));
            got.push(id_of(&m));
            arcs.push(m);
        }
        assert_eq!(got, [0, 0, 1, 1]);
        assert!(Arc::ptr_eq(&arcs[0], &arcs[1]), "one frame, one Arc");
        assert!(!Arc::ptr_eq(&arcs[1], &arcs[2]));
        assert_eq!((sources.opened, sources.reused), (1, 3));
        // Past the end the last frame stays.
        let l = layer(ItemKind::Image, "m1", Rational::from_int(5));
        let m = matte(state, ctx, sources, &l, l.mask.as_ref().unwrap()).unwrap();
        assert_eq!(id_of(&m), FRAMES - 1);
    });
}

/// The matte file's rotation tag is applied: a file shown at 90° hands over its luma in that
/// display orientation, the same pixels as the unrotated file's turned clockwise.
#[test]
fn matte_display_orientation_of_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let plain = matte_file(dir.path(), "plain.mp4", Rotation::R0);
    let mut turned = Vec::new();
    for (i, r) in [Rotation::R90, Rotation::R180, Rotation::R270]
        .into_iter()
        .enumerate()
    {
        turned.push((
            r,
            format!("m{i}"),
            matte_file(dir.path(), &format!("m{i}.mp4"), r),
        ));
    }
    let mut assets = vec![asset("plain", AssetKind::Matte, Some(plain))];
    for (_, id, o) in &turned {
        assets.push(asset(id, AssetKind::Matte, Some(o.clone())));
    }
    with_sources(assets, |state, ctx, sources| {
        let mut get = |id: &str| {
            let l = layer(ItemKind::Image, id, Rational::zero());
            matte(state, ctx, sources, &l, l.mask.as_ref().unwrap()).unwrap()
        };
        let p = get("plain");
        for (r, id, _) in &turned {
            let m = get(id);
            assert_eq!(
                m.size,
                if r.swaps() {
                    Size::new(96, 160)
                } else {
                    p.size
                }
            );
            assert_eq!(
                *m,
                MattePicture {
                    ..orient_picture(&p, *r)
                },
                "{r:?}"
            );
        }
    });
}

fn orient_picture(m: &MattePicture, r: Rotation) -> MattePicture {
    let (size, luma) = orient(m.size, &m.luma, r);
    MattePicture {
        size,
        luma,
        range: m.range,
    }
}

/// Coded `(cx, cy)` lands where the layer matrix shows it: at 90° the coded top-left texel is
/// the display's top-right, at 180° its bottom-right, at 270° its bottom-left.
#[test]
fn orient_follows_the_layer_matrix() {
    // 3 × 2 coded: 0 1 2 / 3 4 5.
    let luma = [0u8, 1, 2, 3, 4, 5];
    let size = Size::new(3, 2);
    assert_eq!(orient(size, &luma, Rotation::R0), (size, luma.to_vec()));
    assert_eq!(
        orient(size, &luma, Rotation::R90),
        (Size::new(2, 3), vec![3, 0, 4, 1, 5, 2])
    );
    assert_eq!(
        orient(size, &luma, Rotation::R180),
        (size, vec![5, 4, 3, 2, 1, 0])
    );
    assert_eq!(
        orient(size, &luma, Rotation::R270),
        (Size::new(2, 3), vec![2, 5, 1, 4, 0, 3])
    );
}

/// Each way a matte is missing is `MATTE_MISSING {item, matte, reason}`: an id the manifest
/// does not hold (an old free string) or an asset of another kind is `notAMatte`, no original
/// is `missing`, a file the opener refuses is `open` with its issue.
#[test]
fn matte_missing_reasons() {
    let dir = tempfile::tempdir().unwrap();
    let o = matte_file(dir.path(), "m.mp4", Rotation::R0);
    let mut gone = o.clone();
    gone.path = dir.path().join("gone.mp4").to_str().unwrap().into();
    let assets = vec![
        asset("media", AssetKind::Media, Some(o.clone())),
        asset("nofile", AssetKind::Matte, None),
        asset("gone", AssetKind::Matte, Some(gone)),
    ];
    with_sources(assets, |state, ctx, sources| {
        for (id, reason) in [
            ("an old free string", "notAMatte"),
            ("media", "notAMatte"),
            ("nofile", "missing"),
            ("gone", "open"),
        ] {
            let l = layer(ItemKind::Clip, id, Rational::zero());
            let e = matte(state, ctx, sources, &l, l.mask.as_ref().unwrap()).unwrap_err();
            assert_eq!(e.code, "MATTE_MISSING", "{id}");
            assert_eq!(
                (
                    &e.details["item"],
                    &e.details["matte"],
                    &e.details["reason"]
                ),
                (&json!("c1"), &json!(id), &json!(reason)),
                "{id}: {}",
                e.details
            );
        }
    });
}

/// A one-row frame of `format` whose luma words are `words` (`stride` = the row's bytes).
fn frame10(format: PixelFormat, words: &[u16]) -> fin_codecs::DecodedFrame {
    let data: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    let plane = |data: Vec<u8>| fin_codecs::Plane {
        stride: data.len(),
        data,
        width: words.len() as u32,
        height: 1,
    };
    fin_codecs::DecodedFrame {
        pts: 0,
        format,
        size: Size::new(words.len() as u32, 1),
        planes: [plane(data), plane(Vec::new()), plane(Vec::new())],
        colour: Default::default(),
        hw: false,
        tone_mapped: None,
    }
}

/// 10-bit luma rounds to 8 bits the same way whatever the layout (review O1): P010's value in a
/// word's high bits as the planar formats' in its low bits, `(v + 2) >> 2` clamped to 255.
#[test]
fn ten_bit_luma_rounds_alike_in_every_layout() {
    let values: [u16; 6] = [0, 1, 2, 513, 1021, 1023];
    let want = [0u8, 0, 1, 128, 255, 255];
    let planar = luma_of(&frame10(PixelFormat::I420p10, &values)).unwrap();
    let high: Vec<u16> = values.iter().map(|v| v << 6).collect();
    let p010 = luma_of(&frame10(PixelFormat::P010, &high)).unwrap();
    assert_eq!(planar, want);
    assert_eq!(p010, want);
}

/// The cache keeps at most [`MAX_CACHED`] frames and [`MAX_CACHED_BYTES`] of luma (review
/// O4), most recent kept; a frame larger than the bound alone is still handed over (and kept
/// alone).
#[test]
fn matte_cache_is_bounded_by_bytes() {
    let big = |side: u32| {
        Arc::new(MattePicture {
            size: Size::new(side, side),
            luma: vec![0; (side * side) as usize],
            range: Range::Full,
        })
    };
    let key = |i: usize| ("fp".to_string(), "p".to_string(), i);
    let mut s = State::default();
    for i in 0..20 {
        s.put(key(i), big(4096));
        assert!(
            s.bytes() <= MAX_CACHED_BYTES || s.len() == 1,
            "{i}: {}",
            s.bytes()
        );
        assert!(s.len() <= MAX_CACHED);
        assert!(s.get(&key(i)).is_some(), "the newest is kept");
    }
    let mut s = State::default();
    for i in 0..20 {
        s.put(key(i), big(16));
    }
    assert_eq!(s.len(), MAX_CACHED);
    s.put(key(99), big(9000));
    assert_eq!(s.len(), 1, "alone past the bound");
}

/// A list entry's matte that is missing names the entry (arch D47, #314):
/// `MATTE_MISSING {item, mask, matte, reason}`.
#[test]
fn missing_matte_of_one_entry_reports_that_mask() {
    let assets = vec![asset("nofile", AssetKind::Matte, None)];
    with_sources(assets, |state, ctx, sources| {
        let l = layer(ItemKind::Clip, "x", Rational::zero());
        let e =
            entry_matte(state, ctx, sources, &l, "mk3", "nofile", Rational::zero()).unwrap_err();
        assert_eq!(e.code, "MATTE_MISSING");
        assert_eq!(
            (
                &e.details["item"],
                &e.details["mask"],
                &e.details["matte"],
                &e.details["reason"]
            ),
            (
                &json!("c1"),
                &json!("mk3"),
                &json!("nofile"),
                &json!("missing")
            ),
            "{}",
            e.details
        );
    });
}

/// A layer of a matte track whose own matte is missing is reported on the layer the track
/// masks, naming that layer's mask, the track and the source layer (a transitive failure).
#[test]
fn missing_matte_inside_a_matte_track_reports_the_user_and_the_source() {
    let dir = tempfile::tempdir().unwrap();
    let clip = matte_file(dir.path(), "v.mp4", Rotation::R0);
    let assets = vec![
        asset("v", AssetKind::Media, Some(clip)),
        asset("nofile", AssetKind::Matte, None),
    ];
    let inputs = crate::media::bound::inputs_for(&assets);
    let manifest = RenderManifest {
        version: MANIFEST_VERSION,
        assets: assets.into_iter().map(|(a, _)| a).collect(),
        fonts: Default::default(),
        pcm: Default::default(),
    };
    let fonts = Fonts::new();
    let project = fin_core::new_project("p1".into(), "p".into(), fin_core::Rational::from_int(30))
        .expect("a project");
    let caps = ProbeResult::software_only();
    let mut cache = OpenCache::default();
    cache.set_inputs(inputs);
    let mut states = crate::media::pictures::States::default();
    let checks = crate::media::pictures::Checks::default();
    let frame = Resolution {
        width: 64,
        height: 36,
    };
    let out = Size::new(64, 36);
    let mut pics = crate::media::pictures::Pictures::new(
        Sources::new(&manifest, &mut cache, &caps),
        &fonts,
        &project,
        &mut states,
        &checks,
        out,
        frame,
    );
    let mut user = layer(ItemKind::Clip, "x", Rational::zero());
    user.mask = None;
    user.masks = vec![
        serde_json::from_value(json!({
            "id": "mk1", "mode": "intersect", "feather": 0, "choke": 0, "invert": false,
            "source": { "kind": "track", "track": "V9", "channel": "luma" }
        }))
        .unwrap(),
    ];
    let mut source = layer(ItemKind::Clip, "nofile", Rational::zero());
    source.item = "m1".into();
    source.track = "V9".into();
    let mut plan: fin_core::eval::FramePlan = serde_json::from_value(json!({
        "timeline": "tl1", "t": "0", "resolution": { "width": 64, "height": 36 }, "layers": []
    }))
    .unwrap();
    plan.layers = vec![user];
    plan.mattes.insert("V9".into(), vec![source]);
    let r = fin_compositor::reference::render(&plan, &mut pics, out);
    let s = r
        .skipped
        .iter()
        .find(|s| s.code == "MATTE_MISSING")
        .unwrap_or_else(|| panic!("{:?}", r.skipped));
    assert_eq!((s.item.as_str(), s.drawn), ("c1", true), "{s:?}");
    for (k, v) in [
        ("mask", "mk1"),
        ("track", "V9"),
        ("source", "m1"),
        ("matte", "nofile"),
        ("reason", "missing"),
    ] {
        assert_eq!(s.details[k], v, "{k}: {}", s.details);
    }
}
