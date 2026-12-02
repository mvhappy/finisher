//! No absolute host path reaches a plugin (#439 leak 2, arch D46; plan Task 16): the redaction
//! rule, the redacted project a plugin reads, the prepass over a plugin's transaction, and
//! schema walks keeping an asset's location the only path the model holds and `asset.add`/
//! `asset.update` the only ops that write one. Since schema 9 (arch D40) only a `legacy`
//! location's path can lead outside the project; these tests name their paths so.

use crate::common;

use common::{av_asset, project, secs, tx, with_clips};
use fin_core::plugin_paths::{check_plugin_ops, outside_project, redact_for_plugin, redacted_path};
use std::collections::BTreeMap;

use fin_core::{
    AssetLocation, AssetUpdate, CaptionBlock, CaptionSource, InsertMode, ItemBody, ItemInsert,
    Mask, MemIds, Op, Project, Track, TrackKind, Word, apply_internal, apply_tx,
};
use schemars::SchemaGenerator;
use schemars::generate::SchemaSettings;
use serde_json::{Map, Value, json};

/// Absolute by every OS's rules, whichever OS runs the test, with the file name a plugin reads.
const ABSOLUTE: &[(&str, &str)] = &[
    ("/a/b.mov", "b.mov"),
    ("/Users/someone/Movies/Secret Project/clip.mov", "clip.mov"),
    ("\\\\srv\\share\\c.wav", "c.wav"),
    ("//srv/share/c.wav", "c.wav"),
    ("C:\\x\\d.png", "d.png"),
    ("c:/x/y/d.png", "d.png"),
    ("C:d.png", "d.png"),
    ("\\x\\e.mov", "e.mov"),
    ("file:///e.mov", "e.mov"),
    ("FILE:///home/u/f.mov", "f.mov"),
    ("file://host/share/g.mov", "g.mov"),
    ("smb://nas/media/h.mov", "h.mov"),
    ("/a/dir/", "dir"),
    ("C:\\mixed/sep\\i.mov", "i.mov"),
    // A URL's name is its path's last segment: no query, fragment or authority (review B2).
    (
        "file:///media/clip.mov?source=%2Fhome%2Falice%2Fprivate.mov",
        "clip.mov",
    ),
    ("https://nas/media/j.mov#t=%2Fhome%2Fa", "j.mov"),
    ("https://nas.example", ""),
    ("https://nas.example?p=%2Fhome", ""),
    (
        "https://nas.example?source=/%2Fhome%2Falice%2Fprivate.mov",
        "",
    ),
    ("https://nas.example#/%2Fhome", ""),
    // A one-letter scheme is a drive (`C://x` is `C:` and a rooted path).
    ("C://clip.mov", "clip.mov"),
    // A name is never empty-but-for `.` or `..` (#439 follow-up).
    ("/a/b/..", "b"),
    ("/a/.", "a"),
    ("/a/C:..", "a"),
    ("/..", ""),
    // A relative path whose `..` leaves the project is outside it too (owner, #439).
    ("../x/a.mov", "a.mov"),
    ("a/../../b.mov", "b.mov"),
    ("..\\x\\c.mov", "c.mov"),
    ("./../d.mov", "d.mov"),
    ("..", ""),
    ("../..", ""),
    ("../a/..", "a"),
    ("a\\../..\\b.mov", "b.mov"),
    ("../a/", "a"),
    ("./././..", ""),
    ("a/./../../b", "b"),
    ("../C:x.mov", "x.mov"),
    ("..\\C:", ""),
    ("../é/клип.mov", "клип.mov"),
];

/// Kept as they are: media inside the project (a `..` that stays inside included; the check is
/// lexical: nothing decoded, no link resolved).
const RELATIVE: &[&str] = &[
    "media/a.mov",
    "a.mov",
    "media\\b.wav",
    "a/../b.mov",
    "a/..",
    "..a/b.mov",
    ".../b.mov",
    "%2e%2e/b.mov",
    "a/C:/../../x",
    "a/b/../../c.mov",
    "./c.png",
    "clip:1.mov",
    "",
];

