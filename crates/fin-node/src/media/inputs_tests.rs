use std::collections::{BTreeMap, BTreeSet};

use fin_core::eval::eval_frame;
use fin_core::{
    AssetAdd, AssetLocation, InsertMode, ItemBody, ItemInsert, MemIds, Op, Project, Rational,
    SCHEMA_VERSION, Tx, VideoInfo, apply_internal, new_project,
};
use fin_media::jobs::{JobSnapshot, ManifestProxy, ProxyCodec, ProxyTier};
use serde_json::{Value, json};

use super::*;

fn proxy(key: &str) -> ManifestProxy {
    ManifestProxy {
        tier: ProxyTier::Preview,
        key: key.into(),
        input: InputName::cache(key).unwrap(),
        codec: ProxyCodec::Av1,
    }
}

fn manifest_asset(id: &str, fp: &str) -> ManifestAsset {
    ManifestAsset {
        asset: id.into(),
        kind: AssetKind::Media,
        fingerprint: fp.into(),
        input: InputName::asset(id).unwrap(),
        proxies: Vec::new(),
    }
}

#[test]
fn proxies_are_set_by_fingerprint_and_their_inputs_listed_once() {
    let key = "k".repeat(64);
    let mut m = RenderManifest {
        version: MANIFEST_VERSION,
        assets: vec![
            manifest_asset("a1", "fpA"),
            manifest_asset("a2", "fpB"),
            manifest_asset("a3", "fpA"),
        ],
        fonts: ManifestFonts::default(),
        pcm: Default::default(),
    };
    let mut list = JobInputs::new(Vec::new());
    let found = BTreeMap::from([("fpA".to_string(), vec![proxy(&key)])]);
    with_proxies(&mut m, &mut list, &found).unwrap();
    assert_eq!(m.assets[0].proxies, [proxy(&key)]);
    assert!(m.assets[1].proxies.is_empty());
    assert_eq!(m.assets[2].proxies, [proxy(&key)]);
    let names: Vec<&str> = list.inputs.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, [format!("cache:{key}")]);
    // Run again with nothing found: the manifest holds no proxies.
    with_proxies(&mut m, &mut list, &BTreeMap::new()).unwrap();
    assert!(m.assets.iter().all(|a| a.proxies.is_empty()));
}

fn tx(ops: Vec<Op>) -> Tx {
    Tx {
        tx_id: "tx".into(),
        author: "test".into(),
        branch: "main".into(),
        base_rev: 0,
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops,
    }
}

/// A project on a clip of a `legacy` asset stored at `<root>/clip.mp4`, an unrelated `legacy`
/// asset at `<root>/other.mp4`, an asset in a library this server has not mapped, and a pinned
/// font asset at `<root>/face.ttf`, as an upcast schema-8 project holds them.
fn upcast(root: &str) -> Project {
    let video = VideoInfo::coded(320, 180, Rational::from_int(30));
    let media = |handle: &str, loc: AssetLocation, fp: &str| -> Op {
        AssetAdd::media(
            handle,
            loc,
            Rational::from_int(2),
            Some(video.clone()),
            None,
            fp,
        )
        .into()
    };
    let ops = vec![
        media(
            "$v",
            AssetLocation::legacy(format!("{root}/clip.mp4")),
            "fp1:v",
        ),
        media(
            "$o",
            AssetLocation::legacy(format!("{root}/other.mp4")),
            "fp1:o",
        ),
        media(
            "$l",
            AssetLocation::library("01jd0000000000000000000009", "a.mov"),
            "fp2:l",
        ),
        ItemInsert {
            id: "$c".into(),
            track: "t1".into(),
            at: Rational::zero(),
            duration: Rational::from_int(2),
            mode: InsertMode::Ripple,
            body: ItemBody::Clip {
                asset: "$v".into(),
                source_in: Rational::zero(),
                speed: Rational::from_int(1),
            },
        }
        .into(),
    ];
    let p = new_project("p1".into(), "P".into(), Rational::from_int(30)).unwrap();
    let mut p = apply_internal(&p, &tx(ops), &mut MemIds::after(&p))
        .unwrap()
        .project;
    let mut font = p.assets.values().next().unwrap().clone();
    font.id = "f1".into();
    font.kind = AssetKind::Font;
    font.fingerprint = "fp1:f".into();
    font.location = AssetLocation::legacy(format!("{root}/face.ttf"));
    font.duration = None;
    font.video = None;
    font.font = Some(fin_core::FontFile {
        sha256: "a".repeat(64),
        size: 4,
        format: fin_core::FontFormat::Ttf,
        faces: Vec::new(),
    });
    p.assets.insert("f1".into(), font);
    p.fonts.pins.insert(
        "Inter|400|normal".into(),
        fin_core::FontPin {
            family: "Inter".into(),
            weight: 400,
            italic: false,
            face: 0,
            sha256: "a".repeat(64),
            size: 4,
            format: fin_core::FontFormat::Ttf,
            scripts: vec!["Latn".into()],
            source: fin_core::FontSource::Asset { asset: "f1".into() },
        },
    );
    p
}

