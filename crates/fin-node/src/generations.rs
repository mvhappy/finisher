//! The generations a write's answer carries when its `metaJson` asks (`{generations: true}`;
//! readiness audit NODE-6).
//!
//! A write resolves as an `AsyncTask` (or a long call's deferred), while store events (a
//! `rewound` among them) reach JS through a threadsafe function. libuv runs the pool's
//! completions before other async handles in a loop iteration, so finisherd can see a commit
//! made after a rewind before the rewind itself. Each record it publishes therefore carries the
//! generation of its branch, read under the store lock the write held: a subscriber that has
//! not yet seen the ending that leads to that generation stops before the record instead of
//! applying new history to the old.

use std::collections::BTreeMap;

use fin_store::{Generation, Store};
use napi::bindgen_prelude::*;
use serde::Deserialize;

use crate::encode;

#[derive(Deserialize)]
struct TxBranch {
    branch: String,
}

#[derive(Deserialize)]
struct Record {
    tx: TxBranch,
}

/// The records of any write result: a bare `CommittedTx`, a `BranchCreated`'s `record`, or the
/// `committed` list of a `HistoryResult`, `MergeReport` or `RecoverReport`.
#[derive(Deserialize)]
struct Written {
    tx: Option<TxBranch>,
    record: Option<Record>,
    committed: Option<Vec<Record>>,
}

/// The branches `json` (a write's answer) holds records on, each once.
fn branches_of(json: &str) -> Vec<String> {
    let Ok(w) = serde_json::from_str::<Written>(json) else {
        return vec![];
    };
    let mut out: Vec<String> =
        w.tx.into_iter()
            .chain(w.record.map(|r| r.tx))
            .chain(w.committed.into_iter().flatten().map(|r| r.tx))
            .map(|t| t.branch)
            .collect();
    out.sort();
    out.dedup();
    out
}

/// `json` as it is, or, when `meta_json` asks for them, `{"result": json, "generations":
/// {branchId: {incarnation, n}}}` with the generation of every branch it wrote on, read now
/// (the caller still holds the store).
pub(crate) fn answer(s: &Store, meta_json: Option<&str>, json: String) -> Result<String> {
    if !crate::journal::ctx::generations_of_meta(meta_json) {
        return Ok(json);
    }
    let generations: BTreeMap<String, Generation> = branches_of(&json)
        .into_iter()
        .map(|b| {
            let g = s.generation_token(&b);
            (b, g)
        })
        .collect();
    Ok(format!(
        "{{\"result\":{json},\"generations\":{}}}",
        encode(&generations)?
    ))
}

#[cfg(test)]
mod tests {
    use super::branches_of;

    #[test]
    fn branches_of_every_result_shape() {
        let rec = |b: &str| format!(r#"{{"rev":1,"tx":{{"branch":"{b}"}},"bindings":{{}}}}"#);
        assert_eq!(branches_of(&rec("main")), ["main"]);
        assert_eq!(
            branches_of(&format!(r#"{{"branch":{{}},"record":{}}}"#, rec("7"))),
            ["7"]
        );
        assert_eq!(
            branches_of(&format!(
                r#"{{"committed":[{},{},{}],"dryRun":false}}"#,
                rec("main"),
                rec("3"),
                rec("main")
            )),
            ["3", "main"]
        );
        assert!(branches_of("null").is_empty());
    }
}
