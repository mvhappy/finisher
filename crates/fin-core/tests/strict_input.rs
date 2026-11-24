//! CORE-2: client and plugin input is strict about keys. A key with no decoded counterpart
//! (a typo such as `vaule`) is `INVALID_OP` naming its path; stored records stay lenient.

use fin_core::{Op, Tx, check_op_fields, check_tx_fields, upcast_record};
use serde_json::{Value, json};

fn tx(ops: Value) -> Value {
    json!({
        "txId": "t1", "author": "a", "branch": "main", "baseRev": 0,
        "schemaVersion": fin_core::SCHEMA_VERSION, "ops": ops,
    })
}

fn check(input: &Value) -> Result<(), fin_core::CoreError> {
    let decoded: Tx = serde_json::from_value(input.clone()).expect("decodes");
    check_tx_fields(input, &serde_json::to_value(&decoded).unwrap())
}

#[test]
fn misspelled_param_value_is_refused_not_reset() {
    let input = tx(json!([{ "op": "param.set", "item": "c1", "path": "opacity", "vaule": 0.5 }]));
    // The bug: it decodes, as a reset of `opacity`.
    let decoded: Tx = serde_json::from_value(input.clone()).unwrap();
    assert!(matches!(&decoded.ops[0], Op::ParamSet(s) if s.value.is_none()));
    let e = check(&input).unwrap_err();
    assert_eq!(e.code, "INVALID_OP");
    assert_eq!(e.details["path"], "/ops/0/vaule");
    assert_eq!(e.details["field"], "vaule");
    assert!(e.fix.as_deref().unwrap_or("").contains("vaule"));
}

#[test]
fn unknown_top_level_and_nested_keys_are_refused() {
    let mut top = tx(json!([]));
    top["baseRevision"] = json!(3);
    assert_eq!(check(&top).unwrap_err().details["path"], "/baseRevision");

    // Inside a nested value: an asset reference of a param (an untagged enum variant).
    let nested = tx(json!([{
        "op": "param.set", "item": "c1", "path": "effects.fx1.lut",
        "value": { "asset": "a1", "assett": "a2" },
    }]));
    assert_eq!(
        check(&nested).unwrap_err().details["path"],
        "/ops/0/value/assett"
    );

    // In a later op, after a valid one.
    let later = tx(json!([
        { "op": "param.set", "item": "c1", "path": "opacity", "value": 0.5 },
        { "op": "item.delete", "item": "c1", "mode": "lift", "ripple": true },
    ]));
    assert_eq!(check(&later).unwrap_err().details["path"], "/ops/1/ripple");
}

/// #316: a typo inside a style's copied area is refused from a client, as any nested key.
#[test]
fn a_typo_inside_a_safe_area_is_refused() {
    let area =
        json!({ "width": 1080, "height": 1920, "top": 1, "bottom": 2, "left": 3, "right": 4 });
    let mut typo = area.clone();
    typo["rigth"] = json!(4);
    let bad = tx(json!([{ "op": "style.setSafeArea", "style": "st1", "area": typo }]));
    assert_eq!(
        check(&bad).unwrap_err().details["path"],
        "/ops/0/area/rigth"
    );
    let bad = tx(json!([{ "op": "style.add", "id": "$s", "name": "N", "safeArea": typo }]));
    assert_eq!(
        check(&bad).unwrap_err().details["path"],
        "/ops/0/safeArea/rigth"
    );
    let good = tx(json!([
        { "op": "style.add", "id": "$s", "name": "N", "safeArea": area, "origin": "preset:bold" },
        { "op": "style.setSafeArea", "style": "$s", "area": area },
        { "op": "style.setSafeArea", "style": "$s" },
    ]));
    check(&good).unwrap();
}

#[test]
fn known_keys_written_as_defaults_pass() {
    // `null` for an optional field, an alias of a clip op and an omitted default all decode
    // to something without the key: they are known, not unknown.
    let input = tx(json!([
        { "op": "param.set", "item": "c1", "path": "opacity", "value": null },
        { "op": "clip.delete", "clip": "c2" },
    ]));
    check(&input).unwrap();
    let mut with_nulls = tx(json!([]));
    with_nulls["argsHash"] = Value::Null;
    with_nulls["via"] = Value::Null;
    check(&with_nulls).unwrap();
}

#[test]
fn plugin_ops_are_checked_with_their_index() {
    let op = json!({ "op": "param.set", "item": "c1", "path": "opacity", "valeu": 1 });
    let decoded = serde_json::to_value(serde_json::from_value::<Op>(op.clone()).unwrap()).unwrap();
    let e = check_op_fields(2, &op, &decoded).unwrap_err();
    assert_eq!(e.details["path"], "/ops/2/valeu");
}

#[test]
fn stored_records_with_unknown_keys_still_decode() {
    // Strictness is for new input only: a stored record keeps decoding leniently.
    let op = json!({ "op": "param.set", "item": "c1", "path": "opacity", "vaule": 0.5 });
    let record = json!({
        "txId": "t1", "seq": 1, "kind": "edit", "schemaVersion": 6, "parentHash": null,
        "author": "a", "committedAt": 0, "intent": tx(json!([op.clone()])),
        "resolved": [op], "inverse": [], "bindings": {},
    });
    let record = upcast_record(record).expect("an old record still reads");
    assert_eq!(record.resolved.len(), 1);
}
