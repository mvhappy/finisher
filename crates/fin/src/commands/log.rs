//! `fin log [<txId>]` (review batch L): the branch's history a page at a time, newest first, from
//! `history.log`; with a txId, that one record from `tx.get`. Each record is summarised (kind,
//! author, the branch holding it, op and change counts, what it links to), lists cut to
//! [`LIST_CAP`] with `<key>Total`, so one page stays small however large its records are.
//!
//! Records are read as the server serves them ([`Served`]): a newer record's stored intent may
//! hold an op or a member this fin does not know (arch D39), so ops, changes and links stay JSON
//! and are printed as they are, never decoded.

use std::collections::BTreeMap;

use clap::Args;
use fin_core::CoreError;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{Globals, target_branch};
use crate::addr;
use crate::backend::Backend;
use crate::output::usage;

/// Records a page holds without `--limit`.
pub const DEFAULT_LIMIT: u64 = 20;
/// The largest `--limit` (`history.log`'s `HISTORY_LOG_MAX`).
pub const MAX_LIMIT: u64 = 100;
/// Longer lists in a record (undone units, dropped ids, ops, changes, shifts, bindings) are cut
/// to this, with `<key>Total`: the same 20 as `undo` and `merge` (spec §3.10).
pub const LIST_CAP: usize = 20;

/// The branch's records, newest first; with a txId, that record's ops and changes.
#[derive(Debug, Clone, Default, Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LogArgs {
    /// One record by txId (or a merge's records by mergeId: `<mergeId>-1`, `-2`, ...).
    #[arg(value_name = "txId")]
    #[serde(default, rename = "txId")]
    pub tx: Option<String>,
    /// Only records below this rev (the previous page's `next` names it).
    #[arg(long, value_name = "rev", conflicts_with = "tx")]
    #[serde(default)]
    pub before: Option<u64>,
    /// Records to list (default 20, at most 100).
    #[arg(long, value_name = "n", conflicts_with = "tx")]
    #[serde(default)]
    pub limit: Option<u64>,
}

/// Cuts `doc[key]` to [`LIST_CAP`] entries, with `<key>Total` when it was longer.
fn cap(doc: &mut Value, key: &str) {
    if let Some(list) = doc.get_mut(key).and_then(Value::as_array_mut)
        && list.len() > LIST_CAP
    {
        let total = list.len();
        list.truncate(LIST_CAP);
        doc[format!("{key}Total")] = json!(total);
    }
}

