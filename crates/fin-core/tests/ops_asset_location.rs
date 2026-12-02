//! Schema 9's asset file (arch D40, plan arch-schema9 Task 8.4): `asset.add` and
//! `asset.update` name the file by `location`, `fingerprint` and `contentHash`; `legacy` roots
//! and `fp1:` fingerprints come only from replay and internal applies; `asset.hash` fills the
//! hash later.

use crate::common;

use common::*;
use fin_core::rebase::{Touch, footprint, split_diff};
use fin_core::{
    ApplyMode, AssetAdd, AssetHash, AssetKind, AssetLocation, AssetRoot, AssetUpdate, AudioInfo,
    ChangeKind, CoreError, EntityKind, MemIds, Op, Project, apply_internal, apply_tx_mode,
};
use serde_json::json;

const LIB: &str = "01jd8x3k5q7r9t1v3w5y7z9a2b";
const DIR: &str = "01jd8x3k5q7r9t1v3w5y7z9a2c";

fn audio() -> Option<AudioInfo> {
    Some(AudioInfo {
        sample_rate: 48_000,
        channels: 2,
    })
}

fn add(location: AssetLocation, fingerprint: &str) -> AssetAdd {
    AssetAdd::media("$a", location, secs(10), None, audio(), fingerprint)
}

fn run(p: &Project, ops: Vec<Op>, mode: ApplyMode) -> Result<fin_core::Applied, CoreError> {
    apply_tx_mode(p, &tx(ops), &mut MemIds::after(p), mode)
}

fn refusal(r: Result<fin_core::Applied, CoreError>) -> (String, serde_json::Value) {
    let e = r.unwrap_err();
    (e.code, e.details)
}

/// The project after a client adds `a1` at `media/a.wav` with fingerprint `fp('a')`.
fn with_asset() -> Project {
    let op = add(AssetLocation::project("media/a.wav"), &fp('a'));
    apply(&project(), vec![op.into()]).project
}

fn update(location: AssetLocation, fingerprint: &str, hash: Option<String>) -> AssetUpdate {
    AssetUpdate {
        id: "a1".into(),
        kind: AssetKind::Media,
        location,
        fingerprint: fingerprint.into(),
        content_hash: hash,
        duration: Some(secs(10)),
        video: None,
        audio: audio(),
        image: None,
        lottie: None,
        font: None,
        lut: None,
        pins: Default::default(),
    }
}

fn hash(fingerprint: &str, content_hash: Option<String>) -> Op {
    AssetHash {
        id: "a1".into(),
        fingerprint: fingerprint.into(),
        content_hash,
    }
    .into()
}

#[test]
fn asset_add_takes_each_root_from_a_client() {
    for location in [
        AssetLocation::project("media/a.wav"),
        AssetLocation::library(LIB, "shoot/day 1/a.wav"),
        AssetLocation::folder(DIR, "a.wav"),
    ] {
        for fingerprint in [fp('a'), blake3('b')] {
            let mut op = add(location.clone(), &fingerprint);
            op.content_hash = Some(blake3('c'));
            let a = apply(&project(), vec![op.into()]);
            let asset = &a.project.assets["a1"];
            assert_eq!(asset.location, location);
            assert_eq!(asset.fingerprint, fingerprint);
            assert_eq!(asset.content_hash, Some(blake3('c')));
            let v = serde_json::to_value(asset).unwrap();
            assert!(v.get("path").is_none(), "no path: {v}");
            assert_eq!(v["location"], serde_json::to_value(&location).unwrap());
        }
    }
    // Absent hash: omitted.
    let p = with_asset();
    let v = serde_json::to_value(&p.assets["a1"]).unwrap();
    assert!(v.get("contentHash").is_none(), "{v}");
}

/// `legacy` and `fp1:` come only from replay and internal applies (an undo back to a schema-8
/// file); a client gets `INVALID_OP` naming the field.
#[test]
fn legacy_roots_and_fp1_only_from_replay_and_internal() {
    let fp1 = format!("fp1:{}", "1".repeat(64));
    let legacy = add(AssetLocation::legacy("/Volumes/Shoot/A001.mov"), &fp1);
    let cases = [
        (
            add(AssetLocation::legacy("/Volumes/Shoot/A001.mov"), &fp('a')),
            json!({ "field": "location.root", "reason": "legacyRoot" }),
        ),
        (
            add(AssetLocation::project("a.wav"), &fp1),
            json!({ "field": "fingerprint", "reason": "fingerprintFormat" }),
        ),
        (
            add(AssetLocation::project("a.wav"), "fp2:ABC"),
            json!({ "field": "fingerprint", "reason": "fingerprintFormat" }),
        ),
        (
            add(AssetLocation::project("/abs/a.wav"), &fp('a')),
            json!({ "field": "location.path", "reason": "absolute" }),
        ),
    ];
    for (op, details) in cases {
        let (code, got) = refusal(run(&project(), vec![op.into()], ApplyMode::Client));
        assert_eq!(code, "INVALID_OP");
        assert_eq!(
            (&got["field"], &got["reason"]),
            (&details["field"], &details["reason"])
        );
    }
    for mode in [ApplyMode::Internal, ApplyMode::Replay] {
        let mut op = legacy.clone();
        op.id = "a1".into();
        let a = run(&project(), vec![op.into()], mode).unwrap();
        let asset = &a.project.assets["a1"];
        assert_eq!(asset.location.root, AssetRoot::Legacy);
        assert_eq!(asset.fingerprint, fp1);
    }
    // The location's structure holds in every mode.
    let mut bad = add(AssetLocation::project("a/../b"), &fp('a'));
    bad.id = "a1".into();
    for mode in [ApplyMode::Internal, ApplyMode::Replay] {
        let (code, d) = refusal(run(&project(), vec![bad.clone().into()], mode));
        assert_eq!(
            (code.as_str(), &d["reason"]),
            ("INVALID_OP", &json!("dotComponent"))
        );
    }
}

