//! `fin_core::normalize` (plan 4C Decision 6): the `clip.*` client aliases become `item.*` ops
//! at the commit entry, and a schema-1 client tx of schema-1 op kinds is upgraded.
// A test here reads a tx at schema 9 and is off in the test-only breaking skew build (#317),
// which leaves its helpers unused there.
#![cfg_attr(feature = "test-skew-breaking", allow(unused_imports, dead_code))]

use crate::common;

use common::*;
use fin_core::{
    ApplyMode, AssetKind, Edge, MemIds, Op, SCHEMA_VERSION, Tx, apply_tx_mode, normalize,
};
use serde_json::json;

fn aliases() -> Vec<Op> {
    vec![
        Op::ClipInsert {
            id: "$c".into(),
            track: "t1".into(),
            at: secs(5),
            asset: "a1".into(),
            source_in: secs(1),
            duration: secs(2),
        },
        Op::ClipTrim {
            clip: "c1".into(),
            edge: Edge::Start,
            delta: secs(1),
        },
        Op::ClipDelete { clip: "c1".into() },
    ]
}

#[test]
fn normalize_maps_aliases() {
    let got = normalize(tx(aliases())).unwrap();
    assert_eq!(
        got.ops,
        [
            insert("$c", "t1", secs(5), "a1", secs(1), secs(2)),
            trim("c1", Edge::Start, secs(1)),
            delete("c1"),
        ]
    );
    // Everything else is untouched; normalising twice changes nothing.
    let mut want = tx(Vec::new());
    want.ops = got.ops.clone();
    assert_eq!(got, want);
    assert_eq!(normalize(got.clone()).unwrap(), got);
    // An alias applies as the op it stands for.
    let p = with_clips(&[5]);
    let via_alias = apply(&p, aliases());
    let via_items = apply(&p, got.ops);
    assert_eq!(via_alias, via_items);
}

fn v1_tx(ops: serde_json::Value) -> Tx {
    serde_json::from_value(json!({
        "txId": "tx-1", "author": "old-fin", "branch": "main", "baseRev": 3,
        "schemaVersion": 1, "argsHash": format!("blake3:{}", "0".repeat(64)), "ops": ops
    }))
    .unwrap()
}

/// Schema 9 names an asset's file by location (arch D40): a schema-1 `asset.add` (which named
/// it by path) is refused as the client-op step from 8 refuses a schema-8 one. A schema-1 tx
/// written in the old shape does not even decode.
#[test]
fn a_v1_asset_add_is_refused() {
    let old: Result<Tx, _> = serde_json::from_value(json!({
        "txId": "tx-1", "author": "old-fin", "branch": "main", "baseRev": 3, "schemaVersion": 1,
        "ops": [{ "op": "asset.add", "id": "$a", "path": "/m.mov", "duration": "10",
                  "audio": { "sampleRate": 48000, "channels": 2 }, "fingerprint": "fp" }]
    }));
    assert!(old.is_err());
    let t = v1_tx(json!([
        { "op": "clip.trim", "clip": "c1", "edge": "end", "delta": "-1" },
        { "op": "asset.add", "id": "$a", "location": { "root": { "kind": "project" }, "path": "m.mov" },
          "duration": "10", "audio": { "sampleRate": 48000, "channels": 2 }, "fingerprint": fp('a') }
    ]));
    let Op::AssetAdd(a) = &t.ops[1] else {
        panic!("{:?}", t.ops)
    };
    assert_eq!(a.kind, AssetKind::Media, "a v1 asset.add names no kind");
    let e = normalize(t).unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details),
        (
            "SCHEMA_VERSION",
            &json!({ "expected": SCHEMA_VERSION, "actual": 1, "op": "asset.add", "opIndex": 1,
                     "reason": "assetLocation" })
        )
    );
}

#[test]
fn v1_client_tx_is_accepted_and_upgraded() {
    let t = v1_tx(json!([
        { "op": "clip.insert", "id": "$c", "track": "t1", "at": "0", "asset": "a1",
          "sourceIn": "0", "duration": "4" },
        { "op": "clip.trim", "clip": "$c", "edge": "end", "delta": "-1" }
    ]));
    let got = normalize(t.clone()).unwrap();
    assert_eq!(got.schema_version, SCHEMA_VERSION);
    assert_eq!(
        (&got.tx_id, &got.author, got.base_rev, &got.args_hash),
        (&t.tx_id, &t.author, t.base_rev, &t.args_hash),
        "ids, base and argsHash are untouched"
    );
    let names: Vec<&str> = got.ops.iter().map(Op::name).collect();
    assert_eq!(names, ["item.insert", "item.trim"]);
    let p = apply(&project(), vec![av_asset("$a", secs(10))]).project;
    let a = apply_tx_mode(&p, &got, &mut MemIds::after(&p), ApplyMode::Client).unwrap();
    assert_eq!(clip(&a.project, "c1").duration, secs(3));
    // Unnormalised, a schema-1 tx is refused by the apply.
    let e = apply_tx_mode(&p, &t, &mut MemIds::after(&p), ApplyMode::Client).unwrap_err();
    assert_eq!(e.code, "SCHEMA_VERSION");
}