#[test]
fn the_rule_redacts_absolute_paths_to_their_file_name() {
    for (path, name) in ABSOLUTE {
        assert!(outside_project(path), "{path:?} is outside the project");
        assert_eq!(redacted_path(path), *name, "{path:?}");
        // What a plugin reads is never outside the project itself, and reads the same again.
        assert!(!outside_project(&redacted_path(path)), "{path:?}");
        assert_eq!(redacted_path(&redacted_path(path)), *name, "{path:?}");
    }
    for path in RELATIVE {
        assert!(!outside_project(path), "{path:?} is inside");
        assert_eq!(redacted_path(path), *path);
    }
}

/// A project with one asset at each of `paths` (`legacy` locations, which only an internal
/// apply takes), by `$a0`, `$a1`, …; the assets' ids in order.
fn with_assets(paths: &[&str]) -> (Project, Vec<String>) {
    let p = project();
    let ops: Vec<Op> = paths
        .iter()
        .enumerate()
        .map(|(i, path)| add(&format!("$a{i}"), path))
        .collect();
    let applied = apply_internal(&p, &tx(ops), &mut MemIds::after(&p)).unwrap();
    let ids = (0..paths.len())
        .map(|i| applied.bindings[&format!("$a{i}")].clone())
        .collect();
    (applied.project, ids)
}

#[test]
fn a_plugin_reads_file_names_for_absolute_paths() {
    let paths: Vec<&str> = ABSOLUTE
        .iter()
        .map(|(p, _)| *p)
        .chain(["media/a.mov", "a/../b.mov"])
        .collect();
    let (p, ids) = with_assets(&paths);
    let seen = redact_for_plugin(&p);
    for (i, id) in ids.iter().enumerate() {
        let want = ABSOLUTE.get(i).map_or(paths[i], |(_, name)| name);
        assert_eq!(seen.assets[id].location.path, want, "{}", paths[i]);
    }
    // Only the paths change; the project as JSON holds no directory part of any of them.
    let mut back = seen.clone();
    for id in &ids {
        back.assets.get_mut(id).unwrap().location = p.assets[id].location.clone();
    }
    assert_eq!(back, p);
    let text = serde_json::to_string(&seen).unwrap();
    for dir in [
        "/a/", "Users", "Secret", "srv", "share", "C:", "file:", "nas",
    ] {
        assert!(!text.contains(dir), "{dir} in {text}");
    }
}

#[test]
fn a_caption_source_naming_a_host_path_reads_as_its_file_name() {
    // `CaptionSource.artifact` loads free strings written before 8C (review B3 of the re-review).
    let mut p = project();
    p.timelines[0]
        .tracks
        .push(Track::new("t3", TrackKind::Caption, "C1"));
    let caption = |id: &str, at: i64, artifact: &str| -> Op {
        ItemInsert {
            id: id.into(),
            track: "t3".into(),
            at: secs(at),
            duration: secs(1),
            mode: InsertMode::Overwrite,
            body: ItemBody::Caption {
                block: CaptionBlock {
                    words: vec![Word {
                        text: "hi".into(),
                        start: secs(0),
                        end: secs(1),
                    }],
                    style: "preset:bold".into(),
                    overrides: BTreeMap::new(),
                    source: Some(CaptionSource {
                        artifact: artifact.into(),
                        word_range: [0, 1],
                    }),
                },
            },
        }
        .into()
    };
    let refd = "ar:transcript:0123456789abcdef";
    let ops = vec![
        caption("$a", 0, "/home/editor/private/transcript.json"),
        caption("$b", 2, refd),
    ];
    let applied = apply_tx(&p, &tx(ops), &mut MemIds::after(&p)).unwrap();
    let seen = redact_for_plugin(&applied.project);
    let artifacts: Vec<_> = seen.timelines[0].tracks[2]
        .items
        .iter()
        .map(|i| match &i.body {
            ItemBody::Caption { block } => block.source.as_ref().unwrap().artifact.clone(),
            _ => unreachable!(),
        })
        .collect();
    assert_eq!(artifacts, ["transcript.json", refd]);
}