#[test]
fn a_malformed_content_hash_is_refused() {
    let mut op = add(AssetLocation::project("a.wav"), &fp('a'));
    op.content_hash = Some(format!("sha256:{}", "a".repeat(64)));
    let (code, d) = refusal(run(&project(), vec![op.into()], ApplyMode::Client));
    assert_eq!(
        (code.as_str(), &d["field"], &d["reason"]),
        ("INVALID_OP", &json!("contentHash"), &json!("hashFormat"))
    );
}

/// An update to a new location records the file parameters; its undo puts the old location
/// and hash back.
#[test]
fn asset_update_to_a_new_location_and_its_undo() {
    let p = with_asset();
    let to = AssetLocation::library(LIB, "a-v2.wav");
    let op: Op = update(to.clone(), &fp('b'), Some(blake3('b'))).into();
    let a = golden_apply(&p, vec![op.clone()]);
    let asset = &a.project.assets["a1"];
    assert_eq!(
        (&asset.location, asset.content_hash.as_deref()),
        (&to, Some(blake3('b').as_str()))
    );
    let params: Vec<_> = a
        .diff
        .changes
        .iter()
        .map(|c| c.path.as_deref().unwrap())
        .collect();
    assert_eq!(
        params,
        [
            "location",
            "fingerprint",
            "contentHash",
            "duration",
            "video",
            "audio"
        ]
    );
    let Op::AssetUpdate(inv) = &a.inverse[0] else {
        panic!("{:?}", a.inverse)
    };
    assert_eq!(inv.location, AssetLocation::project("media/a.wav"));
    assert_eq!(
        (inv.fingerprint.as_str(), &inv.content_hash),
        (fp('a').as_str(), &None)
    );
    let f = footprint(
        &op,
        &split_diff(std::slice::from_ref(&op), &a.diff).unwrap()[0],
    );
    assert!(
        f.touches
            .contains(&("a1".to_string(), Touch::Param("contentHash".into())))
    );
    // A client may not point the asset at a `legacy` root; an internal apply (an undo back to a
    // schema-8 file) may.
    let legacy = update(AssetLocation::legacy("/m/a.wav"), &fp('c'), None);
    let (code, d) = refusal(run(&p, vec![legacy.clone().into()], ApplyMode::Client));
    assert_eq!(
        (code.as_str(), &d["reason"]),
        ("INVALID_OP", &json!("legacyRoot"))
    );
    let mut legacy_fp1 = legacy;
    legacy_fp1.fingerprint = format!("fp1:{}", "1".repeat(64));
    let back = apply_internal(&p, &tx(vec![legacy_fp1.into()]), &mut MemIds::after(&p)).unwrap();
    assert_eq!(back.project.assets["a1"].location.root, AssetRoot::Legacy);
}

/// `sameContent` still compares the fingerprint, whatever the location.
#[test]
fn same_content_compares_the_fingerprint() {
    let p = with_asset();
    let op = update(AssetLocation::folder(DIR, "elsewhere.wav"), &fp('a'), None);
    let (code, d) = refusal(run(&p, vec![op.into()], ApplyMode::Client));
    assert_eq!(
        (code.as_str(), &d["reason"]),
        ("ASSET_UPDATE_INVALID", &json!("sameContent"))
    );
}

#[test]
fn asset_hash_sets_the_hash_and_its_undo_clears_it() {
    let p = with_asset();
    let op = hash(&fp('a'), Some(blake3('d')));
    let a = golden_apply(&p, vec![op.clone()]);
    assert_eq!(a.project.assets["a1"].content_hash, Some(blake3('d')));
    // Nothing else of the asset changes.
    let mut same = a.project.assets["a1"].clone();
    same.content_hash = None;
    assert_eq!(same, p.assets["a1"]);
    assert_eq!(a.diff.changes.len(), 1);
    let c = &a.diff.changes[0];
    assert_eq!(
        (c.kind, c.id.as_str(), c.change, c.path.as_deref()),
        (
            EntityKind::Asset,
            "a1",
            ChangeKind::Updated,
            Some("contentHash")
        )
    );
    assert_eq!(a.inverse, [hash(&fp('a'), None)]);
    let f = footprint(
        &op,
        &split_diff(std::slice::from_ref(&op), &a.diff).unwrap()[0],
    );
    assert_eq!(
        f.touches,
        [("a1".to_string(), Touch::Param("contentHash".into()))]
    );
    // A second hash replaces the first; its inverse restores it.
    let b = golden_apply(&a.project, vec![hash(&fp('a'), Some(blake3('e')))]);
    assert_eq!(b.inverse, [hash(&fp('a'), Some(blake3('d')))]);
    // The inverse replays as history does.
    let back = run(&a.project, a.inverse.clone(), ApplyMode::Replay).unwrap();
    assert_eq!(back.project, p);
}

