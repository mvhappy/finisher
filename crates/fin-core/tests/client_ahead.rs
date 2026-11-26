//! #720 (owner ruling 2026-11-25, option 1): a client one additive model step ahead sends at its
//! own version with its floor; this code meets the floor, reads the edit strictly, and commits it
//! at its own version, or refuses that one edit `EDIT_TOO_NEW` naming the op or key and both
//! versions. Without a floor, or with one above this code, today's `SCHEMA_VERSION` refusal stays.

mod common;

use common::project;
use fin_core::upgrade::{
    RECORD_FLOOR_KEY, UNKNOWN_TO_THIS_MODEL, accept_ahead, edit_too_new, too_new_at_apply,
};
use fin_core::{CoreError, MemIds, SCHEMA_VERSION, Tx, apply_tx, check_tx_fields};
use serde_json::{Value, json};

const NEXT: u32 = SCHEMA_VERSION + 1;

fn marker() -> Value {
    json!({ "op": "marker.add", "id": "$m", "timeline": "tl1", "at": "1", "label": "ahead" })
}

fn sent(version: u32, floor: Option<u32>, ops: Value) -> Value {
    let mut tx = json!({ "txId": "t1", "author": "a", "branch": "main", "baseRev": 0,
                         "schemaVersion": version, "ops": ops });
    if let Some(f) = floor {
        tx[RECORD_FLOOR_KEY] = json!(f);
    }
    tx
}

/// The strict read `fin-node`'s `parse_tx` runs: decode, then refuse any key nothing read.
fn strict(input: &Value) -> Result<Tx, CoreError> {
    let tx: Tx = serde_json::from_value(input.clone())
        .map_err(|e| CoreError::new("INVALID_OP", format!("transaction does not decode: {e}")))?;
    check_tx_fields(input, &serde_json::to_value(&tx).unwrap())?;
    Ok(tx)
}

#[test]
fn plain_ops_one_step_ahead_with_a_met_floor_are_read_at_this_version() {
    let mut tx = sent(NEXT, Some(SCHEMA_VERSION), json!([marker()]));
    assert_eq!(accept_ahead(&mut tx).unwrap(), Some(NEXT));
    assert_eq!(tx["schemaVersion"], json!(SCHEMA_VERSION));
    assert!(tx.get(RECORD_FLOOR_KEY).is_none(), "{tx}");
    let tx = strict(&tx).unwrap();
    assert_eq!(tx.schema_version, SCHEMA_VERSION);
    let p = project();
    let a = apply_tx(&p, &tx, &mut MemIds::after(&p)).unwrap();
    assert_eq!(a.project.timelines[0].markers.len(), 1);
}

#[test]
fn a_floor_below_this_version_is_met_too() {
    let mut tx = sent(NEXT + 1, Some(SCHEMA_VERSION - 1), json!([marker()]));
    assert_eq!(accept_ahead(&mut tx).unwrap(), Some(NEXT + 1));
    assert_eq!(tx["schemaVersion"], json!(SCHEMA_VERSION));
}

#[test]
fn no_floor_or_a_floor_above_keeps_the_stamp_for_the_schema_refusal() {
    for floor in [None, Some(NEXT)] {
        let mut tx = sent(NEXT, floor, json!([marker()]));
        assert_eq!(accept_ahead(&mut tx).unwrap(), None, "{floor:?}");
        assert_eq!(tx["schemaVersion"], json!(NEXT), "{floor:?}");
        assert!(tx.get(RECORD_FLOOR_KEY).is_none(), "{tx}");
        let e = strict(&tx)
            .and_then(|t| apply_tx(&project(), &t, &mut MemIds::after(&project())))
            .unwrap_err();
        assert_eq!(e.code, "SCHEMA_VERSION", "{floor:?}: {e:?}");
    }
}

#[test]
fn a_floor_at_or_below_this_version_is_taken_off_a_current_tx() {
    let mut tx = sent(SCHEMA_VERSION, Some(SCHEMA_VERSION - 1), json!([marker()]));
    assert_eq!(accept_ahead(&mut tx).unwrap(), None);
    assert!(tx.get(RECORD_FLOOR_KEY).is_none(), "{tx}");
    assert_eq!(strict(&tx).unwrap().schema_version, SCHEMA_VERSION);
}

#[test]
fn a_floor_that_is_not_a_version_at_or_below_the_stamp_is_invalid_op() {
    for floor in [json!("9"), json!(-1), json!(NEXT + 1)] {
        let mut tx = sent(NEXT, None, json!([marker()]));
        tx[RECORD_FLOOR_KEY] = floor.clone();
        let e = accept_ahead(&mut tx).unwrap_err();
        assert_eq!(e.code, "INVALID_OP", "{floor}");
        assert_eq!(e.details["path"], json!("/minSchemaVersion"), "{floor}");
    }
}

fn refused(ops: Value, extra: Option<(&str, Value)>) -> CoreError {
    let mut tx = sent(NEXT, Some(SCHEMA_VERSION), ops);
    if let Some((k, v)) = extra {
        tx[k] = v;
    }
    let client = accept_ahead(&mut tx).unwrap().expect("restamped");
    let cause = strict(&tx).unwrap_err();
    edit_too_new(&tx, client, &cause)
}

fn assert_too_new(e: &CoreError, details: Value) {
    assert_eq!(e.code, "EDIT_TOO_NEW", "{e:?}");
    assert_eq!(e.details, details);
    assert!(e.message.contains("server update needed"), "{}", e.message);
    assert_eq!(
        e.fix.as_deref(),
        Some(format!("update the server to model schema {NEXT}").as_str())
    );
}