#[test]
fn v1_tx_with_a_v2_op_is_refused() {
    let mut t = tx(vec![delete("c1")]);
    t.schema_version = 1;
    let e = normalize(t).unwrap_err();
    assert_eq!(e.code, "SCHEMA_VERSION");
    assert_eq!(
        (&e.details["op"], &e.details["opIndex"]),
        (&json!("item.delete"), &json!(0))
    );
    // Other versions are the apply's to refuse.
    let mut t = tx(aliases());
    t.schema_version = SCHEMA_VERSION + 1;
    assert_eq!(normalize(t.clone()).unwrap(), t);
}

#[test]
fn alias_outside_client_mode_is_invalid_op() {
    let p = with_clips(&[5]);
    for mode in [ApplyMode::Internal, ApplyMode::Replay] {
        for op in aliases() {
            let e =
                apply_tx_mode(&p, &tx(vec![op.clone()]), &mut MemIds::after(&p), mode).unwrap_err();
            assert_eq!(e.code, "INVALID_OP", "{op:?} in {mode:?}");
            assert_eq!(e.details["op"], op.name());
        }
    }
}

/// Review of Task 7 (S1): the stored intent's values are canonical, so its bytes agree with
/// the state the insert makes: `-0.0` becomes `0.0`; a non-finite number is refused with its
/// op's index.
#[test]
fn normalize_makes_insert_values_canonical() {
    let graphic = |x: f64| -> Op {
        fin_core::ItemInsert {
            id: "$g".into(),
            track: "t1".into(),
            at: secs(0),
            duration: secs(1),
            mode: fin_core::InsertMode::Overwrite,
            body: fin_core::ItemBody::Graphic {
                asset: "a1".into(),
                slots: [("x".to_string(), fin_core::ParamValue::Vec2([x, 1.0]))].into(),
                source_in: fin_core::Rational::zero(),
            },
        }
        .into()
    };
    let got = normalize(tx(vec![delete("c1"), graphic(-0.0)])).unwrap();
    let Op::ItemInsert(i) = &got.ops[1] else {
        panic!("{:?}", got.ops)
    };
    let fin_core::ItemBody::Graphic { slots, .. } = &i.body else {
        panic!("{i:?}")
    };
    let fin_core::ParamValue::Vec2([x, _]) = slots["x"] else {
        panic!("{slots:?}")
    };
    assert_eq!(x.to_bits(), 0.0f64.to_bits());
    assert!(
        serde_json::to_string(&got.ops[1])
            .unwrap()
            .contains("[0.0,1.0]")
    );
    let e = normalize(tx(vec![delete("c1"), graphic(f64::NAN)])).unwrap_err();
    assert_eq!(e.code, "INVALID_RANGE");
    assert_eq!(
        (&e.details["path"], &e.details["opIndex"]),
        (&json!("slots.x"), &json!(1))
    );
}

/// CORE-3: an older schema is committed at the current one only when every step up is an
/// identity for client txs. Since 12 → 13 (#728: a client's `caption.merge` at 12 kept a
/// source) no older tx is: it is left at its schema and the apply refuses it `SCHEMA_VERSION`
/// naming both, until `fin` and the WASM client adopt `upcast_client_tx` (sub-project 9), which
/// refuses only the merge. Newer and unknown versions likewise. A tx at 14 is the exception:
/// it crosses only the additive 14 → 15 (the content language, sub-project 9 O19) and is
/// committed at the current schema, as is one at the real schema under the test-only additive
/// skew step (#317).
// The breaking skew step (#317) refuses the tx at the real schema too.
#[cfg(not(feature = "test-skew-breaking"))]
#[test]
fn client_tx_at_an_older_schema_is_refused_by_the_apply() {
    let p = with_clips(&[5, 5]);
    // The schema past the last step that is no identity for client txs (13 → 14).
    let identities_from = 14;
    for v in identities_from..SCHEMA_VERSION {
        let mut t = tx(vec![trim("c1", Edge::End, secs(-1))]);
        t.schema_version = v;
        let n = normalize(t).unwrap();
        assert_eq!(n.schema_version, SCHEMA_VERSION, "schema {v}");
        apply_tx_mode(&p, &n, &mut MemIds::after(&p), ApplyMode::Client).unwrap();
    }
    for v in (0..identities_from)
        .filter(|&v| v != 1)
        .chain([SCHEMA_VERSION + 1])
    {
        let mut t = tx(vec![trim("c1", Edge::End, secs(-1))]);
        t.schema_version = v;
        let n = normalize(t).unwrap();
        assert_eq!(n.schema_version, v, "schema {v}");
        let e = apply_tx_mode(&p, &n, &mut MemIds::after(&p), ApplyMode::Client).unwrap_err();
        assert_eq!(e.code, "SCHEMA_VERSION", "schema {v}");
    }
}
