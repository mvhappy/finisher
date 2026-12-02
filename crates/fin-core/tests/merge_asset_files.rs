//! A merge or cherry-pick of an asset's file (arch D40, plan arch-schema9 Task 8 points 1 and
//! 6, Tasks 11 and 15).
//!
//! - A copied edit stored at schema 8 or below (its `asset.add` or `asset.update` upcast to a
//!   `legacy` location and an `fp1:` fingerprint) re-runs with the client's policy except the
//!   new-input rule on the file: as replay accepts it. A record stored at 9 keeps the full rule.
//! - An `asset.hash` or `asset.update` whose values the target's asset already holds (the server
//!   hashed or converted the same file on both branches) is already present: left out, no
//!   conflict, nothing committed. Different values still conflict (`SAME_PARAM`).

use crate::common;

use common::memlog::MemLog;
use common::*;
use fin_core::{
    Asset, AssetAdd, AssetHash, AssetLocation, AssetRoot, AssetUpdate, CoreError, Link, Op,
    Project, Record, VideoInfo, upcast_record,
};
use serde_json::{Value, json};

const FP1: &str = "fp1:0123456789abcdef0123456789abcdef";
const FP1_B: &str = "fp1:fedcba9876543210fedcba9876543210";

/// `rec` as a schema-8 writer stored it, read back: each asset op names its file by `path`,
/// the record is stamped 8, and the read upcasts it (`legacy`, the `fp1:` kept).
fn stored_at_8(rec: &Record) -> Record {
    let mut v = serde_json::to_value(rec).unwrap();
    for at in ["/intent/ops", "/resolved", "/inverse"] {
        for op in v.pointer_mut(at).unwrap().as_array_mut().unwrap() {
            let op = op.as_object_mut().unwrap();
            if let Some(loc) = op.remove("location") {
                assert_eq!(loc["root"], json!({ "kind": "legacy" }), "a schema-8 file");
                op.insert("path".into(), loc["path"].clone());
            }
        }
    }
    v["schemaVersion"] = json!(8);
    v["intent"]["schemaVersion"] = json!(8);
    upcast_record(v).unwrap()
}

fn legacy_add() -> Op {
    AssetAdd::media(
        "$a",
        AssetLocation::legacy("/Users/ann/Movies/a.mp4"),
        secs(10),
        Some(VideoInfo::coded(1920, 1080, secs(30))),
        None,
        FP1,
    )
    .into()
}

/// The only asset of `p`.
fn the_asset(p: &Project) -> Asset {
    assert_eq!(p.assets.len(), 1);
    p.assets.values().next().unwrap().clone()
}

/// An update of `base` to `location` and `fingerprint`, its probe fields as they were.
fn update(base: &Asset, location: AssetLocation, fingerprint: &str) -> Op {
    AssetUpdate {
        id: base.id.clone(),
        kind: base.kind,
        location,
        fingerprint: fingerprint.into(),
        content_hash: None,
        duration: base.duration,
        video: base.video.clone(),
        audio: base.audio.clone(),
        image: None,
        lottie: None,
        font: None,
        lut: None,
        pins: Default::default(),
    }
    .into()
}

/// A clip of an asset as a schema-8 project's upcast leaves it: a `legacy` file, `fp1:`.
fn legacy_genesis() -> Project {
    let mut genesis = with_clips(&[4]);
    let asset = genesis.assets.values_mut().next().unwrap();
    asset.location = AssetLocation::legacy("/Users/ann/p/media/a.mov");
    asset.fingerprint = FP1.into();
    genesis
}

/// A log whose `br` (forked from `main` at `genesis`) holds `op` as edit `tx-e`, stored at
/// schema 8 when `v8` (else as written at 9).
fn log_with(genesis: &Project, op: Op, v8: bool) -> MemLog {
    let mut scratch = MemLog::new(genesis.clone());
    let rec = scratch.append_link("main", "tx-e", "ann", Link::Edit, vec![op]);
    let record = if v8 {
        stored_at_8(&rec.record)
    } else {
        rec.record
    };
    let mut log = MemLog::new(genesis.clone());
    log.fork("br", "main", 0);
    log.import("br", record);
    log
}

