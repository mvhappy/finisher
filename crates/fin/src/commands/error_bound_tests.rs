//! Readiness audit CLI-7: error documents are bounded. `IDEM_KEY_REUSED` lists at most 20 of
//! the other commit's ops plus their total, and an answer fin cannot decode is described by its
//! kind, its size and a 2 KiB prefix, never embedded whole.

use fin_core::{CommittedTx, Op};
use serde_json::{Value, json};

fn committed_with(ops: usize) -> CommittedTx {
    let ops: Vec<Value> = (0..ops)
        .map(|i| json!({ "op": "item.delete", "item": format!("c{i}"), "mode": "ripple" }))
        .collect();
    serde_json::from_value(json!({
        "rev": 2,
        "tx": { "txId": "k", "author": "fin", "branch": "main", "baseRev": 1, "schemaVersion": 2, "ops": ops },
        "bindings": {},
        "diff": { "changes": [], "shifts": [] },
    }))
    .unwrap()
}

#[test]
fn idem_key_reused_lists_at_most_20_ops_and_their_total() {
    let e = super::idem_key_reused(&committed_with(25));
    assert_eq!(e.code, "IDEM_KEY_REUSED");
    let ops = e.details["committedOps"].as_array().expect("committedOps");
    assert_eq!(ops.len(), 20);
    assert_eq!(ops[19]["item"], "c19");
    assert_eq!(e.details["committedOpsTotal"], 25);
    // Batch Q's fields stay.
    assert_eq!(
        (e.details["txId"].as_str(), e.details["rev"].as_u64()),
        (Some("k"), Some(2))
    );
}

#[test]
fn idem_key_reused_lists_a_short_commit_whole() {
    let e = super::idem_key_reused(&committed_with(3));
    assert_eq!(e.details["committedOps"].as_array().map(Vec::len), Some(3));
    assert_eq!(e.details["committedOpsTotal"], 3);
    let _: Vec<Op> =
        serde_json::from_value(e.details["committedOps"].clone()).expect("ops as sent");
}

#[test]
fn an_undecodable_answer_is_described_not_embedded() {
    let big = json!({ "items": vec!["x".repeat(1000); 2000] });
    let size = serde_json::to_string(&big).unwrap().len();
    let e = crate::error_bounds::undecodable("tx.get", "expected a CommittedTx", &big);
    assert_eq!(e.code, "INTERNAL");
    let d = &e.details;
    assert!(d.get("value").is_none() && d.get("answer").is_none(), "{d}");
    assert_eq!(d["tag"], "tx.get");
    assert_eq!(d["valueKind"], "object");
    assert_eq!(d["valueBytes"], size);
    let prefix = d["valuePrefix"].as_str().unwrap();
    assert!(
        prefix.len() <= 2048 && prefix.starts_with("{\"items\":[\"xxx"),
        "{}",
        prefix.len()
    );
    assert!(serde_json::to_string(d).unwrap().len() < 4096);
}

#[test]
fn a_prefix_never_splits_a_character() {
    let text = Value::String("é".repeat(3000));
    let e = crate::error_bounds::undecodable("agent.self", "bad", &text);
    let prefix = e.details["valuePrefix"].as_str().unwrap();
    assert!(
        prefix.len() <= 2048 && prefix.len() > 2040,
        "{}",
        prefix.len()
    );
    assert_eq!(e.details["valueKind"], "string");
}