#[test]
fn a_legacy_matte_naming_a_host_path_reads_as_its_file_name() {
    // `Mask.matte` keeps a free string from before schema 7 (re-review 2, B1).
    let mut p = with_clips(&[2, 2]);
    let items = &mut p.timelines[0].tracks[0].items;
    items[0].common.mask = Some(Mask {
        matte: "/Volumes/Private/matte.mov".into(),
        feather: 0.0,
        choke: 0.0,
        invert: false,
    });
    items[1].common.mask = Some(Mask {
        matte: "as7".into(),
        feather: 0.0,
        choke: 0.0,
        invert: false,
    });
    let seen = redact_for_plugin(&p);
    let mattes: Vec<_> = seen.timelines[0].tracks[0]
        .items
        .iter()
        .map(|i| i.common.mask.as_ref().unwrap().matte.clone())
        .collect();
    assert_eq!(mattes, ["matte.mov", "as7"]);
}

/// `asset.add` of a media asset `id` at `path`, a `legacy` location (schema 8's path verbatim).
fn add(id: &str, path: &str) -> Op {
    add_at(id, AssetLocation::legacy(path))
}

/// `asset.add` of a media asset `id` at `location`.
fn add_at(id: &str, location: AssetLocation) -> Op {
    let mut op = av_asset(id, secs(10));
    if let Op::AssetAdd(a) = &mut op {
        a.location = location;
    }
    op
}

fn absolute_path_error(e: &fin_core::CoreError, op: usize) {
    assert_eq!(e.code, "PLUGIN_TX_INVALID");
    assert_eq!(e.details, json!({ "reason": "absolutePath", "op": op }));
}

#[test]
fn a_plugin_adds_media_by_a_relative_path_only() {
    let (p, _) = with_assets(&[]);
    for (path, _) in ABSOLUTE {
        let mut ops = vec![add("$x", "media/ok.mov"), add("$y", path)];
        let e = check_plugin_ops(&p, &mut ops).unwrap_err();
        absolute_path_error(&e, 1);
        // The path is never echoed, in the message, the details or the fix.
        let text = serde_json::to_string(&e).unwrap();
        // (`..` and `../..` are in the fix's words.)
        assert!(
            matches!(*path, ".." | "../..") || !text.contains(path),
            "{text}"
        );
        let name = redacted_path(path);
        // (A one-letter name is in any text.)
        assert!(name.len() < 3 || !text.contains(&*name), "{text}");
    }
    for path in RELATIVE.iter().filter(|p| !p.is_empty()) {
        let mut ops = vec![add("$x", path)];
        let before = ops.clone();
        check_plugin_ops(&p, &mut ops).unwrap();
        assert_eq!(ops, before);
    }
    // Arch D40: the project's own root is inside; a library's or a linked folder's file is
    // outside the project, though named by id.
    let mut ops = vec![add_at("$x", AssetLocation::project("media/ok.mov"))];
    check_plugin_ops(&p, &mut ops).unwrap();
    let lib = "01jf0000000000000000000000";
    for location in [
        AssetLocation::library(lib, "a.mov"),
        AssetLocation::folder(lib, "a.mov"),
    ] {
        let mut ops = vec![add_at("$x", location)];
        absolute_path_error(&check_plugin_ops(&p, &mut ops).unwrap_err(), 0);
    }
}

/// An `asset.update` of `id` to `path` (a `legacy` location) with the asset's own probe fields
/// and a new fingerprint.
fn update(id: &str, path: &str) -> Op {
    update_at(id, AssetLocation::legacy(path))
}

