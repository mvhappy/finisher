//! A served committed tx (`ops.subscribe`'s item, `tx.get`) older than this code, brought up to
//! `SCHEMA_VERSION` as storage reads its own records (#720): a client one model step ahead of
//! its server receives the server's records at the server's version.
//!
//! - **The tx** is the record's intent: it runs through the record steps ([`super::upcast`]
//!   over [`RECORD_STEPS`]), which stamp its new `schemaVersion`. The steps see the item's
//!   `bindings` beside it, as a stored record holds them; no step may change them.
//! - **The diff** is not versioned: [`super::upcast_diff`] reads its shape, with the intent's
//!   ops as served.
//! - **The floor** (`minSchemaVersion`) is the one beside the tx's new version
//!   ([`super::floor_for`]), as the client's own store would hold the record; the served one was
//!   the older version's.
//! - A version with no path up is `SCHEMA_VERSION` naming both (`schemaVersion`,
//!   `supported`); one above this code is not for here (the tolerant reader's).

use serde_json::{Value, json};

use super::{RECORD_STEPS, floor_for, upcast, upcast_diff};
use crate::error::CoreError;
use crate::model::SCHEMA_VERSION;
use crate::record::invalid_format;
use crate::tx::{CommittedTx, Diff};

/// `item` (a `CommittedTx` value whose `tx.schemaVersion` is at most `SCHEMA_VERSION`) at
/// `SCHEMA_VERSION`. Errors: `SCHEMA_VERSION` (no step from its version), `INVALID_FORMAT`
/// (it does not decode, before or after), and a step's own.
pub fn upcast_committed(mut item: Value) -> Result<CommittedTx, CoreError> {
    let what = "committed tx";
    let obj = item
        .as_object_mut()
        .ok_or_else(|| invalid_format(what, "not an object"))?;
    let tx = obj
        .remove("tx")
        .ok_or_else(|| invalid_format(what, "tx is missing"))?;
    let version = tx.get("schemaVersion").cloned().unwrap_or(Value::Null);
    let ops: Vec<Value> = tx
        .get("ops")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let bindings = obj.get("bindings").cloned().unwrap_or_else(|| json!({}));
    let record = json!({ "schemaVersion": version, "intent": tx, "bindings": bindings });
    let mut record = upcast(record, RECORD_STEPS, SCHEMA_VERSION, "record")?;
    let intent = record
        .get_mut("intent")
        .map(Value::take)
        .ok_or_else(|| invalid_format(what, "a step dropped the intent"))?;
    obj.insert("tx".into(), intent);
    let empty = serde_json::to_value(Diff::default()).map_err(|e| invalid_format(what, e))?;
    let diff = obj.remove("diff").unwrap_or_else(|| empty.clone());
    let diff = upcast_diff(diff, &ops)?;
    item["diff"] = empty;
    let mut committed: CommittedTx =
        serde_json::from_value(item).map_err(|e| invalid_format(what, e))?;
    committed.diff = diff;
    committed.min_schema_version = floor_for(SCHEMA_VERSION);
    Ok(committed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(version: u32) -> Value {
        json!({
            "rev": 3,
            "tx": {
                "txId": "t1", "author": "a", "branch": "main", "baseRev": 2,
                "schemaVersion": version,
                "ops": [{"op": "marker.add", "id": "$m", "timeline": "tl1",
                         "at": "1", "label": "m"}],
            },
            "diff": serde_json::to_value(Diff::default()).unwrap(),
            "bindings": {"$m": "m1"},
        })
    }

    #[test]
    fn an_older_item_is_stamped_at_this_version_with_its_bindings() {
        let c = upcast_committed(item(SCHEMA_VERSION - 1)).unwrap();
        assert_eq!(c.tx.schema_version, SCHEMA_VERSION);
        assert_eq!(c.rev, 3);
        assert_eq!(c.bindings.get("$m").map(String::as_str), Some("m1"));
    }

    /// The served floor was the older version's; the upcast record carries this version's, as
    /// this code would write it beside a tx at `SCHEMA_VERSION`.
    #[test]
    fn an_older_items_floor_is_restamped_for_this_version() {
        let mut served = item(SCHEMA_VERSION - 1);
        served["minSchemaVersion"] = json!(1);
        let c = upcast_committed(served).unwrap();
        assert_eq!(c.min_schema_version, floor_for(SCHEMA_VERSION));
        let c = upcast_committed(item(SCHEMA_VERSION - 1)).unwrap();
        assert_eq!(c.min_schema_version, floor_for(SCHEMA_VERSION));
    }

    #[test]
    fn an_item_with_no_step_up_is_schema_version() {
        let e = upcast_committed(item(0)).unwrap_err();
        assert_eq!(e.code, "SCHEMA_VERSION", "{e:?}");
        assert_eq!(e.details["supported"], SCHEMA_VERSION);
    }

    #[test]
    fn an_item_without_a_tx_is_invalid_format() {
        let e = upcast_committed(json!({"rev": 1})).unwrap_err();
        assert_eq!(e.code, "INVALID_FORMAT", "{e:?}");
    }
}
