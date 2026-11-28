//! Client-op upcasters (arch D45, D39; plugins-first-class §3.14, §7.5; #311): ops a client
//! wrote at an older model schema, brought up to `SCHEMA_VERSION` before they decode, so the
//! promise of one host-API major back holds for writes. A plugin's ops come through here today
//! (`fin-node` `plugin_calls.rs`); `fin`, the WASM client and the mobile client adopt it with
//! sub-project 9 (they keep `client_tx_upgrades` until then).
//!
//! Each step from schema `v` to `v + 1` is either a table entry ([`ClientOpStep`]), which
//! rewrites the ops as JSON (so a shape the current types no longer decode can still be read),
//! or an identity declared in [`super::CLIENT_TX_IDENTITY_FROM`], the one list of identity
//! steps (a schema bump adds its `from` there). Anything else is a breaking step (D39): ops
//! from below it cannot be read. The steps 2 → 3 through 7 → 8 are identities, and 1 → 2 is
//! `ops::normalize`'s, for client transactions older than any plugin. 8 → 9 is the table's
//! first entry ([`super::client_ops_v8`], arch D40): every op passes but `asset.add`,
//! `asset.update` and `asset.hash`, which it refuses (`actual`: the tx's own stamp). 12 → 13
//! ([`super::client_ops_v12`], #728) passes every op but `caption.merge`, which it refuses (a
//! merge at 12 kept a source, one at 13 has none). 13 → 14 ([`super::client_ops_v13`], 6E Task
//! 28) passes every op but `item.relink`, new in 14, which it refuses. A later non-identity step adds an entry with
//! a golden test (old ops in, new ops out). Pure `serde_json`: it builds for WASM.

use serde_json::{Value, json};

use super::CLIENT_TX_IDENTITY_FROM;
use crate::error::CoreError;
use crate::model::SCHEMA_VERSION;

/// Converts client ops (a JSON array) at schema `from` to `from + 1`.
pub(crate) struct ClientOpStep {
    pub(crate) from: u32,
    pub(crate) run: fn(Value) -> Result<Value, CoreError>,
}

/// The steps that are not identities for client ops.
const CLIENT_OP_STEPS: &[ClientOpStep] = &[
    ClientOpStep {
        from: 8,
        run: super::client_ops_v8::run,
    },
    ClientOpStep {
        from: 12,
        run: super::client_ops_v12::run,
    },
    ClientOpStep {
        from: 13,
        run: super::client_ops_v13::run,
    },
    #[cfg(feature = "test-skew-breaking")]
    ClientOpStep {
        from: crate::model::REAL_SCHEMA_VERSION,
        run: skew_breaking,
    },
];

/// The client-op step of the test-only breaking skew step (#317, arch D49), from the real
/// schema to the synthetic one past it: it refuses every tx from below it, so an older client's
/// write is refused by the step, as a real breaking step that cannot carry ops up would, not by
/// a constant. `actual` is the step's own `from`; the runner puts the tx's stamp there.
#[cfg(feature = "test-skew-breaking")]
fn skew_breaking(_ops: Value) -> Result<Value, CoreError> {
    let real = crate::model::REAL_SCHEMA_VERSION;
    Err(CoreError::new(
        "SCHEMA_VERSION",
        format!(
            "ops of model schema {real} cannot be read at the synthetic schema {SCHEMA_VERSION} \
             (a breaking step)"
        ),
    )
    .with_details(json!({ "expected": SCHEMA_VERSION, "actual": real, "reason": "skewBreaking" }))
    .with_fix(format!(
        "update the client to model schema {SCHEMA_VERSION}"
    )))
}

/// Whether client ops at schema `from` can be brought to `SCHEMA_VERSION` (the current one
/// included; a newer one never).
pub fn client_ops_readable(from: u32) -> bool {
    readable(
        from,
        CLIENT_OP_STEPS,
        CLIENT_TX_IDENTITY_FROM,
        SCHEMA_VERSION,
    )
}