/// An `asset.update` of `id` to `location`, as [`update`].
fn update_at(id: &str, location: AssetLocation) -> Op {
    let Op::AssetAdd(a) = av_asset("$z", secs(10)) else {
        unreachable!()
    };
    Op::AssetUpdate(Box::new(AssetUpdate {
        id: id.into(),
        kind: a.kind,
        location,
        fingerprint: "fp2".into(),
        content_hash: None,
        duration: a.duration,
        video: a.video,
        audio: a.audio,
        image: None,
        lottie: None,
        font: None,
        lut: None,
        pins: Default::default(),
    }))
}

#[test]
fn an_update_with_the_redacted_name_keeps_the_real_path() {
    let real = "/Users/someone/Movies/Secret Project/clip.mov";
    let (p, ids) = with_assets(&[real, "media/rel.mov"]);
    let (abs, rel) = (&ids[0], &ids[1]);
    // The plugin read `clip.mov` and wrote it back: unchanged, the real path put back.
    let mut ops = vec![update(abs, "clip.mov")];
    check_plugin_ops(&p, &mut ops).unwrap();
    let Op::AssetUpdate(u) = &ops[0] else {
        unreachable!()
    };
    assert_eq!(u.location, AssetLocation::legacy(real));
    // The journal (the tx), the diff and the inverse hold the real path, never the name. (A
    // client's apply then refuses the `legacy` location, `legacyRoot`: relink the asset first.)
    let applied = apply_internal(&p, &tx(ops.clone()), &mut MemIds::after(&p)).unwrap();
    assert_eq!(applied.project.assets[abs].location.path, real);
    let inverse = serde_json::to_string(&applied.inverse).unwrap();
    assert!(inverse.contains(real), "{inverse}");
    let diff = serde_json::to_string(&applied.diff).unwrap();
    assert!(!diff.contains("\"clip.mov\""), "{diff}");
    let undone = apply_internal(
        &applied.project,
        &tx(applied.inverse.clone()),
        &mut MemIds::after(&applied.project),
    )
    .unwrap();
    assert_eq!(undone.project.assets[abs].location.path, real);

    // Another absolute path is refused, at its index, without the path.
    for (path, _) in ABSOLUTE {
        let mut ops = vec![update(rel, "media/new.mov"), update(abs, path)];
        let e = check_plugin_ops(&p, &mut ops).unwrap_err();
        absolute_path_error(&e, 1);
        assert!(
            matches!(*path, ".." | "../..") || !serde_json::to_string(&e).unwrap().contains(path)
        );
    }
    // A relative path is the plugin's to set; the name of another asset's path is just a
    // relative path; an asset the snapshot lacks (a placeholder) follows `asset.add`'s rule.
    for (id, path) in [
        (abs.as_str(), "media/new.mov"),
        (rel.as_str(), "clip.mov"),
        (rel.as_str(), "media/rel.mov"),
        ("$new", "media/n.mov"),
    ] {
        let mut ops = vec![update(id, path)];
        check_plugin_ops(&p, &mut ops).unwrap();
        assert_eq!(ops, vec![update(id, path)], "{id} {path}");
    }
    let mut ops = vec![update("$new", "/x/n.mov")];
    absolute_path_error(&check_plugin_ops(&p, &mut ops).unwrap_err(), 0);

    // `./clip.mov` relinks to the project's own `clip.mov`: never the real path (review S2);
    // so does a `project` location of the name (arch D40).
    let mut ops = vec![update(abs, "./clip.mov")];
    check_plugin_ops(&p, &mut ops).unwrap();
    assert_eq!(ops, vec![update(abs, "./clip.mov")]);
    let own = AssetLocation::project("clip.mov");
    let mut ops = vec![update_at(abs, own.clone())];
    check_plugin_ops(&p, &mut ops).unwrap();
    assert_eq!(ops, vec![update_at(abs, own)]);
}

