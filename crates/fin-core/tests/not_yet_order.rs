//! A refusal for want of a spec (`reason: notYet`, client policy) is raised where the spec
//! would be consulted, after every check that needs none (owner ruling 2026-11-25, #706; built
//! for the remaining ops in #757): a client's generator insert, a pack transition, a generator
//! moved onto a track its pack would have to allow, and a pack effect's params. So an op that
//! hits both reports the spec-free refusal, and a merge or pick of a newer record that the
//! target head makes fail a spec-free check is the conflict a person resolves (and a merge
//! skipping conflicts skips), not `NEWER_FORMAT {class: additive}` (an update to wait for).

use crate::common;

use common::memlog::MemLog;
use common::*;
use fin_core::{
    ApplyMode, CoreError, Edge, EffectAdd, InsertMode, ItemLink, ItemMove, Link, MemIds, Op,
    ParamValue, Project, TrackAdd, TrackKind, TrackSet, apply_tx_mode,
};
use serde_json::json;

fn client(p: &Project, op: &Op) -> Result<(), CoreError> {
    apply_tx_mode(
        p,
        &tx(vec![op.clone()]),
        &mut MemIds::after(p),
        ApplyMode::Client,
    )
    .map(|_| ())
}

fn code(e: &CoreError) -> (&str, &serde_json::Value) {
    (e.code.as_str(), &e.details["reason"])
}

/// A log whose `br` holds `op` as an edit `tx-e` written one model step later, forked from
/// `main` at `genesis` (as `merge_newer_policy.rs`).
fn log_with(genesis: &Project, op: Op) -> MemLog {
    let mut scratch = MemLog::new(genesis.clone());
    let rec = scratch.append_link("main", "tx-e", "ann", Link::Edit, vec![op]);
    let mut record = rec.record;
    record.schema_version = fin_core::SCHEMA_VERSION + 1;
    let mut log = MemLog::new(genesis.clone());
    log.fork("br", "main", 0);
    log.import("br", record);
    log
}

/// After `main` commits `ops`, merging or picking the newer record is the conflict `reason`
/// (not `NEWER_FORMAT`), which a merge skipping conflicts skips.
fn copy_conflicts(genesis: &Project, op: Op, ops: Vec<Op>, reason: &str) {
    let mut log = log_with(genesis, op);
    log.commit("main", "tx-m", "ann", ops);
    let head = log.state("main");
    for e in [
        log.merge("br", "main", "bob", "m1", false).unwrap_err(),
        log.pick("tx-e", "main", "bob", "p1").unwrap_err(),
    ] {
        assert_eq!(e.code, "CONFLICT", "{e:?}");
        assert_eq!(e.details["conflicts"][0]["reason"], json!(reason), "{e:?}");
    }
    assert_eq!(log.state("main"), head, "nothing copied");
    let plan = log
        .merge("br", "main", "bob", "m2", true)
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(plan.conflicts.len(), 1, "{:?}", plan.conflicts);
    assert_eq!(log.state("main"), head, "the record is skipped");
}

// item.insert

#[test]
fn a_generator_insert_is_judged_on_its_position_before_not_yet() {
    let p = with_clips(&[4]);
    let inside = generator_insert("$g", "t1", secs(2), secs(2), InsertMode::Ripple);
    let e = client(&p, &inside).unwrap_err();
    assert_eq!(e.code, "INSERT_INSIDE_CLIP", "{e:?}");
    let before = generator_insert("$g", "t1", secs(-1), secs(2), InsertMode::Ripple);
    let e = client(&p, &before).unwrap_err();
    assert_eq!(code(&e), ("INVALID_RANGE", &json!(null)), "{e:?}");
    // Where every spec-free check passes, the spec is what is missing.
    let fine = generator_insert("$g", "t1", secs(4), secs(2), InsertMode::Ripple);
    let e = client(&p, &fine).unwrap_err();
    assert_eq!(code(&e), ("INVALID_OP", &json!("notYet")), "{e:?}");
}