/// `ops` (a JSON array of client ops at schema `from`) at `SCHEMA_VERSION`; a version with no
/// path up is `SCHEMA_VERSION` naming both (`expected`, `actual`).
pub fn upcast_client_ops(from: u32, ops: Value) -> Result<Value, CoreError> {
    upcast_with(
        from,
        ops,
        CLIENT_OP_STEPS,
        CLIENT_TX_IDENTITY_FROM,
        SCHEMA_VERSION,
    )
}

/// A client tx's JSON (`{schemaVersion, ops, …}`) brought to `SCHEMA_VERSION` in place: its
/// `ops` upcast and its `schemaVersion` stamped; without `schemaVersion`, or at the current
/// one, or without `ops`, it is left as it is. A schema it cannot read, or a step that fails,
/// is an error and leaves `tx` untouched.
pub fn upcast_client_tx(tx: &mut Value) -> Result<(), CoreError> {
    let Some(at) = tx.get("schemaVersion").and_then(Value::as_u64) else {
        return Ok(());
    };
    let unread = || {
        CoreError::new(
            "SCHEMA_VERSION",
            format!("ops of model schema {at} cannot be read at schema {SCHEMA_VERSION}"),
        )
        .with_details(json!({ "expected": SCHEMA_VERSION, "actual": at }))
    };
    let from = u32::try_from(at).map_err(|_| unread())?;
    if from == SCHEMA_VERSION {
        return Ok(());
    }
    if !client_ops_readable(from) {
        return Err(unread());
    }
    // Without `ops` the tx is left for its decoding to refuse as it would (no field is made);
    // a step that fails leaves it as it was (review of #311).
    let Some(ops) = tx.get("ops").cloned() else {
        return Ok(());
    };
    let ops = upcast_client_ops(from, ops)?;
    tx["ops"] = ops;
    tx["schemaVersion"] = json!(SCHEMA_VERSION);
    Ok(())
}

/// A step's `SCHEMA_VERSION` refusal names the tx's own stamp (`actual`: `from`), not the
/// step's: what the client sent.
fn stamped(mut e: CoreError, from: u32) -> CoreError {
    if e.code == "SCHEMA_VERSION"
        && let Some(actual) = e.details.get_mut("actual")
    {
        *actual = json!(from);
    }
    e
}

fn readable(from: u32, steps: &[ClientOpStep], identity: &[u32], to: u32) -> bool {
    from <= to && (from..to).all(|v| steps.iter().any(|s| s.from == v) || identity.contains(&v))
}

