//! A merge or cherry-pick re-runs a copied edit as a client's (`rerun::rerun_mode`). A newer
//! model's record this code read in full may still hold what this build's client policy
//! refuses because it has no spec for it yet: a generator param edit (`INVALID_OP {reason:
//! notYet}`) or an effect of a pack's kind (`PARAM_UNKNOWN {reason: notYet}`). Copying it is
//! then `NEWER_FORMAT {class: "additive"}` ("update needed"), not a conflict the person could
//! resolve. The same record at this schema is the ordinary policy conflict.

use crate::common;

use common::memlog::MemLog;
use common::*;
use fin_core::{
    ApplyMode, CoreError, EffectAdd, InsertMode, Interp, KeyframeRemove, KeyframeSet, Link, MemIds,
    Op, ParamSet, ParamValue, Project, TrackSet, apply_tx_mode,
};
use serde_json::json;

fn pack_effect() -> Op {
    EffectAdd {
        item: "c1".into(),
        id: "$fx".into(),
        kind: "@acme/fx:glow".into(),
        at: None,
        params: [("radius".to_string(), ParamValue::Number(2.0))].into(),
    }
    .into()
}

fn generator_edit() -> Op {
    ParamSet {
        item: "gen1".into(),
        path: "params.scale".into(),
        value: Some(ParamValue::Number(9.0)),
    }
    .into()
}

fn with_generator() -> Project {
    let g = generator_insert("$g", "t1", secs(4), secs(4), InsertMode::Ripple);
    apply_inside(&with_clips(&[4]), vec![g]).project
}

/// A log whose `br` holds `op` as an edit `tx-e` written at model `schema`, forked from `main`
/// at `genesis`.
fn log_with(genesis: &Project, op: Op, schema: u32) -> MemLog {
    let mut scratch = MemLog::new(genesis.clone());
    let rec = scratch.append_link("main", "tx-e", "ann", Link::Edit, vec![op]);
    let mut record = rec.record;
    // The record's version is what a copy judges (`history::copied_intent`); its intent is
    // replayed here at this one, as a tolerant read of it would be.
    record.schema_version = schema;
    let mut log = MemLog::new(genesis.clone());
    log.fork("br", "main", 0);
    log.import("br", record);
    log
}

fn newer_additive(e: &CoreError) {
    assert_eq!(
        (e.code.as_str(), &e.details["class"], &e.details["txId"]),
        ("NEWER_FORMAT", &json!("additive"), &json!("tx-e")),
        "{e:?}"
    );
    assert_eq!(
        e.details["schemaVersion"],
        json!(fin_core::SCHEMA_VERSION + 1)
    );
    assert!(e.fix.as_deref().unwrap_or("").contains("update Finisher"));
}

#[test]
fn copying_a_newer_record_this_policy_refuses_is_newer_format() {
    let newer = fin_core::SCHEMA_VERSION + 1;
    for (genesis, op) in [
        (with_clips(&[4]), pack_effect()),
        (with_generator(), generator_edit()),
    ] {
        let mut log = log_with(&genesis, op.clone(), newer);
        newer_additive(&log.merge("br", "main", "bob", "m1", false).unwrap_err());
        newer_additive(&log.merge("br", "main", "bob", "m2", true).unwrap_err());
        newer_additive(&log.pick("tx-e", "main", "bob", "p1").unwrap_err());
        assert_eq!(log.state("main"), genesis, "nothing copied");
        // At this schema it is the policy conflict it always was.
        let mut log = log_with(&genesis, op, fin_core::SCHEMA_VERSION);
        let e = log.merge("br", "main", "bob", "m1", false).unwrap_err();
        assert_eq!(e.code, "CONFLICT", "{e:?}");
        let e = log.pick("tx-e", "main", "bob", "p1").unwrap_err();
        assert_eq!(e.code, "CONFLICT", "{e:?}");
    }
}

/// A copy whose ops name a position or an index reads its source frame first (`rebase::anchors`
/// for an insert, `rebase::places` for an `effect.add` with `at`). That read raises no policy
/// (#706): the head re-run refuses for want of a spec, and that refusal maps the same way.
#[test]
fn a_frame_reading_newer_record_maps_at_the_head() {
    let newer = fin_core::SCHEMA_VERSION + 1;
    let generator = generator_insert("$g", "t1", secs(4), secs(4), InsertMode::Ripple);
    for op in [generator, indexed_pack_effect()] {
        let genesis = with_clips(&[4]);
        let mut log = log_with(&genesis, op.clone(), newer);
        newer_additive(&log.merge("br", "main", "bob", "m1", false).unwrap_err());
        newer_additive(&log.merge("br", "main", "bob", "m2", true).unwrap_err());
        newer_additive(&log.pick("tx-e", "main", "bob", "p1").unwrap_err());
        assert_eq!(log.state("main"), genesis, "nothing copied");
        // At this schema the policy refusal is not an update to wait for.
        let mut log = log_with(&genesis, op, fin_core::SCHEMA_VERSION);
        for e in [
            log.merge("br", "main", "bob", "m1", false).unwrap_err(),
            log.pick("tx-e", "main", "bob", "p1").unwrap_err(),
        ] {
            assert_ne!(e.code, "NEWER_FORMAT", "{e:?}");
        }
        assert_eq!(log.state("main"), genesis, "nothing copied");
    }
}

