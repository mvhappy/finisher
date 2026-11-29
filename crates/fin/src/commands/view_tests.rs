//! `fin status`'s `autoRefreshed` (6E plan Task 29): the server's automatic refreshes since the
//! project opened (`project.status`'s list), those of the branch shown, each `{asset,
//! refreshedAt, txId}`, cut to the summary's cap with `autoRefreshedTotal`.

use std::path::Path;

use fin_core::{CommittedTx, CoreError, Rational, Tx};
use serde_json::{Value, json};

use super::Globals;
use super::asset_refresh_out::refreshed_rows;
use super::view::status;
use crate::backend::{Backend, CommitOpts, Probed, Snapshot, TxLookup};
use crate::commands::inspect::SUMMARY_CAP;

/// A server whose `project.status` lists `refreshed`, with branches `main` and `b1`.
struct Server {
    refreshed: Vec<Value>,
}

impl Backend for Server {
    fn snapshot(&self, _branch: &str) -> Result<Snapshot, CoreError> {
        let p = json!({ "id": "p1", "name": "Demo", "schemaVersion": 2, "rate": "30",
            "timelines": [], "assets": {} });
        Ok(Snapshot {
            rev: 3,
            project: serde_json::from_value(p).unwrap(),
            generation: None,
            served_schema: None,
        })
    }
    fn commit(&self, _: &Tx, _: Option<&Value>, _: &CommitOpts) -> Result<CommittedTx, CoreError> {
        unreachable!()
    }
    fn tx_get(&self, _tx_id: &str) -> Result<TxLookup, CoreError> {
        unreachable!()
    }
    fn project_call(&self, tag: &str, _payload: Value) -> Result<Value, CoreError> {
        let view = |id: &str| json!({ "id": id, "name": id, "display": id, "state": "active" });
        Ok(match tag {
            "branch.list" => json!({ "branches": [view("main"), view("b1")] }),
            "project.status" => json!({ "branches": [], "autoRefreshed": self.refreshed }),
            _ => json!({}),
        })
    }
    fn server_call(&self, _tag: &str, _payload: Value) -> Result<Value, CoreError> {
        Ok(json!({ "files": [] }))
    }
    fn rebuild(&self) -> Result<(Value, bool), CoreError> {
        unreachable!()
    }
    fn probe(&self, _path: &Path) -> Result<Probed, CoreError> {
        unreachable!()
    }
    fn create_project(
        &self,
        _: &Path,
        _: &str,
        _: Rational,
        _: Option<&str>,
    ) -> Result<Value, CoreError> {
        unreachable!()
    }
    fn open_project(&self, _dir: &Path, _relocate: bool) -> Result<Value, CoreError> {
        unreachable!()
    }
}

fn row(n: usize, branch: &str) -> Value {
    json!({ "asset": format!("a{n}"), "refreshedAt": n, "txId": format!("t{n}"), "branch": branch })
}

fn status_of(refreshed: Vec<Value>, branch: &str) -> Value {
    let g = Globals {
        branch: Some(branch.to_string()),
        ..Globals::default()
    };
    status(&Server { refreshed }, &g).unwrap()
}

#[test]
fn auto_refresh_notice_and_status() {
    // `fin status` of `main`: main's refreshes only, without the branch.
    let doc = status_of(vec![row(1, "main"), row(2, "b1"), row(3, "main")], "main");
    assert_eq!(
        doc["autoRefreshed"],
        json!([
            { "asset": "a1", "refreshedAt": 1, "txId": "t1" },
            { "asset": "a3", "refreshedAt": 3, "txId": "t3" }
        ]),
        "{doc}"
    );
    assert!(doc.get("autoRefreshedTotal").is_none(), "{doc}");
    // Of `b1`: its own.
    let doc = status_of(vec![row(1, "main"), row(2, "b1")], "b1");
    assert_eq!(
        doc["autoRefreshed"],
        json!([{ "asset": "a2", "refreshedAt": 2, "txId": "t2" }])
    );
    // More than the summary holds: the first SUMMARY_CAP, and how many in all.
    let many = (0..SUMMARY_CAP + 5).map(|n| row(n, "main")).collect();
    let doc = status_of(many, "main");
    assert_eq!(doc["autoRefreshed"].as_array().unwrap().len(), SUMMARY_CAP);
    assert_eq!(doc["autoRefreshed"][0]["txId"], "t0");
    assert_eq!(doc["autoRefreshedTotal"], SUMMARY_CAP + 5);
    assert!(doc.get("autoRefreshedNext").is_none(), "{doc}");
    // A server before Task 29 sends none: an empty list.
    assert!(refreshed_rows(&json!({}), "main").is_empty());
    assert_eq!(status_of(Vec::new(), "main")["autoRefreshed"], json!([]));
}