/// The conflicts of a `CONFLICT`: `(txId, reason, details)` each.
fn conflicts(e: &CoreError) -> Vec<(String, String, Value)> {
    assert_eq!(e.code, "CONFLICT", "{e:?}");
    e.details["conflicts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                c["txId"].as_str().unwrap().to_string(),
                c["reason"].as_str().unwrap().to_string(),
                c.get("details").cloned().unwrap_or(Value::Null),
            )
        })
        .collect()
}

/// B1: a schema-8 `asset.add` (`legacy`, `fp1:`) merges and picks, and so does a later edit
/// that uses the asset; the copy keeps the file as stored.
#[test]
fn a_schema_8_asset_add_merges_and_picks() {
    let genesis = project();
    let mut log = log_with(&genesis, legacy_add(), true);
    let a = the_asset(&log.state("br"));
    let clip = insert("$c", "t1", secs(0), &a.id, secs(0), secs(4));
    log.commit("br", "tx-use", "ann", vec![clip]);
    let plan = log.merge("br", "main", "bob", "m1", false).unwrap();
    assert_eq!(plan.merged, ["tx-e", "tx-use"]);
    assert_eq!(the_asset(&log.state("main")), a);
    assert_eq!(a.location.root, AssetRoot::Legacy);
    assert_eq!(a.fingerprint, FP1);

    let mut log = log_with(&genesis, legacy_add(), true);
    let picked = log.pick("tx-e", "main", "bob", "p1").unwrap();
    assert!(picked.is_some());
    assert_eq!(the_asset(&log.state("main")), a);
}

/// B1: a schema-8 `asset.update` to a `legacy` file merges and picks.
#[test]
fn a_schema_8_asset_update_merges_and_picks() {
    let genesis = legacy_genesis();
    let base = the_asset(&genesis);
    let op = update(&base, AssetLocation::legacy("/Users/ann/b.mov"), FP1_B);
    let mut log = log_with(&genesis, op.clone(), true);
    log.merge("br", "main", "bob", "m1", false).unwrap();
    let got = the_asset(&log.state("main"));
    assert_eq!(
        (got.location, got.fingerprint.as_str()),
        (AssetLocation::legacy("/Users/ann/b.mov"), FP1_B)
    );

    let mut log = log_with(&genesis, op, true);
    assert!(log.pick("tx-e", "main", "bob", "p1").unwrap().is_some());
    assert_eq!(the_asset(&log.state("main")).fingerprint, FP1_B);
}

/// B1: a merge copy of a schema-8 edit is stamped 9 and still holds its `legacy` file; merging
/// it on (a copy of a copy) judges it by its origin, so it copies too.
#[test]
fn a_copy_of_a_schema_8_asset_add_merges_on() {
    let mut log = log_with(&project(), legacy_add(), true);
    log.fork("c", "main", 0);
    log.merge("br", "main", "bob", "m1", false).unwrap();
    let plan = log.merge("main", "c", "bob", "m2", false).unwrap();
    assert_eq!(plan.merged, ["m1-1"]);
    assert_eq!(the_asset(&log.state("c")).location.root, AssetRoot::Legacy);
}

/// B1: a record stored at 9 that names a `legacy` file was never a client's: the full client
/// rule refuses it, in a merge and in a pick.
#[test]
fn a_schema_9_record_naming_legacy_is_still_refused() {
    let genesis = project();
    let mut log = log_with(&genesis, legacy_add(), false);
    let e = log.merge("br", "main", "bob", "m1", false).unwrap_err();
    let got = conflicts(&e);
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(
        (got[0].0.as_str(), got[0].1.as_str()),
        ("tx-e", "INVALID_OP")
    );
    assert!(
        e.to_string().contains("legacy") || got[0].2.to_string().contains("legacyRoot"),
        "{got:?}"
    );

    let mut log = log_with(&genesis, legacy_add(), false);
    let e = log.pick("tx-e", "main", "bob", "p1").unwrap_err();
    assert_eq!(conflicts(&e)[0].1, "INVALID_OP");
}

fn hash(a: &Asset, c: char) -> Op {
    AssetHash {
        id: a.id.clone(),
        fingerprint: a.fingerprint.clone(),
        content_hash: Some(blake3(c)),
    }
    .into()
}