/// Every string in `v` (keys and values).
fn strings(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => out.push(s.clone()),
        Value::Array(xs) => xs.iter().for_each(|x| strings(x, out)),
        Value::Object(m) => m.iter().for_each(|(k, x)| {
            out.push(k.clone());
            strings(x, out);
        }),
        _ => {}
    }
}

/// The documents a worker reads of a look at 1 s over `p`: the snapshot, the manifest and the
/// input list, as JSON.
fn worker_documents(p: &Project) -> (Vec<u8>, Built) {
    let plan = eval_frame(p, "tl1", Rational::from_int(1), None).unwrap();
    let mut built = build_manifest(p, &[plan], true).unwrap();
    // A render reaches the unrelated assets too: list every asset, as `build_manifest_for` does.
    let all: BTreeSet<String> = p.assets.keys().cloned().collect();
    let shas: BTreeSet<String> = p
        .assets
        .values()
        .filter_map(|a| Some(a.font.as_ref()?.sha256.clone()))
        .collect();
    let range = build_manifest_for(p, &all, &shas, true).unwrap();
    built.legacy.extend(range.legacy.clone());
    let snapshot = JobSnapshot::for_worker("main".into(), 3, p.clone());
    let docs = json!([
        snapshot,
        built.manifest,
        built.inputs,
        range.manifest,
        range.inputs
    ]);
    let docs = serde_json::to_vec(&docs).unwrap();
    (docs, built)
}

#[test]
fn no_worker_document_holds_a_host_path() {
    let (a, b) = ("/Users/someone/projects/first", "/Volumes/other/second");
    let (docs_a, built_a) = worker_documents(&upcast(a));
    let (docs_b, built_b) = worker_documents(&upcast(b));
    assert_eq!(
        String::from_utf8_lossy(&docs_a),
        String::from_utf8_lossy(&docs_b),
        "the same documents under either root"
    );
    let mut all = Vec::new();
    strings(&serde_json::from_slice(&docs_a).unwrap(), &mut all);
    for s in &all {
        assert!(
            !s.starts_with('/') && !s.starts_with('\\') && s.get(1..3) != Some(":\\"),
            "absolute: {s}"
        );
        assert!(!s.contains(a) && !s.contains(b), "a root: {s}");
    }
    // The stored strings stay the host's.
    assert_ne!(built_a.legacy, built_b.legacy);
    assert!(built_a.legacy.values().all(|s| s.starts_with(a)));
    // The font file and both originals are listed (named, not placed).
    let names: Vec<&str> = built_a
        .inputs
        .inputs
        .iter()
        .map(|i| i.name.as_str())
        .collect();
    assert!(
        names.contains(&"font:f1") && names.contains(&"fonts"),
        "{names:?}"
    );
}

#[test]
fn the_manifest_is_the_same_for_two_checkouts() {
    let (docs_a, _) = worker_documents(&upcast("/a"));
    let (docs_b, _) = worker_documents(&upcast("/b/c"));
    assert_eq!(docs_a, docs_b);
}

#[test]
fn plan_hashes_do_not_change_under_the_projection() {
    let p = upcast("/Users/someone/projects/first");
    let projected = JobSnapshot::for_worker("main".into(), 3, p.clone()).project;
    assert_ne!(p, projected, "a legacy path was blanked");
    for t in [0, 1] {
        let at = Rational::from_int(t);
        let host = plan_hash(&eval_frame(&p, "tl1", at, None).unwrap());
        let worker = plan_hash(&eval_frame(&projected, "tl1", at, None).unwrap());
        assert_eq!(host, worker, "at {t}");
    }
}
