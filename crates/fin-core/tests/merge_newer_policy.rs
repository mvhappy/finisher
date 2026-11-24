//! A merge or cherry-pick re-runs a copied edit as a client's (`merge::rerun_mode`). A newer
//! model's record this code read in full may still hold what this build's client policy
//! refuses because it has no spec for it yet: a generator param edit (`INVALID_OP {reason:
//! notYet}`) or an effect of a pack's kind (`PARAM_UNKNOWN`). Copying it is then
//! `NEWER_FORMAT {class: "additive"}` ("update needed"), not a conflict the person could
//! resolve. The same record at this schema is the ordinary policy conflict.

mod common;

use common::memlog::MemLog;
use common::*;
use fin_core::{CoreError, EffectAdd, InsertMode, Link, Op, ParamSet, ParamValue, Project};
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