/// B2: the server hashed the same file on both branches. The merge copies nothing and
/// conflicts with nothing; the target's state is as it was (its history gains the merge's
/// `present` mark only, #639) and its own hash still undoes.
#[test]
fn the_same_hash_on_both_branches_merges_clean() {
    let genesis = with_clips(&[4]);
    let a = the_asset(&genesis);
    let mut log = MemLog::new(genesis);
    log.fork("br", "main", 0);
    log.commit("main", "h-main", "system:media", vec![hash(&a, 'b')]);
    log.commit("br", "h-br", "system:media", vec![hash(&a, 'b')]);
    let before = (log.head_seq("main"), log.state("main"));
    let plan = log.merge("br", "main", "bob", "m1", false).unwrap();
    assert!(
        plan.planned.is_empty() && plan.conflicts.is_empty(),
        "{plan:?}"
    );
    assert_eq!(
        (log.head_seq("main"), log.state("main")),
        (before.0 + 1, before.1)
    );
    log.undo("main", "system:media", "u1").unwrap();
    assert_eq!(the_asset(&log.state("main")).content_hash, None);
    // A pick of it is already present too.
    let mut log2 = MemLog::new(with_clips(&[4]));
    log2.fork("br", "main", 0);
    log2.commit("main", "h-main", "system:media", vec![hash(&a, 'b')]);
    log2.commit("br", "h-br", "system:media", vec![hash(&a, 'b')]);
    assert!(log2.pick("h-br", "main", "bob", "p1").unwrap().is_none());
}

/// B2: hashes that differ still conflict.
#[test]
fn a_different_hash_still_conflicts() {
    let genesis = with_clips(&[4]);
    let a = the_asset(&genesis);
    let mut log = MemLog::new(genesis);
    log.fork("br", "main", 0);
    log.commit("main", "h-main", "system:media", vec![hash(&a, 'b')]);
    log.commit("br", "h-br", "system:media", vec![hash(&a, 'c')]);
    let e = log.merge("br", "main", "bob", "m1", false).unwrap_err();
    let got = conflicts(&e);
    assert_eq!(
        got.iter()
            .map(|c| (c.0.as_str(), c.1.as_str()))
            .collect::<Vec<_>>(),
        [("h-br", "SAME_PARAM")]
    );
    let e = log.pick("h-br", "main", "bob", "p1").unwrap_err();
    assert_eq!(conflicts(&e)[0].1, "SAME_PARAM");
}

/// A legacy asset (as the upcast leaves it) in `main`'s genesis, and its conversion to the
/// project root, the same on both branches.
fn converted_on_both() -> (MemLog, Asset, Op) {
    let genesis = legacy_genesis();
    let base = the_asset(&genesis);
    let mut log = MemLog::new(genesis);
    log.fork("br", "main", 0);
    let conv = update(&base, AssetLocation::project("media/a.mov"), &fp('9'));
    log.commit("main", "c-main", "system:media", vec![conv.clone()]);
    log.commit("br", "c-br", "system:media", vec![conv.clone()]);
    (log, base, conv)
}

/// B2: the same legacy conversion on both branches merges clean (the target gains the mark
/// only), and the target's undo of its own conversion still restores the `legacy` file.
#[test]
fn the_same_legacy_conversion_on_both_branches_merges_clean() {
    let (mut log, base, _) = converted_on_both();
    let before = (log.head_seq("main"), log.state("main"));
    let plan = log.merge("br", "main", "bob", "m1", false).unwrap();
    assert!(
        plan.planned.is_empty() && plan.conflicts.is_empty(),
        "{plan:?}"
    );
    assert_eq!(
        (log.head_seq("main"), log.state("main")),
        (before.0 + 1, before.1)
    );
    log.undo("main", "system:media", "u1").unwrap();
    assert_eq!(the_asset(&log.state("main")).location, base.location);
}

/// B2: a different conversion of the same asset on each branch still conflicts.
#[test]
fn a_different_conversion_still_conflicts() {
    let genesis = legacy_genesis();
    let base = the_asset(&genesis);
    let mut log = MemLog::new(genesis);
    log.fork("br", "main", 0);
    let to = |path: &str, c: char| update(&base, AssetLocation::project(path), &fp(c));
    log.commit(
        "main",
        "c-main",
        "system:media",
        vec![to("media/a.mov", '9')],
    );
    log.commit("br", "c-br", "system:media", vec![to("media/b.mov", '8')]);
    let e = log.merge("br", "main", "bob", "m1", false).unwrap_err();
    let reasons: Vec<_> = conflicts(&e).into_iter().map(|c| (c.0, c.1)).collect();
    assert_eq!(reasons, [("c-br".to_string(), "SAME_PARAM".to_string())]);
}