#[test]
fn an_update_keeps_a_library_location_it_read() {
    // Arch D40: a library's location names no host path, so a plugin reads it as it is and may
    // write it back unchanged; another library location is refused as `asset.add`'s.
    let lib = "01jf0000000000000000000000";
    let p = project();
    let ops = vec![add_at("$a", AssetLocation::library(lib, "take.mov"))];
    let applied = apply_tx(&p, &tx(ops), &mut MemIds::after(&p)).unwrap();
    let (p, a) = (applied.project, applied.bindings["$a"].clone());
    assert_eq!(redact_for_plugin(&p), p);
    let mut ops = vec![update_at(&a, AssetLocation::library(lib, "take.mov"))];
    check_plugin_ops(&p, &mut ops).unwrap();
    let mut ops = vec![update_at(&a, AssetLocation::library(lib, "other.mov"))];
    absolute_path_error(&check_plugin_ops(&p, &mut ops).unwrap_err(), 0);
}

#[test]
fn an_update_reads_the_snapshot_until_the_tx_moves_the_asset() {
    // Once a tx moved the asset, its name in the snapshot is no longer its path (review S1).
    let real = "/abs/clip.mov";
    let (p, ids) = with_assets(&[real]);
    let a = &ids[0];
    let mut ops = vec![update(a, "media/new.mov"), update(a, "clip.mov")];
    check_plugin_ops(&p, &mut ops).unwrap();
    assert_eq!(ops, vec![update(a, "media/new.mov"), update(a, "clip.mov")]);
    // The name twice: the asset never moved, both keep the real path (review B3).
    let mut ops = vec![update(a, "clip.mov"), update(a, "clip.mov")];
    check_plugin_ops(&p, &mut ops).unwrap();
    assert_eq!(ops, vec![update(a, real), update(a, real)]);
    // The name first, then a relative path: the first is the real path again.
    let mut ops = vec![update(a, "clip.mov"), update(a, "media/new.mov")];
    check_plugin_ops(&p, &mut ops).unwrap();
    assert_eq!(ops, vec![update(a, real), update(a, "media/new.mov")]);
}

#[test]
fn two_absolute_assets_of_one_file_name_each_keep_their_own_path() {
    let (p, ids) = with_assets(&["/one/take.mov", "/two/take.mov", "../three/take.mov"]);
    let mut ops = vec![
        update(&ids[1], "take.mov"),
        update(&ids[0], "take.mov"),
        update(&ids[2], "take.mov"),
    ];
    check_plugin_ops(&p, &mut ops).unwrap();
    assert_eq!(
        ops,
        vec![
            update(&ids[1], "/two/take.mov"),
            update(&ids[0], "/one/take.mov"),
            update(&ids[2], "../three/take.mov")
        ]
    );
}

/// Property names that name a file or a place (`path`, `dir`, `url`, `…Path`, …).
fn path_like(name: &str) -> bool {
    const NAMES: &[&str] = &[
        "path", "paths", "dir", "dirs", "file", "files", "folder", "url", "uri", "lib", "src",
        "location", "filename", "artifact", "source", "href", "root", "origin", "matte",
    ];
    let lower = name.to_ascii_lowercase();
    NAMES.contains(&lower.as_str())
        || ["Path", "Dir", "File", "Url", "Uri", "Folder"]
            .iter()
            .any(|s| name.ends_with(s))
}