/// A newer generator insert in a gap the target's overwrite filled.
#[test]
fn a_newer_generator_insert_inside_a_target_clip_is_a_conflict() {
    let genesis = with_clips(&[4]);
    let op = generator_insert("$g", "t1", secs(10), secs(2), InsertMode::Ripple);
    let mut cover = insert("$x", "t1", secs(8), "a1", secs(0), secs(4));
    if let Op::ItemInsert(i) = &mut cover {
        i.mode = InsertMode::Overwrite;
    }
    copy_conflicts(&genesis, op, vec![cover], "INSERT_INSIDE_CLIP");
}

// transition.set

/// A `transition.set` of pack kind `@acme/fx:wipe` between `c1` and `c2`, from JSON as a
/// record carries it.
fn pack_transition(duration: &str) -> Op {
    serde_json::from_value(json!({
        "op": "transition.set", "id": "$tr", "track": "t1", "between": ["c1", "c2"],
        "kind": "@acme/fx:wipe", "duration": duration, "params": { "angle": 45.0 }
    }))
    .expect("a pack transition.set decodes")
}

#[test]
fn a_pack_transition_is_judged_on_its_fit_before_not_yet() {
    let p = with_sourced(&[(4, 10), (4, 10)]);
    let e = client(&p, &pack_transition("6")).unwrap_err();
    assert_eq!(code(&e), ("INVALID_RANGE", &json!(null)), "{e:?}");
    let e = client(&p, &pack_transition("1")).unwrap_err();
    assert_eq!(code(&e), ("INVALID_OP", &json!("notYet")), "{e:?}");
}

/// A built-in kind's params wait for a spec too: a misfit is reported first.
#[test]
fn a_builtin_transition_with_params_is_judged_on_its_fit_first() {
    let p = with_sourced(&[(4, 10), (4, 10)]);
    let with_params = |duration: &str| -> Op {
        serde_json::from_value(json!({
            "op": "transition.set", "id": "$tr", "track": "t1", "between": ["c1", "c2"],
            "kind": "dissolve", "duration": duration, "params": { "angle": 45.0 }
        }))
        .unwrap()
    };
    let e = client(&p, &with_params("6")).unwrap_err();
    assert_eq!(code(&e), ("INVALID_RANGE", &json!(null)), "{e:?}");
    let e = client(&p, &with_params("1")).unwrap_err();
    assert_eq!(code(&e), ("INVALID_OP", &json!("notYet")), "{e:?}");
}

/// A newer pack transition whose neighbour the target trimmed shorter than it.
#[test]
fn a_newer_pack_transition_that_no_longer_fits_is_a_conflict() {
    let genesis = with_sourced(&[(4, 10), (4, 10)]);
    let shorter = trim("c2", Edge::End, secs(-3));
    copy_conflicts(
        &genesis,
        pack_transition("2"),
        vec![shorter],
        "INVALID_RANGE",
    );
}

// item.move

/// `with_clips(&[4])` plus a generator `g_id` at 4 on `t1`, linked with clip `x` on a second
/// video track (returned).
fn linked_generator() -> (Project, String, String) {
    let base = apply(
        &with_clips(&[4]),
        vec![
            TrackAdd {
                id: "$v".into(),
                timeline: "tl1".into(),
                kind: TrackKind::Video,
                index: None,
                name: None,
            }
            .into(),
            insert("$x", "$v", secs(4), "a1", secs(0), secs(4)),
        ],
    );
    let (v, x) = (base.bindings["$v"].clone(), base.bindings["$x"].clone());
    let g = generator_insert("$g", "t1", secs(4), secs(4), InsertMode::Ripple);
    let with_g = apply_inside(&base.project, vec![g]);
    let g_id = with_g.bindings["$g"].clone();
    let link: Op = ItemLink {
        items: vec![g_id.clone(), x],
        id: "$l".into(),
    }
    .into();
    (apply(&with_g.project, vec![link]).project, g_id, v)
}