/// B2: after the same conversion on both, a later update on the source alone copies: the
/// conversion left out stands for the target's own.
#[test]
fn a_later_update_after_the_same_conversion_merges() {
    let (mut log, base, _) = converted_on_both();
    let other = update(&base, AssetLocation::project("media/b.mov"), &fp('8'));
    log.commit("br", "c-br2", "ann", vec![other]);
    let plan = log.merge("br", "main", "bob", "m1", false).unwrap();
    assert_eq!(
        (plan.merged, plan.present),
        (vec!["c-br2".to_string()], vec!["c-br".to_string()])
    );
    assert_eq!(
        the_asset(&log.state("main")).location,
        AssetLocation::project("media/b.mov")
    );
}

/// B2: after the same conversion on both, a hash only the source has copies: the conversion
/// the merge leaves out stands for the target's own, so the hash meets no conflict.
#[test]
fn a_hash_after_the_same_conversion_merges() {
    let (mut log, _, _) = converted_on_both();
    let converted = the_asset(&log.state("br"));
    log.commit("br", "h-br", "system:media", vec![hash(&converted, 'd')]);
    let plan = log.merge("br", "main", "bob", "m1", false).unwrap();
    assert_eq!(plan.merged, ["h-br"]);
    assert_eq!(
        the_asset(&log.state("main")).content_hash,
        Some(blake3('d'))
    );
    // A pick of the hash alone, on a fresh copy of the scenario, copies it too.
    let (mut log, _, _) = converted_on_both();
    log.commit("br", "h-br", "system:media", vec![hash(&converted, 'd')]);
    assert!(log.pick("h-br", "main", "bob", "p1").unwrap().is_some());
}

/// B2: the review of such a merge lists the left-out record as already present, the copied
/// one as merged.
#[test]
fn the_review_lists_the_same_conversion_as_already_present() {
    use fin_core::history::{EntryStatus, MergeLimits, ReviewEntry, plan_merge_limited};
    let (mut log, _, _) = converted_on_both();
    let converted = the_asset(&log.state("br"));
    log.commit("br", "h-br", "system:media", vec![hash(&converted, 'd')]);
    let mut entries = Vec::new();
    let mut sink = |e: ReviewEntry| entries.push(e);
    let limits = MergeLimits::default();
    plan_merge_limited(
        &log,
        "br",
        "main",
        "bob",
        "m1",
        false,
        limits,
        Some(&mut sink),
    )
    .unwrap();
    let got: Vec<_> = entries
        .iter()
        .map(|e| (e.tx_id.as_str(), e.status))
        .collect();
    assert_eq!(
        got,
        [
            ("c-br", EntryStatus::AlreadyPresent),
            ("h-br", EntryStatus::WillMerge)
        ]
    );
}

/// A recovery of a quarantined schema-8 row stores a `cherryPick` at 9 whose origin the log
/// does not hold; its `legacy` file came from a schema-8 record (a client edit is never a copy),
/// so a merge of it re-runs it as schema 8's.
#[test]
fn a_recovered_schema_8_asset_add_merges() {
    let genesis = project();
    let mut scratch = MemLog::new(genesis.clone());
    let link = Link::CherryPick {
        origin: "tx-gone".into(),
        from: "main".into(),
        origin_hash: None,
        recovers: Some("aa".repeat(32)),
    };
    let rec = scratch.append_link("main", "tx-r", "ann", link, vec![legacy_add()]);
    let mut log = MemLog::new(genesis);
    log.fork("br", "main", 0);
    log.import("br", rec.record);
    let plan = log.merge("br", "main", "bob", "m1", false).unwrap();
    assert_eq!(plan.merged, ["tx-r"]);
    assert_eq!(
        the_asset(&log.state("main")).location.root,
        AssetRoot::Legacy
    );
}

/// `(txId, reason)` of each excluded record of `plan`.
fn excluded(plan: &fin_core::history::MergePlan) -> Vec<(&str, &str)> {
    plan.excluded
        .iter()
        .map(|c| (c.tx_id.as_str(), c.reason.as_str()))
        .collect()
}