#[test]
fn asset_hash_refusals() {
    let p = with_asset();
    // The guard: the asset names another file now.
    let (code, mut d) = refusal(run(
        &p,
        vec![hash(&fp('z'), Some(blake3('d')))],
        ApplyMode::Client,
    ));
    assert_eq!(code, "ASSET_CHANGED");
    d.as_object_mut().unwrap().remove("opIndex");
    assert_eq!(
        d,
        json!({ "asset": "a1", "reason": "fingerprint", "expected": fp('z'), "actual": fp('a') })
    );
    // The same hash again: nothing to commit.
    let hashed = apply(&p, vec![hash(&fp('a'), Some(blake3('d')))]).project;
    let (code, d) = refusal(run(
        &hashed,
        vec![hash(&fp('a'), Some(blake3('d')))],
        ApplyMode::Client,
    ));
    assert_eq!(
        (code.as_str(), &d["reason"]),
        ("INVALID_OP", &json!("unchanged"))
    );
    // A client sends a hash, of the right form.
    let (code, d) = refusal(run(&p, vec![hash(&fp('a'), None)], ApplyMode::Client));
    assert_eq!(
        (code.as_str(), &d["reason"]),
        ("INVALID_OP", &json!("missing"))
    );
    let (code, d) = refusal(run(
        &p,
        vec![hash(&fp('a'), Some("blake3:xyz".into()))],
        ApplyMode::Client,
    ));
    assert_eq!(
        (code.as_str(), &d["reason"]),
        ("INVALID_OP", &json!("hashFormat"))
    );
    let mut missing = hash(&fp('a'), Some(blake3('d')));
    if let Op::AssetHash(h) = &mut missing {
        h.id = "a9".into();
    }
    assert_eq!(
        refusal(run(&p, vec![missing], ApplyMode::Client)).0,
        "NOT_FOUND"
    );
    // Replay does not re-judge `unchanged` (policy).
    assert!(
        run(
            &hashed,
            vec![hash(&fp('a'), Some(blake3('d')))],
            ApplyMode::Replay
        )
        .is_ok()
    );
}

/// The wire shape of the new op.
#[test]
fn asset_hash_on_the_wire() {
    let op = hash(&fp('a'), Some(blake3('d')));
    let v = serde_json::to_value(&op).unwrap();
    assert_eq!(
        v,
        json!({ "op": "asset.hash", "id": "a1", "fingerprint": fp('a'), "contentHash": blake3('d') })
    );
    assert_eq!(serde_json::from_value::<Op>(v).unwrap(), op);
    assert_eq!(
        serde_json::to_value(hash(&fp('a'), None)).unwrap(),
        json!({ "op": "asset.hash", "id": "a1", "fingerprint": fp('a') })
    );
    assert!(Op::NAMES.contains(&"asset.hash"));
}

/// Task 15 (test 15.1, the model's half): a `legacy` asset (schema 8's path and `fp1`, as the
/// upcast leaves it) is converted by a client-mode `asset.update` to a root, its `fp2` and its
/// hash; the update's inverse, applied internally (the undo), restores the `legacy` location,
/// the `fp1` fingerprint and no hash.
#[test]
fn converting_a_legacy_asset_and_its_undo() {
    let fp1 = format!("fp1:{}", "1".repeat(64));
    let legacy = add(AssetLocation::legacy("/Volumes/Shoot/A001.wav"), &fp1);
    let p = apply_internal(
        &project(),
        &tx(vec![legacy.into()]),
        &mut MemIds::after(&project()),
    )
    .unwrap()
    .project;
    assert_eq!(p.assets["a1"].location.root, AssetRoot::Legacy);
    let to = update(
        AssetLocation::folder(DIR, "A001.wav"),
        &fp('2'),
        Some(blake3('d')),
    );
    let a = run(&p, vec![to.into()], ApplyMode::Client).unwrap();
    let asset = &a.project.assets["a1"];
    assert_eq!(asset.location, AssetLocation::folder(DIR, "A001.wav"));
    assert_eq!(
        (asset.fingerprint.as_str(), asset.content_hash.as_ref()),
        (fp('2').as_str(), Some(&blake3('d')))
    );
    let back = undo(&a);
    assert_eq!(back.assets["a1"], p.assets["a1"]);
}