#[test]
fn an_unknown_op_is_edit_too_new_naming_it() {
    let e = refused(json!([marker(), { "op": "future.op", "value": 1 }]), None);
    assert_too_new(
        &e,
        json!({ "serverSchema": SCHEMA_VERSION, "clientSchema": NEXT, "op": "future.op" }),
    );
    assert!(e.message.contains("future.op"), "{}", e.message);
}

#[test]
fn an_unread_key_of_an_op_is_edit_too_new_naming_both() {
    let mut m = marker();
    m["glow"] = json!(true);
    let e = refused(json!([m]), None);
    assert_too_new(
        &e,
        json!({ "serverSchema": SCHEMA_VERSION, "clientSchema": NEXT, "op": "marker.add",
                "key": "glow" }),
    );
}

#[test]
fn an_unread_key_of_the_tx_is_edit_too_new_naming_it() {
    let e = refused(json!([marker()]), Some(("futureField", json!(1))));
    assert_too_new(
        &e,
        json!({ "serverSchema": SCHEMA_VERSION, "clientSchema": NEXT, "key": "futureField" }),
    );
}

#[test]
fn a_known_op_whose_value_does_not_decode_names_the_op() {
    let mut m = marker();
    m["at"] = json!({ "future": "time" });
    let e = refused(json!([m]), None);
    assert_too_new(
        &e,
        json!({ "serverSchema": SCHEMA_VERSION, "clientSchema": NEXT, "op": "marker.add" }),
    );
}

/// Review finding 6: a floor is a model schema version, so 0 (below the first) is refused.
#[test]
fn a_floor_of_zero_is_invalid_op() {
    let mut tx = sent(NEXT, Some(0), json!([marker()]));
    let e = accept_ahead(&mut tx).unwrap_err();
    assert_eq!(e.code, "INVALID_OP", "{e:?}");
    assert_eq!(e.details["path"], json!("/minSchemaVersion"));
}

/// Review finding 3: a tx from a client ahead that fails for a reason no op and no key explains
/// (a missing `txId`, a wrong-typed `baseRev`) is malformed, not newer: it keeps `INVALID_OP`.
#[test]
fn a_malformed_tx_ahead_keeps_invalid_op() {
    let mut missing = sent(NEXT, Some(SCHEMA_VERSION), json!([marker()]));
    missing.as_object_mut().unwrap().remove("txId");
    let mut wrong = sent(NEXT, Some(SCHEMA_VERSION), json!([marker()]));
    wrong["baseRev"] = json!("zero");
    for mut tx in [missing, wrong] {
        let client = accept_ahead(&mut tx).unwrap().expect("restamped");
        let cause = strict(&tx).unwrap_err();
        let e = edit_too_new(&tx, client, &cause);
        assert_eq!(e.code, "INVALID_OP", "{tx}: {e:?}");
        assert_eq!(e.message, cause.message);
    }
}

/// A key named only by its JSON pointer (no `field`) is unescaped: `~1` then `~0` (RFC 6901).
#[test]
fn a_pointer_key_is_unescaped() {
    let tx = sent(NEXT, None, json!([marker()]));
    for (path, key) in [
        ("/ops/0/a~1b", "a/b"),
        ("/ops/0/a~0b", "a~b"),
        ("/ops/0/x~01", "x~1"),
    ] {
        let cause = CoreError::new("INVALID_OP", "unread").with_details(json!({ "path": path }));
        let e = edit_too_new(&tx, NEXT, &cause);
        assert_eq!(
            e.details,
            json!({ "serverSchema": SCHEMA_VERSION, "clientSchema": NEXT, "op": "marker.add",
                    "key": key }),
            "{path}"
        );
    }
}

/// Review finding 4: an edit ahead that decodes but names a parameter (or effect kind) this
/// model has no spec for fails at apply with `PARAM_UNKNOWN`; for a restamped edit that is
/// `EDIT_TOO_NEW` naming the path. Other apply refusals keep their code.
#[test]
fn an_unknown_param_at_apply_is_edit_too_new_naming_the_path() {
    let set = json!({ "op": "timeline.set", "timeline": "tl1", "path": "futureParam",
                      "value": 1 });
    let mut tx = sent(NEXT, Some(SCHEMA_VERSION), json!([set]));
    let client = accept_ahead(&mut tx).unwrap().expect("restamped");
    let read = strict(&tx).expect("decodes at this version");
    let p = project();
    let cause = apply_tx(&p, &read, &mut MemIds::after(&p)).unwrap_err();
    assert_eq!(cause.code, "PARAM_UNKNOWN", "{cause:?}");
    let e = too_new_at_apply(client, cause);
    assert_too_new(
        &e,
        json!({ "serverSchema": SCHEMA_VERSION, "clientSchema": NEXT, "key": "futureParam" }),
    );
    assert!(e.message.contains("futureParam"), "{}", e.message);
    // An effect kind this model does not know names the kind.
    let kind = CoreError::new("PARAM_UNKNOWN", "no effect kind future.glow")
        .with_details(json!({ "reason": "notYet", "path": "", "kind": "future.glow" }));
    assert_eq!(
        too_new_at_apply(NEXT, kind).details["key"],
        json!("future.glow")
    );
    // Only the "unknown to this model" refusals are mapped.
    assert_eq!(UNKNOWN_TO_THIS_MODEL, ["PARAM_UNKNOWN"]);
    let other = CoreError::new("NOT_FOUND", "no timeline tl9");
    assert_eq!(too_new_at_apply(NEXT, other).code, "NOT_FOUND");
}