fn move_generator(g_id: &str, at: i64) -> Op {
    ItemMove {
        item: g_id.into(),
        track: "t2".into(),
        at: secs(at),
        mode: InsertMode::Overwrite,
    }
    .into()
}

fn lock(track: &str) -> Op {
    TrackSet {
        track: track.into(),
        path: "lock".into(),
        value: Some(ParamValue::Bool(true)),
    }
    .into()
}

#[test]
fn a_generator_move_is_judged_on_its_members_before_not_yet() {
    let (p, g_id, v) = linked_generator();
    let e = client(&p, &move_generator(&g_id, -1)).unwrap_err();
    assert_eq!(code(&e), ("INVALID_RANGE", &json!(null)), "{e:?}");
    let locked = apply(&p, vec![lock(&v)]).project;
    let e = client(&locked, &move_generator(&g_id, 6)).unwrap_err();
    assert_eq!(e.code, "TRACK_LOCKED", "{e:?}");
    let e = client(&p, &move_generator(&g_id, 6)).unwrap_err();
    assert_eq!(code(&e), ("TRACK_KIND_MISMATCH", &json!("notYet")), "{e:?}");
}

/// The moves' own position checks come before `notYet` too: a ripple move of the generator
/// onto the audio track `t2`, landing inside a clip there, is `INSERT_INSIDE_CLIP` (raised by
/// the move itself, after the members' plan).
#[test]
fn a_generator_ripple_move_inside_a_clip_is_judged_before_not_yet() {
    let (p, g_id, _) = linked_generator();
    let p = apply(
        &p,
        vec![insert("$y", "t2", secs(0), "a1", secs(0), secs(10))],
    )
    .project;
    let ripple = ItemMove {
        item: g_id.clone(),
        track: "t2".into(),
        at: secs(2),
        mode: InsertMode::Ripple,
    }
    .into();
    let e = client(&p, &ripple).unwrap_err();
    assert_eq!(e.code, "INSERT_INSIDE_CLIP", "{e:?}");
}

/// A newer move of a generator onto an audio track, whose linked member's track the target
/// locked.
#[test]
fn a_newer_generator_move_with_a_locked_member_is_a_lock_conflict() {
    let (genesis, g_id, v) = linked_generator();
    copy_conflicts(
        &genesis,
        move_generator(&g_id, 6),
        vec![lock(&v)],
        "TRACK_LOCKED",
    );
}

// effect.add

fn pack_effect(params: &[(&str, f64)]) -> Op {
    EffectAdd {
        item: "c1".into(),
        id: "$fx".into(),
        kind: "@acme/fx:glow".into(),
        at: None,
        params: params
            .iter()
            .map(|(k, v)| (k.to_string(), ParamValue::Number(*v)))
            .collect(),
    }
    .into()
}

#[test]
fn a_pack_effect_is_judged_on_its_params_bounds_before_not_yet() {
    let p = with_clips(&[4]);
    let e = client(&p, &pack_effect(&[("a.b", 1.0)])).unwrap_err();
    assert_ne!(e.details["reason"], json!("notYet"), "{e:?}");
    assert_eq!(e.code, "INVALID_OP", "{e:?}");
    let names: Vec<String> = (0..300).map(|i| format!("p{i}")).collect();
    let many: Vec<(&str, f64)> = names.iter().map(|n| (n.as_str(), 1.0)).collect();
    let e = client(&p, &pack_effect(&many)).unwrap_err();
    assert_ne!(e.details["reason"], json!("notYet"), "{e:?}");
    let e = client(&p, &pack_effect(&[("radius", 2.0)])).unwrap_err();
    assert_eq!(code(&e), ("PARAM_UNKNOWN", &json!("notYet")), "{e:?}");
}