/// Only a refusal for want of a spec (`reason: notYet`) waits for an update. A newer record
/// setting `mask.feather` on an item whose mask the target removed is a real conflict, which no
/// update resolves.
#[test]
fn a_newer_record_hitting_a_removed_mask_is_a_conflict() {
    let matte = fin_core::AssetAdd {
        kind: fin_core::AssetKind::Matte,
        ..fin_core::AssetAdd::media(
            "$m",
            fin_core::AssetLocation::project("m/matte.mp4"),
            secs(10),
            Some(fin_core::VideoInfo::coded(1920, 1080, secs(30))),
            None,
            "fp2:2c7f9141283c3b8002d81d9766397cd850e4237dbe4eb44c21ffb157a8cfef92",
        )
    };
    let with_matte = apply(&with_clips(&[4]), vec![matte.into()]);
    let mask: Op = fin_core::MaskSet {
        item: "c1".into(),
        mask: fin_core::Mask {
            matte: with_matte.bindings["$m"].clone(),
            feather: 0.0,
            choke: 0.0,
            invert: false,
        },
        keyframes: Default::default(),
    }
    .into();
    let genesis = apply(&with_matte.project, vec![mask]).project;
    let feather: Op = ParamSet {
        item: "c1".into(),
        path: "mask.feather".into(),
        value: Some(ParamValue::Number(4.0)),
    }
    .into();
    let mut log = log_with(&genesis, feather, fin_core::SCHEMA_VERSION + 1);
    let removed = fin_core::MaskRemove { item: "c1".into() }.into();
    log.commit("main", "tx-r", "ann", vec![removed]);
    let head = log.state("main");
    for e in [
        log.merge("br", "main", "bob", "m1", false).unwrap_err(),
        log.pick("tx-e", "main", "bob", "p1").unwrap_err(),
    ] {
        assert_eq!(e.code, "CONFLICT", "{e:?}");
    }
    assert_eq!(log.state("main"), head, "nothing copied");
    // Skipping conflicts skips it: no update is waited for.
    let plan = log.merge("br", "main", "bob", "m2", true).unwrap();
    assert_eq!(plan.conflicts.len(), 1, "{:?}", plan.conflicts);
}

/// A newer record that only switches a pack effect off is the registry's `enabled` edit: it
/// copies, not `NEWER_FORMAT`.
#[test]
fn a_newer_record_switching_a_pack_effect_off_copies() {
    let added = apply_inside(&with_clips(&[4]), vec![pack_effect()]);
    let fx = added.bindings["$fx"].clone();
    let off: Op = ParamSet {
        item: "c1".into(),
        path: format!("effects.{fx}.enabled"),
        value: Some(ParamValue::Bool(false)),
    }
    .into();
    let newer = fin_core::SCHEMA_VERSION + 1;
    let mut log = log_with(&added.project, off.clone(), newer);
    log.merge("br", "main", "bob", "m1", false)
        .unwrap_or_else(|e| panic!("{e:?}"));
    let effects = &log.state("main").timelines[0].tracks[0].items[0]
        .common
        .effects;
    assert!(!effects[0].enabled);
    let mut log = log_with(&added.project, off, newer);
    log.pick("tx-e", "main", "bob", "p1")
        .unwrap_or_else(|e| panic!("{e:?}"));
}

fn lock(track: &str) -> Op {
    TrackSet {
        track: track.into(),
        path: "lock".into(),
        value: Some(ParamValue::Bool(true)),
    }
    .into()
}

fn generator_at(track: &str) -> Op {
    generator_insert("$g", track, secs(4), secs(4), InsertMode::Ripple)
}

/// Generator inserts, which this policy refuses for want of a spec, on a video and on an audio
/// track of [`with_clips`].
fn generator_inserts() -> Vec<(Project, Op, &'static str)> {
    ["t1", "t2"]
        .map(|t| (with_clips(&[4]), generator_at(t), t))
        .into()
}