fn upcast_with(
    from: u32,
    mut ops: Value,
    steps: &[ClientOpStep],
    identity: &[u32],
    to: u32,
) -> Result<Value, CoreError> {
    if !readable(from, steps, identity, to) {
        return Err(CoreError::new(
            "SCHEMA_VERSION",
            format!("ops of model schema {from} cannot be read at schema {to}"),
        )
        .with_details(json!({ "expected": to, "actual": from })));
    }
    for v in from..to {
        if let Some(step) = steps.iter().find(|s| s.from == v) {
            ops = (step.run)(ops).map_err(|e| stamped(e, from))?;
        }
    }
    Ok(ops)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A synthetic non-identity step 3 → 4: `x.old` becomes `x.new` with its `n` doubled.
    fn rename(mut ops: Value) -> Result<Value, CoreError> {
        for op in ops.as_array_mut().expect("an array") {
            if op["op"] == "x.old" {
                op["op"] = json!("x.new");
                op["n"] = json!(op["n"].as_i64().unwrap_or(0) * 2);
            }
        }
        Ok(ops)
    }

    const STEPS: &[ClientOpStep] = &[ClientOpStep {
        from: 3,
        run: rename,
    }];

    #[test]
    fn steps_and_identities_carry_ops_up() {
        let ops = json!([{ "op": "x.old", "n": 2 }, { "op": "y", "n": 1 }]);
        // 2 → 3 identity, 3 → 4 the step, 4 → 5 identity.
        let up = upcast_with(2, ops.clone(), STEPS, &[2, 4], 5).unwrap();
        assert_eq!(
            up,
            json!([{ "op": "x.new", "n": 4 }, { "op": "y", "n": 1 }])
        );
        // Already current: unchanged.
        assert_eq!(upcast_with(5, ops.clone(), STEPS, &[2, 4], 5).unwrap(), ops);
        // From above the step: identities only.
        assert_eq!(upcast_with(4, ops.clone(), STEPS, &[2, 4], 5).unwrap(), ops);
    }

    #[test]
    fn a_breaking_step_or_a_newer_schema_is_refused_naming_both() {
        let ops = json!([]);
        for from in [1, 6] {
            let e = upcast_with(from, ops.clone(), STEPS, &[2, 4], 5).unwrap_err();
            assert_eq!(
                (e.code.as_str(), &e.details),
                ("SCHEMA_VERSION", &json!({ "expected": 5, "actual": from }))
            );
            assert!(!readable(from, STEPS, &[2, 4], 5));
        }
    }

    /// The table and the identity list never both claim a step, and every entry lies below the
    /// current schema.
    #[test]
    fn the_table_and_the_identities_are_disjoint() {
        for s in CLIENT_OP_STEPS {
            assert!(
                !CLIENT_TX_IDENTITY_FROM.contains(&s.from),
                "step {} is in both",
                s.from
            );
            assert!(s.from >= 1 && s.from < SCHEMA_VERSION, "step {}", s.from);
        }
    }

    /// A client tx at an older schema the table reads is brought up before it decodes and
    /// stamped; the current one and one without `schemaVersion` are left; schema 1 and a newer
    /// one are refused, `tx` untouched (#311).
    // Upcasts to the current schema, which the breaking skew step (#317) refuses.
    #[cfg(not(feature = "test-skew-breaking"))]
    #[test]
    fn a_client_tx_is_upcast_in_place() {
        let ops =
            json!([{ "op": "marker.add", "timeline": "t1", "id": "m1", "at": "1", "label": "x" }]);
        let mut old = json!({ "kind": "tx", "schemaVersion": 2, "ops": ops });
        upcast_client_tx(&mut old).unwrap();
        assert_eq!(
            (&old["schemaVersion"], &old["ops"]),
            (&json!(SCHEMA_VERSION), &ops)
        );
        for mut same in [
            json!({ "schemaVersion": SCHEMA_VERSION, "ops": ops }),
            json!({ "ops": ops }),
        ] {
            let before = same.clone();
            upcast_client_tx(&mut same).unwrap();
            assert_eq!(same, before);
        }
        for at in [1, u64::from(SCHEMA_VERSION) + 1, u64::MAX] {
            let mut v = json!({ "schemaVersion": at, "ops": ops });
            let e = upcast_client_tx(&mut v).unwrap_err();
            assert_eq!(
                (e.code.as_str(), &e.details),
                (
                    "SCHEMA_VERSION",
                    &json!({ "expected": SCHEMA_VERSION, "actual": at })
                )
            );
            assert_eq!(v["ops"], ops, "a refused tx is left as it was");
        }
    }

    /// A tx without `ops` is left as it is (its decoding reports the missing field), and a step
    /// that fails leaves the tx untouched (review of #311).
    #[test]
    fn a_malformed_tx_or_a_failing_step_changes_nothing() {
        let mut no_ops = json!({ "kind": "tx", "schemaVersion": 2 });
        upcast_client_tx(&mut no_ops).unwrap();
        assert_eq!(no_ops, json!({ "kind": "tx", "schemaVersion": 2 }));
        fn fails(_: Value) -> Result<Value, CoreError> {
            Err(CoreError::new("INVALID_FORMAT", "a step that fails"))
        }
        const FAILING: &[ClientOpStep] = &[ClientOpStep {
            from: 3,
            run: fails,
        }];
        let ops = json!([{ "op": "x" }]);
        assert!(upcast_with(2, ops.clone(), FAILING, &[2, 4], 5).is_err());
        assert_eq!(ops, json!([{ "op": "x" }]));
    }

    /// The field check runs on the upcast ops: a typo key in an older-schema op is still refused.
    // Upcasts to the current schema, which the breaking skew step (#317) refuses.
    #[cfg(not(feature = "test-skew-breaking"))]
    #[test]
    fn a_typo_in_an_older_schema_op_is_still_refused() {
        let mut tx = json!({ "schemaVersion": 2,
                             "ops": [{ "op": "marker.add", "timeline": "t1", "id": "m1", "at": "1", "label": "x", "colour": "red" }] });
        upcast_client_tx(&mut tx).unwrap();
        let ops: Vec<crate::Op> = serde_json::from_value(tx["ops"].clone()).unwrap();
        assert!(crate::check_ops_fields(&tx["ops"], &ops).is_err());
    }

    /// The window: the current schema and every older one from 2 read (through the
    /// identities and the 8 → 9 and 12 → 13 steps); schema 1 and a newer one do not.
    /// `client_tx_upgrades` (the identity-only rule `fin` and the WASM client keep until
    /// sub-project 9) reads none below 13 (the step from 12 is no identity, #728), and the real
    /// schema through the test-only additive skew step.
    // The breaking skew step (#317) closes the window at its own schema.
    #[cfg(not(feature = "test-skew-breaking"))]
    #[test]
    fn the_window_reaches_back_to_2() {
        assert!(client_ops_readable(SCHEMA_VERSION));
        for v in 2..SCHEMA_VERSION {
            assert!(client_ops_readable(v), "{v}");
            let real = crate::model::REAL_SCHEMA_VERSION;
            assert_eq!(super::super::client_tx_upgrades(v), v >= real, "{v}");
        }
        assert!(!client_ops_readable(1) && !client_ops_readable(SCHEMA_VERSION + 1));
        let ops = json!([{ "op": "marker.add", "id": "m" }]);
        assert_eq!(upcast_client_ops(2, ops.clone()).unwrap(), ops);
    }

    /// Plan arch-schema9 Task 8.2: schema-8 ops without asset ops come out unchanged (and a
    /// tx stamped the current version); ops stamped 2 reach it through the identities and the
    /// step.
    // Upcasts to the current schema, which the breaking skew step (#317) refuses.
    #[cfg(not(feature = "test-skew-breaking"))]
    #[test]
    fn schema_8_ops_without_assets_come_out_unchanged() {
        let ops = json!([
            { "op": "marker.add", "timeline": "t1", "id": "$m", "at": "1", "label": "x" },
            { "op": "param.set", "item": "c1", "path": "opacity", "value": 0.5 },
            { "op": "asset.reprobe", "asset": "a1",
              "video": { "width": 1920, "height": 1080, "rate": "30" } },
            { "op": "asset.remove", "id": "a2" },
        ]);
        for from in [2, 8] {
            assert_eq!(upcast_client_ops(from, ops.clone()).unwrap(), ops, "{from}");
            let mut tx = json!({ "kind": "tx", "schemaVersion": from, "ops": ops });
            upcast_client_tx(&mut tx).unwrap();
            assert_eq!(
                (&tx["schemaVersion"], &tx["ops"]),
                (&json!(SCHEMA_VERSION), &ops)
            );
        }
    }

    /// A schema-8 `asset.add` or `asset.update` (from 8, or from 2 through the identities) is
    /// refused by the step, naming the op and the tx's own stamp; the tx is left as it was.
    #[test]
    fn schema_8_asset_ops_are_refused() {
        let add = json!({ "op": "asset.add", "id": "$a", "kind": "media", "path": "/m/a.mov",
                          "fingerprint": "fp1:x", "duration": "10" });
        let update = json!({ "op": "asset.update", "id": "a1", "kind": "media",
                             "path": "/m/b.mov", "fingerprint": "fp1:y", "duration": "10" });
        let marker = json!({ "op": "marker.add", "timeline": "t1", "id": "$m", "at": "1" });
        for (op, name) in [(add, "asset.add"), (update, "asset.update")] {
            for from in [2, 8] {
                let ops = json!([marker.clone(), op.clone()]);
                let e = upcast_client_ops(from, ops.clone()).unwrap_err();
                assert_eq!(
                    (e.code.as_str(), &e.details),
                    (
                        "SCHEMA_VERSION",
                        &json!({ "expected": 9, "actual": from, "opIndex": 1, "op": name,
                                 "reason": "assetLocation" })
                    ),
                    "{name} from {from}"
                );
                assert_eq!(
                    e.fix.as_deref(),
                    Some("probe the file again and send the schema-9 shape")
                );
                let mut tx = json!({ "schemaVersion": from, "ops": ops });
                assert!(upcast_client_tx(&mut tx).is_err());
                assert_eq!(tx["schemaVersion"], json!(from), "left as it was");
            }
        }
    }

    /// Review of arch-schema9 Task 8 (S1): no schema-8 client could write an `asset.hash` (new
    /// in 9), so a tx stamped 8 or below that holds one is refused by the step as
    /// `SCHEMA_VERSION`, naming the op and the tx's own stamp; the tx is left as it was.
    // Upcasts to the current schema, which the breaking skew step (#317) refuses.
    #[cfg(not(feature = "test-skew-breaking"))]
    #[test]
    fn a_schema_8_asset_hash_is_refused() {
        let hash = json!({ "op": "asset.hash", "id": "a1",
                           "fingerprint": format!("fp2:{}", "a".repeat(64)),
                           "contentHash": format!("blake3:{}", "b".repeat(64)) });
        let marker = json!({ "op": "marker.add", "timeline": "t1", "id": "$m", "at": "1" });
        for from in [2, 7, 8] {
            let ops = json!([marker.clone(), hash.clone()]);
            let e = upcast_client_ops(from, ops.clone()).unwrap_err();
            assert_eq!(
                (e.code.as_str(), &e.details),
                (
                    "SCHEMA_VERSION",
                    &json!({ "expected": 9, "actual": from, "opIndex": 1, "op": "asset.hash",
                             "reason": "newInSchema9" })
                ),
                "from {from}"
            );
            assert_eq!(e.fix.as_deref(), Some("send the transaction at schema 9"));
            let mut tx = json!({ "schemaVersion": from, "ops": ops });
            assert!(upcast_client_tx(&mut tx).is_err());
            assert_eq!(tx["schemaVersion"], json!(from), "left as it was");
        }
        // At 9 it is an ordinary op.
        let ops = json!([hash]);
        assert_eq!(upcast_client_ops(9, ops.clone()).unwrap(), ops);
    }

    /// #728: a client's `caption.merge` at 12 (or below, through the identities and the step
    /// from 8) is refused by the step from 12, naming the op and the tx's own stamp; every other
    /// op passes, and a tx at 13 holds an ordinary merge.
    // Upcasts to the current schema, which the breaking skew step (#317) refuses.
    #[cfg(not(feature = "test-skew-breaking"))]
    #[test]
    fn a_schema_12_caption_merge_is_refused() {
        let merge = json!({ "op": "caption.merge", "item": "cap1", "with": "cap2" });
        let marker = json!({ "op": "marker.add", "timeline": "t1", "id": "$m", "at": "1" });
        for from in [2, 9, 11, 12] {
            let ops = json!([marker.clone(), merge.clone()]);
            let e = upcast_client_ops(from, ops.clone()).unwrap_err();
            assert_eq!(
                (e.code.as_str(), &e.details),
                (
                    "SCHEMA_VERSION",
                    &json!({ "expected": 13, "actual": from, "opIndex": 1, "op": "caption.merge",
                             "reason": "mergeSource" })
                ),
                "from {from}"
            );
            assert_eq!(
                e.fix.as_deref(),
                Some("send the transaction at schema 13: the merged caption will have no source")
            );
            let mut tx = json!({ "schemaVersion": from, "ops": ops });
            assert!(upcast_client_tx(&mut tx).is_err());
            assert_eq!(tx["schemaVersion"], json!(from), "left as it was");
            // Without a merge the ops pass unchanged.
            let ops = json!([marker.clone()]);
            assert_eq!(upcast_client_ops(from, ops.clone()).unwrap(), ops, "{from}");
        }
        let ops = json!([merge]);
        assert_eq!(upcast_client_ops(13, ops.clone()).unwrap(), ops);
    }

    /// 6E Task 28: no client at 13 or below wrote an `item.relink` (new in 14), so a tx stamped
    /// below 14 that holds one is refused by the step from 13, naming the op and the tx's own
    /// stamp; the tx is left as it was. Without one the ops pass, and at 14 it is an ordinary op.
    // Upcasts to the current schema, which the breaking skew step (#317) refuses.
    #[cfg(not(feature = "test-skew-breaking"))]
    #[test]
    fn a_schema_13_item_relink_is_refused() {
        let relink = json!({ "op": "item.relink", "item": "c1", "asset": "a2" });
        let marker = json!({ "op": "marker.add", "timeline": "t1", "id": "$m", "at": "1" });
        for from in [2, 9, 12, 13] {
            let ops = json!([marker.clone(), relink.clone()]);
            let e = upcast_client_ops(from, ops.clone()).unwrap_err();
            assert_eq!(
                (e.code.as_str(), &e.details),
                (
                    "SCHEMA_VERSION",
                    &json!({ "expected": 14, "actual": from, "opIndex": 1, "op": "item.relink",
                             "reason": "newInSchema14" })
                ),
                "from {from}"
            );
            assert_eq!(e.fix.as_deref(), Some("send the transaction at schema 14"));
            let mut tx = json!({ "schemaVersion": from, "ops": ops });
            assert!(upcast_client_tx(&mut tx).is_err());
            assert_eq!(tx["schemaVersion"], json!(from), "left as it was");
        }
        let ops = json!([marker]);
        let mut tx = json!({ "schemaVersion": 13, "ops": ops });
        upcast_client_tx(&mut tx).unwrap();
        assert_eq!(
            (&tx["schemaVersion"], &tx["ops"]),
            (&json!(SCHEMA_VERSION), &ops)
        );
        let ops = json!([relink]);
        assert_eq!(upcast_client_ops(14, ops.clone()).unwrap(), ops);
    }

    /// `test-skew-additive` (#317): the synthetic step from the real schema is an identity for
    /// client txs, so a tx an older client sends (at the real schema, or older) is upcast and
    /// stamped with the synthetic one, its ops unchanged.
    #[cfg(feature = "test-skew-additive")]
    #[test]
    fn skew_additive_accepts_older_client_tx() {
        let real = crate::model::REAL_SCHEMA_VERSION;
        assert_eq!(SCHEMA_VERSION, real + 1);
        let ops = json!([{ "op": "marker.add", "timeline": "t1", "id": "$m", "at": "1" }]);
        for from in [2, 9, real] {
            let mut tx = json!({ "kind": "tx", "schemaVersion": from, "ops": ops });
            upcast_client_tx(&mut tx).unwrap();
            assert_eq!(
                (&tx["schemaVersion"], &tx["ops"]),
                (&json!(SCHEMA_VERSION), &ops),
                "{from}"
            );
        }
        assert!(super::super::client_tx_upgrades(real));
    }

    /// `test-skew-breaking` (#317): the synthetic step from the real schema is a client-op step
    /// that refuses every tx from below it, naming both versions (the tx's own stamp in
    /// `actual`); the tx is left as it was.
    #[cfg(feature = "test-skew-breaking")]
    #[test]
    fn skew_breaking_refuses_older_client_tx() {
        let real = crate::model::REAL_SCHEMA_VERSION;
        assert_eq!(SCHEMA_VERSION, real + 1);
        let ops = json!([{ "op": "marker.add", "timeline": "t1", "id": "$m", "at": "1" }]);
        for from in [2, 8, 9, real] {
            let mut tx = json!({ "kind": "tx", "schemaVersion": from, "ops": ops });
            let e = upcast_client_tx(&mut tx).unwrap_err();
            assert_eq!(
                (e.code.as_str(), &e.details),
                (
                    "SCHEMA_VERSION",
                    &json!({ "expected": SCHEMA_VERSION, "actual": from, "reason": "skewBreaking" })
                ),
                "{from}"
            );
            assert_eq!(tx["schemaVersion"], json!(from), "left as it was");
        }
        assert!(!super::super::client_tx_upgrades(real));
        let mut current = json!({ "schemaVersion": SCHEMA_VERSION, "ops": ops });
        upcast_client_tx(&mut current).unwrap();
    }
}