/// The same hash on both branches, the source's undone on `br`.
fn hash_undone_on_source() -> MemLog {
    let genesis = with_clips(&[4]);
    let a = the_asset(&genesis);
    let mut log = MemLog::new(genesis);
    log.fork("br", "main", 0);
    log.commit("main", "h-main", "system:media", vec![hash(&a, 'b')]);
    log.commit("br", "h-br", "system:media", vec![hash(&a, 'b')]);
    log.undo("br", "system:media", "u-br").unwrap();
    log
}

/// B2 review: the source undoes its own hash, which the target holds from its own record.
/// The undo would clear the target's hash: excluded as `UNDOES_TARGET_RECORDS`, as a merge and
/// a pick both answer, and the target keeps its own edit.
#[test]
fn a_source_undo_of_a_present_hash_is_excluded() {
    for skip in [false, true] {
        let mut log = hash_undone_on_source();
        let plan = log.merge("br", "main", "bob", "m1", skip).unwrap();
        assert!(
            plan.merged.is_empty() && plan.conflicts.is_empty(),
            "{plan:?}"
        );
        assert_eq!(plan.present, ["h-br"]);
        assert_eq!(excluded(&plan), [("u-br", "UNDOES_TARGET_RECORDS")]);
        assert_eq!(
            the_asset(&log.state("main")).content_hash,
            Some(blake3('b'))
        );
    }
    let mut log = hash_undone_on_source();
    let e = log.pick("u-br", "main", "bob", "p1").unwrap_err();
    assert_eq!(conflicts(&e)[0].1, "UNDOES_TARGET_RECORDS");
}

/// The same relink by bob on `main` and ann on `br`, ann's undone on `br`.
fn relink_undone_on_source() -> MemLog {
    let genesis = with_clips(&[4]);
    let base = the_asset(&genesis);
    let mut log = MemLog::new(genesis);
    log.fork("br", "main", 0);
    let relink = update(&base, AssetLocation::project("media/new.mov"), &fp('7'));
    log.commit("main", "r-main", "bob", vec![relink.clone()]);
    log.commit("br", "r-br", "ann", vec![relink]);
    log.undo("br", "ann", "u-br").unwrap();
    log
}

/// B2 review: two people relink an asset to the same file on both branches, and ann undoes
/// hers on `br`. bob's own relink on `main` stays; the undo (and a redo of it) are excluded.
#[test]
fn a_source_undo_of_the_same_relink_leaves_the_targets_own() {
    let mut log = relink_undone_on_source();
    let plan = log.merge("br", "main", "carol", "m1", false).unwrap();
    assert_eq!(excluded(&plan), [("u-br", "UNDOES_TARGET_RECORDS")]);
    assert!(plan.merged.is_empty(), "{plan:?}");
    let main = the_asset(&log.state("main")).location;
    assert_eq!(main, AssetLocation::project("media/new.mov"));
    // A redo of that undo stands with it: excluded too, by a merge and a pick.
    let mut log = relink_undone_on_source();
    log.redo("br", "ann", "rd-br").unwrap();
    let plan = log.merge("br", "main", "carol", "m1", false).unwrap();
    assert_eq!(
        excluded(&plan),
        [
            ("u-br", "UNDOES_TARGET_RECORDS"),
            ("rd-br", "UNDOES_TARGET_RECORDS")
        ]
    );
    let mut log = relink_undone_on_source();
    log.redo("br", "ann", "rd-br").unwrap();
    let e = log.pick("rd-br", "main", "carol", "p1").unwrap_err();
    assert_eq!(conflicts(&e)[0].1, "UNDOES_TARGET_RECORDS");
}

/// A record read back from schema 8 equals the same record built in memory: how it was read
/// (`Record::upcast_from`) is not part of what it is.
#[test]
fn a_records_equality_ignores_how_it_was_read() {
    let mut scratch = MemLog::new(project());
    let rec = scratch.append_link("main", "tx-e", "ann", Link::Edit, vec![legacy_add()]);
    let read = stored_at_8(&rec.record);
    assert_eq!(read.upcast_from, Some(8));
    let mut built = read.clone();
    built.upcast_from = None;
    assert_eq!(read, built);
    built.author = "bob".into();
    assert_ne!(read, built);
}