/// Newer records this policy refuses for want of a spec that read no source frame, each with
/// the track it changes: an effect of a pack's kind, a set, key and unkey of its param, and a
/// generator param edit.
fn not_yet_edits() -> Vec<(Project, Op, &'static str)> {
    let added = apply_inside(&with_clips(&[4]), vec![pack_effect()]);
    let fx = added.bindings["$fx"].clone();
    let radius = format!("effects.{fx}.radius");
    let set: Op = ParamSet {
        item: "c1".into(),
        path: radius.clone(),
        value: Some(ParamValue::Number(3.0)),
    }
    .into();
    // The time form: an imported record re-applies its resolved ops, where a key form's new
    // key would name a key the target lacks.
    let key: Op = KeyframeSet::timed(
        "c1",
        &radius,
        secs(1),
        ParamValue::Number(3.0),
        Interp::Hold,
    )
    .into();
    let keyed = apply_inside(&added.project, vec![key.clone()]);
    let kf = keyed.project.timelines[0].tracks[0].items[0]
        .common
        .keyframes[&radius][0]
        .id
        .clone();
    let unkey: Op = KeyframeRemove {
        item: "c1".into(),
        path: radius,
        key: Some(kf),
        at: None,
    }
    .into();
    vec![
        (with_clips(&[4]), pack_effect(), "t1"),
        (added.project.clone(), set, "t1"),
        (added.project, key, "t1"),
        (keyed.project, unkey, "t1"),
        (with_generator(), generator_edit(), "t1"),
    ]
}

/// The track lock is judged before the spec a kind lacks (`ops::util::kind_params::kind_gate`),
/// as `effect.add` does: a newer record editing a pack effect's or a generator's param on a
/// track the target locked is the `TRACK_LOCKED` conflict the person can resolve, and a merge
/// skipping conflicts skips it, not an update to wait for (#607).
#[test]
fn a_newer_record_on_a_locked_track_is_a_lock_conflict() {
    for (genesis, op, track) in not_yet_edits() {
        let mut log = log_with(&genesis, op, fin_core::SCHEMA_VERSION + 1);
        log.commit("main", "tx-l", "ann", vec![lock(track)]);
        let head = log.state("main");
        for e in [
            log.merge("br", "main", "bob", "m1", false).unwrap_err(),
            log.pick("tx-e", "main", "bob", "p1").unwrap_err(),
        ] {
            assert_eq!(e.code, "CONFLICT", "{e:?}");
            assert_eq!(
                e.details["conflicts"][0]["reason"],
                json!("TRACK_LOCKED"),
                "{e:?}"
            );
        }
        assert_eq!(log.state("main"), head, "nothing copied");
        let plan = log
            .merge("br", "main", "bob", "m2", true)
            .unwrap_or_else(|e| panic!("{track}: {e:?}"));
        assert_eq!(plan.conflicts.len(), 1, "{:?}", plan.conflicts);
        assert_eq!(log.state("main"), head, "the record is skipped");
    }
}

/// The control: the same records, and the frame-reading ones, on an unlocked track still wait
/// for an update.
#[test]
fn the_same_newer_records_unlocked_stay_newer_format() {
    for (genesis, op, _) in not_yet_edits().into_iter().chain(frame_reading_not_yet()) {
        let mut log = log_with(&genesis, op, fin_core::SCHEMA_VERSION + 1);
        newer_additive(&log.merge("br", "main", "bob", "m1", false).unwrap_err());
        newer_additive(&log.merge("br", "main", "bob", "m2", true).unwrap_err());
        newer_additive(&log.pick("tx-e", "main", "bob", "p1").unwrap_err());
        assert_eq!(log.state("main"), genesis, "nothing copied");
    }
}

/// A client's generator insert on a locked track is `TRACK_LOCKED` before its `notYet`, as the
/// param edits are (#706). Replay runs neither check: it applies the insert as written.
#[test]
fn a_generator_insert_on_a_locked_track_is_locked_before_not_yet() {
    for (genesis, op, track) in generator_inserts() {
        let locked = apply(&genesis, vec![lock(track)]).project;
        let run = |p: &Project, mode| {
            apply_tx_mode(p, &tx(vec![op.clone()]), &mut MemIds::after(p), mode)
        };
        let e = run(&locked, ApplyMode::Client).unwrap_err();
        assert_eq!(e.code, "TRACK_LOCKED", "{track}: {e:?}");
        let e = run(&genesis, ApplyMode::Client).unwrap_err();
        assert_eq!(
            (e.code.as_str(), &e.details["reason"]),
            ("INVALID_OP", &json!("notYet"))
        );
        run(&locked, ApplyMode::Replay).unwrap_or_else(|e| panic!("{track}: {e:?}"));
    }
}

fn indexed_pack_effect() -> Op {
    let mut op = pack_effect();
    if let Op::EffectAdd(a) = &mut op {
        a.at = Some(0);
    }
    op
}