/// Every `(definition, property)` pair of `defs` whose name is path-like, sorted.
fn path_props(defs: &Map<String, Value>) -> Vec<(String, String)> {
    fn walk(def: &str, v: &Value, out: &mut Vec<(String, String)>) {
        match v {
            Value::Object(m) => {
                if let Some(Value::Object(props)) = m.get("properties") {
                    for name in props.keys().filter(|n| path_like(n)) {
                        out.push((def.to_owned(), name.clone()));
                    }
                }
                m.values().for_each(|c| walk(def, c, out));
            }
            Value::Array(items) => items.iter().for_each(|i| walk(def, i, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for (name, def) in defs {
        walk(name, def, &mut out);
    }
    out.sort();
    out.dedup();
    out
}

fn defs_of(add: impl FnOnce(&mut SchemaGenerator)) -> Map<String, Value> {
    let mut g = SchemaGenerator::new(SchemaSettings::draft2020_12());
    add(&mut g);
    g.take_definitions(true).into_iter().collect()
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut out: Vec<_> = list
        .iter()
        .map(|(d, p)| ((*d).to_owned(), (*p).to_owned()))
        .collect();
    out.sort();
    out
}

#[test]
fn asset_path_is_the_only_path_in_the_model() {
    let defs = defs_of(|g| {
        g.subschema_for::<Project>();
    });
    assert!(
        defs.contains_key("Asset") && defs.contains_key("Item"),
        "the model is walked"
    );
    // A new path-like field is redacted by `redact_for_plugin` before it joins this list:
    // an asset's `location` (its `legacy` path) and `CaptionSource.artifact` are; the `source` holders name no path (a
    // caption's `CaptionSource`, flattened into `Item`; a font pin's catalog or asset id).
    let model = [
        ("Asset", "location"),
        ("AssetLocation", "path"),
        ("AssetLocation", "root"),
        ("CaptionSource", "artifact"),
        // A style's provenance (#316): `preset:<name>` or `@publisher/pack:<name>`, no file.
        ("CaptionStyle", "origin"),
        ("FontPin", "source"),
        ("Item", "source"),
        ("Mask", "matte"),
        // A mask list entry's source (arch D47): a `matte` names an existing asset by id
        // (every mode checks it), a shape names nothing, a track matte a track id.
        ("MaskEntry", "source"),
        ("MaskSource", "matte"),
    ];
    assert_eq!(path_props(&defs), pairs(&model));
    // The walk finds what it looks for.
    let mut planted = defs.clone();
    planted.insert(
        "Planted".into(),
        json!({ "properties": { "nested": { "properties": { "sourcePath": {}, "dir": {} } } } }),
    );
    let mut want = pairs(&model);
    want.extend(pairs(&[("Planted", "dir"), ("Planted", "sourcePath")]));
    want.sort();
    assert_eq!(path_props(&planted), want);
}

#[test]
fn asset_add_and_update_are_the_only_ops_writing_a_file_path() {
    let defs = defs_of(|g| {
        g.subschema_for::<Op>();
    });
    // File paths, checked by `check_plugin_ops`; then the dotted paths of a model member
    // (`opacity`, `slots.title`, `fill.color`), which name no file.
    let files = [
        ("AssetAdd", "location"),
        ("AssetLocation", "path"),
        ("AssetLocation", "root"),
        ("AssetUpdate", "location"),
    ];
    let members = [
        ("KeyframeRemove", "path"),
        ("KeyframeRestore", "path"),
        ("KeyframeSet", "path"),
        ("MarkerSet", "path"),
        ("ParamSet", "path"),
        ("StyleSet", "path"),
        ("TimelineSet", "path"),
        ("TrackSet", "path"),
    ];
    // A caption's transcript ref (`CaptionSource`, held as `source` by the ops that write a
    // caption), a mask's matte asset id and a font pin's catalog or asset id: what a plugin writes there is its own
    // value, read back redacted, never a file the host opens for it.
    let refs = [
        ("CaptionSetWords", "source"),
        ("CaptionSource", "artifact"),
        ("FontPin", "source"),
        ("Item", "source"),
        ("ItemInsert", "source"),
        ("Mask", "matte"),
        // A mask list entry's source (arch D47): an asset id, a shape or a track id.
        ("MaskEntry", "source"),
        ("MaskSource", "matte"),
        ("MaskSpec", "source"),
        ("MaskUpdate", "source"),
        // `style.add`'s provenance of a copied style (#316): a preset or a pack style's name.
        ("StyleAdd", "origin"),
    ];
    let mut want = pairs(&files);
    want.extend(pairs(&members));
    want.extend(pairs(&refs));
    want.sort();
    assert_eq!(path_props(&defs), want);
}