/// A committed tx as `history.log` and `tx.get` serve it (`CommittedTx`'s wire shape), read
/// without decoding its ops, changes or link (module docs). Unknown keys are ignored.
#[derive(Debug, Deserialize)]
struct Served {
    rev: u64,
    tx: ServedIntent,
    #[serde(default)]
    diff: ServedDiff,
    #[serde(default)]
    bindings: BTreeMap<String, Value>,
    #[serde(default)]
    link: Option<Map<String, Value>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ServedIntent {
    tx_id: String,
    author: String,
    branch: String,
    #[serde(default)]
    ops: Vec<Value>,
    #[serde(default)]
    via: Option<Value>,
}

#[derive(Debug, Default, Deserialize)]
struct ServedDiff {
    #[serde(default)]
    changes: Vec<Value>,
    #[serde(default)]
    shifts: Vec<Value>,
}

/// One record's summary: `{rev, txId, kind, author, branch, opsTotal, changesTotal, ...link}`
/// where the link's fields (`mergeId`, `from`, `origin`, `undoes`, `reverts`, `name`, ...) are
/// inlined and its lists capped. A page carries the counts only; `fin log <txId>` the lists
/// (`ops`, `changes`, each with `<key>Total` when cut), so a key has one type (#571 item 3).
fn summary(c: &Served) -> Value {
    let mut out = json!({
        "rev": c.rev, "txId": c.tx.tx_id, "kind": "edit", "author": c.tx.author,
        "branch": c.tx.branch, "opsTotal": c.tx.ops.len(), "changesTotal": c.diff.changes.len(),
    });
    for (k, v) in c.link.iter().flatten() {
        // A transfer's or foreign archive's `at` is `{seq, hash}`; `at` is a string elsewhere
        // in fin's outputs, so it is `atHead` here (one type per key, #571).
        let k = if k == "at" { "atHead" } else { k.as_str() };
        out[k] = v.clone();
    }
    if let Some(via) = &c.tx.via {
        out["via"] = json!(via);
    }
    for key in ["undoes", "drops", "undrops"] {
        cap(&mut out, key);
    }
    out
}

pub fn run(backend: &dyn Backend, g: &Globals, a: &LogArgs) -> Result<Value, CoreError> {
    if let Some(tx) = &a.tx {
        return show(backend, tx);
    }
    let limit = a.limit.unwrap_or(DEFAULT_LIMIT);
    if limit == 0 || limit > MAX_LIMIT {
        return Err(usage(
            format!("--limit {limit} is out of range"),
            json!({ "field": "limit", "min": 1, "max": MAX_LIMIT }),
            format!("pass --limit from 1 to {MAX_LIMIT}"),
        ));
    }
    if a.before == Some(0) {
        return Err(usage(
            "--before 0 lists nothing",
            json!({ "field": "before", "min": 1 }),
            "pass --before <rev> from a page's next (revs start at 1)",
        ));
    }
    let branch = target_branch(backend, g)?;
    let mut payload = json!({ "branch": branch, "limit": limit });
    if let Some(b) = a.before {
        payload["before"] = json!(b);
    }
    let answer = backend.project_call("history.log", payload)?;
    let records: Vec<Served> = serde_json::from_value(answer["records"].clone())
        .map_err(|e| crate::error_bounds::undecodable("history.log", e, &answer["records"]))?;
    let first = records.first().map(|c| c.rev);
    let list: Vec<Value> = records.iter().rev().map(summary).collect();
    // The next page: everything below this page's oldest record, while there is any.
    let next = first.filter(|&r| r > 1).map(|r| {
        let mut cmd = format!("log --before {r}");
        if a.limit.is_some() {
            cmd.push_str(&format!(" --limit {limit}"));
        }
        crate::follow::cmd(&cmd)
    });
    // A page is read at the head (`rev`, the key every read answers, beside `head`), with the
    // generation `history.log` read it at (#688; none from an older server: nothing is marked).
    let head = answer["head"].as_u64().unwrap_or(0);
    let doc = json!({
        "kind": "page", "branch": branch, "head": head, "rev": head, "records": list, "next": next,
    });
    let generation = answer.get("generation").filter(|g| g.is_object());
    Ok(crate::seen::saw_at(backend, &branch, head, generation, doc))
}

/// `fin log <txId>`: the record with its ops and diff (each list capped), or where it was set
/// aside; `NOT_FOUND` when the server never saw it.
fn show(backend: &dyn Backend, tx_id: &str) -> Result<Value, CoreError> {
    // Tagged (#571): `{kind: committed, record} | {kind: setAside, setAside} | {kind: unseen}`.
    let answer = backend.project_call("tx.get", json!({ "txId": tx_id }))?;
    if answer["kind"] == "unseen" {
        return Err(
            addr::not_found("transaction", tx_id, Vec::new()).with_fix(format!(
                "`{}` lists the branch's txIds (a merge's are <mergeId>-1, -2, ...)",
                crate::follow::cmd("log")
            )),
        );
    }
    if answer["kind"] == "setAside" {
        return Ok(json!({ "kind": "setAside", "txId": tx_id, "setAside": answer["setAside"] }));
    }
    record_doc(&answer["record"])
}

/// `fin log <txId>`'s answer for a served record `answer`: its summary with its ops, changes,
/// shifts and bindings, each capped; an op or a member this fin does not know as it is.
fn record_doc(answer: &Value) -> Result<Value, CoreError> {
    let c: Served = serde_json::from_value(answer.clone())
        .map_err(|e| crate::error_bounds::undecodable("tx.get", e, answer))?;
    let mut tx = summary(&c);
    if let Some(m) = tx.as_object_mut() {
        m.remove("opsTotal");
        m.remove("changesTotal");
    }
    tx["ops"] = json!(c.tx.ops);
    tx["changes"] = json!(c.diff.changes);
    tx["shifts"] = json!(c.diff.shifts);
    for key in ["ops", "changes", "shifts"] {
        cap(&mut tx, key);
    }
    // Bindings (placeholder → id) in order, the first [`LIST_CAP`] of them, with the total.
    let bindings: serde_json::Map<String, Value> = c
        .bindings
        .iter()
        .take(LIST_CAP)
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    tx["bindings"] = Value::Object(bindings);
    if c.bindings.len() > LIST_CAP {
        tx["bindingsTotal"] = json!(c.bindings.len());
    }
    Ok(json!({ "kind": "record", "tx": tx }))
}

/// The declared outputs (arch D54, #325).
#[path = "history_out.rs"]
pub mod out;

#[cfg(test)]
mod tests {
    use super::*;

    /// Arch D39 (plan arch-schema9 Task 3 point 6): a newer record's stored intent with an op and
    /// a key this fin does not know is listed and shown as it is, not refused as undecodable.
    #[test]
    fn a_newer_records_unknown_op_is_shown_as_it_is() {
        let future = json!({ "op": "future.op", "id": "f1", "extra": [1, 2] });
        let known = json!({ "op": "marker.add", "id": "m1", "timeline": "tl1", "at": "1",
                            "newKey": true });
        let record = json!({
            "rev": 2,
            "tx": { "txId": "t2", "author": "user:a", "branch": "main", "baseRev": 1,
                    "schemaVersion": fin_core::SCHEMA_VERSION + 1, "ops": [known, future] },
            "diff": { "changes": [{ "kind": "marker", "id": "m1", "change": "added" }],
                      "future": {} },
            "bindings": { "$m": "m1" },
        });
        let doc = record_doc(&record).unwrap();
        assert_eq!(doc["tx"]["rev"], 2);
        assert_eq!(doc["tx"]["ops"], json!([known, future]));
        assert_eq!(doc["tx"]["changes"].as_array().unwrap().len(), 1);
        assert_eq!(doc["tx"]["bindings"], json!({ "$m": "m1" }));
        let line = summary(&serde_json::from_value(record).unwrap());
        assert_eq!(line["opsTotal"], 2);
        assert_eq!(line["kind"], "edit");
        // Not a record at all is still the server's fault.
        let e = record_doc(&json!({ "rev": "x" })).unwrap_err();
        assert_eq!(e.code, "INTERNAL");
    }
}