/// Newer records whose copy reads a source frame (`history::source_frame`: an insert's anchors,
/// an indexed `effect.add`'s place) and that this policy refuses for want of a spec: generator
/// inserts on a video and an audio track, and a pack effect added at an index.
fn frame_reading_not_yet() -> Vec<(Project, Op, &'static str)> {
    let mut v = generator_inserts();
    v.push((with_clips(&[4]), indexed_pack_effect(), "t1"));
    v
}

/// Client policy is judged only at the target head (#706): the source-frame read never raises
/// a `notYet`, so a newer record reading one, on a track the target locked, is the
/// `TRACK_LOCKED` conflict the head re-run raises first, and a merge skipping conflicts skips it.
#[test]
fn a_newer_frame_reading_record_on_a_locked_track_is_a_lock_conflict() {
    for (genesis, op, track) in frame_reading_not_yet() {
        let mut log = log_with(&genesis, op, fin_core::SCHEMA_VERSION + 1);
        log.commit("main", "tx-l", "ann", vec![lock(track)]);
        let head = log.state("main");
        for e in [
            log.merge("br", "main", "bob", "m1", false).unwrap_err(),
            log.pick("tx-e", "main", "bob", "p1").unwrap_err(),
        ] {
            assert_eq!(e.code, "CONFLICT", "{track}: {e:?}");
            assert_eq!(
                e.details["conflicts"][0]["reason"],
                json!("TRACK_LOCKED"),
                "{e:?}"
            );
        }
        assert_eq!(log.state("main"), head, "nothing copied");
        let plan = log
            .merge("br", "main", "bob", "m2", true)
            .unwrap_or_else(|e| panic!("{track}: {e:?}"));
        assert_eq!(plan.conflicts.len(), 1, "{:?}", plan.conflicts);
        assert_eq!(log.state("main"), head, "the record is skipped");
    }
}

/// `item.move` judges the track locks before the moved body (#706, as `item.insert`): a
/// client's move of a generator onto a locked audio track is `TRACK_LOCKED`, not the
/// generator's `TRACK_KIND_MISMATCH {reason: notYet}`, which it stays on that track unlocked.
#[test]
fn a_generator_move_onto_a_locked_track_is_locked_before_not_yet() {
    let genesis = with_generator();
    let generator = genesis.timelines[0].tracks[0]
        .items
        .iter()
        .find(|i| matches!(i.body, fin_core::ItemBody::Generator { .. }))
        .expect("the generator")
        .id
        .clone();
    let moved: Op = fin_core::ItemMove {
        item: generator,
        track: "t2".into(),
        at: secs(20),
        mode: InsertMode::Ripple,
    }
    .into();
    let run = |p: &Project| {
        apply_tx_mode(
            p,
            &tx(vec![moved.clone()]),
            &mut MemIds::after(p),
            ApplyMode::Client,
        )
    };
    let e = run(&apply(&genesis, vec![lock("t2")]).project).unwrap_err();
    assert_eq!(e.code, "TRACK_LOCKED", "{e:?}");
    let e = run(&genesis).unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["reason"]),
        ("TRACK_KIND_MISMATCH", &json!("notYet"))
    );
}

/// `item.restore` judges the track lock before the restored body (#706, as `item.insert`): an
/// adjustment item restored onto a locked audio track is `TRACK_LOCKED`, the lock a person
/// resolves, before its `TRACK_KIND_MISMATCH`.
#[test]
fn a_restore_onto_a_locked_track_is_locked_before_its_body() {
    let adjustment: Op = fin_core::ItemInsert {
        id: "$x".into(),
        track: "t1".into(),
        at: secs(4),
        duration: secs(2),
        mode: InsertMode::Ripple,
        body: fin_core::ItemBody::Adjustment {},
    }
    .into();
    let added = apply(&with_clips(&[4]), vec![adjustment]);
    let id = added.bindings["$x"].clone();
    let item = added.project.timelines[0].tracks[0]
        .items
        .iter()
        .find(|i| i.id == id)
        .expect("the adjustment")
        .clone();
    let gone = apply(
        &added.project,
        vec![
            fin_core::ItemDelete {
                item: id,
                mode: fin_core::DeleteMode::Lift,
            }
            .into(),
        ],
    )
    .project;
    let restore: Op = fin_core::ItemRestore {
        item,
        track: "t2".into(),
        mode: fin_core::DeleteMode::Lift,
    }
    .into();
    let run = |p: &Project| {
        apply_tx_mode(
            p,
            &tx(vec![restore.clone()]),
            &mut MemIds::after(p),
            ApplyMode::Internal,
        )
    };
    let e = run(&apply(&gone, vec![lock("t2")]).project).unwrap_err();
    assert_eq!(e.code, "TRACK_LOCKED", "{e:?}");
    let e = run(&gone).unwrap_err();
    assert_eq!(e.code, "TRACK_KIND_MISMATCH", "{e:?}");
}
