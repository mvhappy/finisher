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

/// A server that answers every call with the same value.
struct Answers(Value);

impl crate::backend::Backend for Answers {
    fn server_call(&self, _tag: &str, _payload: Value) -> Result<Value, fin_core::CoreError> {
        Ok(self.0.clone())
    }
    fn project_call(&self, _tag: &str, _payload: Value) -> Result<Value, fin_core::CoreError> {
        Ok(self.0.clone())
    }
    fn snapshot(&self, _branch: &str) -> Result<crate::backend::Snapshot, fin_core::CoreError> {
        unreachable!()
    }
    fn commit(
        &self,
        _tx: &fin_core::Tx,
        _generation: Option<&Value>,
        _opts: &crate::backend::CommitOpts,
    ) -> Result<CommittedTx, fin_core::CoreError> {
        unreachable!()
    }
    fn tx_get(&self, _tx_id: &str) -> Result<crate::backend::TxLookup, fin_core::CoreError> {
        unreachable!()
    }
    fn rebuild(&self) -> Result<(Value, bool), fin_core::CoreError> {
        unreachable!()
    }
    fn probe(
        &self,
        _path: &std::path::Path,
    ) -> Result<crate::backend::Probed, fin_core::CoreError> {
        unreachable!()
    }
    fn create_project(
        &self,
        _dir: &std::path::Path,
        _name: &str,
        _rate: fin_core::Rational,
        _idem: Option<&str>,
    ) -> Result<Value, fin_core::CoreError> {
        unreachable!()
    }
    fn open_project(
        &self,
        _dir: &std::path::Path,
        _relocate: bool,
    ) -> Result<Value, fin_core::CoreError> {
        unreachable!()
    }
}

/// The bytes of the error document `fin` would print for `e`.
fn doc_bytes(e: &fin_core::CoreError) -> usize {
    let doc = json!({ "code": e.code, "message": e.message, "details": e.details, "fix": e.fix });
    serde_json::to_string(&doc).unwrap().len()
}

/// 100 KB where a struct belongs: serde's decode error quotes the whole string.
fn quoted() -> Value {
    Value::String("x".repeat(100_000))
}

#[test]
fn a_decode_error_is_cut_not_quoted_whole() {
    // audit-p review S1: the message carried serde's text, which quotes the value it refused.
    let v = json!({ "rev": "x".repeat(100_000) });
    let e = serde_json::from_value::<CommittedTx>(v.clone()).unwrap_err();
    assert!(e.to_string().len() > 100_000, "serde quotes the value");
    let err = crate::error_bounds::undecodable("tx.get", e, &v);
    assert!(doc_bytes(&err) < 4096, "{}", doc_bytes(&err));
    assert!(
        err.message
            .starts_with("finisherd answered tx.get with an unexpected shape: invalid type"),
        "{}",
        &err.message[..80]
    );
}

#[test]
fn agent_and_plugin_answers_fin_cannot_read_are_bounded() {
    let server = Answers(quoted());
    let errors = [
        (
            "agent.self",
            crate::agent_session::state(&server).unwrap_err(),
        ),
        (
            "agent.self.try",
            crate::agent_session::set_default(&server, "b").unwrap_err(),
        ),
        (
            "plugin.commands",
            super::plugin_cmd::fetch(&server).unwrap_err(),
        ),
    ];
    for (tag, e) in errors {
        assert_eq!(e.code, "INTERNAL", "{tag}");
        assert!(doc_bytes(&e) < 4096, "{tag}: {} bytes", doc_bytes(&e));
        assert_eq!(e.details["valueBytes"], 100_002, "{tag}");
    }
}

#[test]
fn a_branch_without_an_id_is_described_not_embedded() {
    let view = json!({ "name": "x".repeat(100_000) });
    let e = super::try_cmd::branch_id(&view).unwrap_err();
    assert!(doc_bytes(&e) < 4096, "{} bytes", doc_bytes(&e));
    assert_eq!(e.details["branch"]["valueKind"], "object");
}

#[test]
fn idem_key_reused_bounds_the_bytes_of_the_ops_it_lists() {
    let ops: Vec<Value> = (0..20)
        .map(|i| json!({ "op": "item.delete", "item": format!("c{i}{}", "x".repeat(10_000)), "mode": "ripple" }))
        .collect();
    let committed: CommittedTx = serde_json::from_value(json!({
        "rev": 2,
        "tx": { "txId": "k", "author": "fin", "branch": "main", "baseRev": 1, "schemaVersion": 2, "ops": ops },
        "bindings": {},
        "diff": { "changes": [], "shifts": [] },
    }))
    .unwrap();
    let e = super::idem_key_reused(&committed);
    let listed = e.details["committedOps"].as_array().expect("committedOps");
    assert!(!listed.is_empty() && listed.len() < 20, "{}", listed.len());
    assert!(listed[0]["item"].as_str().unwrap().starts_with("c0"));
    assert!(
        serde_json::to_string(&e.details["committedOps"])
            .unwrap()
            .len()
            <= crate::error_bounds::COMMITTED_OPS_BYTES
    );
    assert_eq!(e.details["committedOpsTotal"], 20);
}
