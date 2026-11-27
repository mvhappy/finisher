//! `project.rs`'s unit tests: `fin project takeover --branch` (U2 stage 3 Task 12, spec 4
//! §4.9.3 "Takeover").

use std::cell::RefCell;
use std::path::Path;

use fin_core::{CommittedTx, Rational, Tx};
use serde_json::{Value, json};

use super::*;
use crate::backend::{CommitOpts, Probed, Snapshot, TxLookup};

/// A server whose `branch.list` answers `branches` and that records every other project call
/// (its tag and payload), answering `{}`.
struct Recording {
    branches: Vec<Value>,
    calls: RefCell<Vec<(String, Value)>>,
}

impl Recording {
    fn new(branches: Vec<Value>) -> Recording {
        Recording {
            branches,
            calls: RefCell::new(Vec::new()),
        }
    }

    fn takeovers(&self) -> Vec<Value> {
        let calls = self.calls.borrow();
        let t = calls.iter().filter(|(tag, _)| tag == "project.takeover");
        t.map(|(_, p)| p.clone()).collect()
    }
}

impl Backend for Recording {
    fn snapshot(&self, _branch: &str) -> Result<Snapshot, CoreError> {
        unreachable!()
    }
    fn commit(&self, _: &Tx, _: Option<&Value>, _: &CommitOpts) -> Result<CommittedTx, CoreError> {
        unreachable!()
    }
    fn tx_get(&self, _tx_id: &str) -> Result<TxLookup, CoreError> {
        unreachable!()
    }
    fn project_call(&self, tag: &str, payload: Value) -> Result<Value, CoreError> {
        if tag == "branch.list" {
            return Ok(json!({ "branches": self.branches }));
        }
        self.calls.borrow_mut().push((tag.to_string(), payload));
        Ok(json!({}))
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

fn view(id: &str, name: &str, display: &str) -> Value {
    json!({ "id": id, "name": name, "display": display, "state": "active" })
}

fn takeover(b: &Recording, branch: Option<&str>, confirm: bool) -> Result<Value, CoreError> {
    let g = Globals {
        branch: branch.map(str::to_string),
        ..Globals::default()
    };
    storage(b, &g, &ProjectCmd::Takeover(TakeoverArgs { confirm }))
}

#[test]
fn takeover_takes_mains_lease_by_default() {
    let b = Recording::new(vec![view("main", "main", "main")]);
    takeover(&b, None, false).unwrap();
    assert_eq!(
        b.takeovers(),
        vec![json!({ "confirm": false, "branch": "main" })]
    );
}

#[test]
fn takeover_branch_resolves_a_name_and_calls_with_the_id() {
    let b = Recording::new(vec![
        view("main", "main", "main"),
        view("br1_7kq3", "side", "side"),
    ]);
    let out = takeover(&b, Some("SIDE"), true).unwrap();
    assert!(out.get("projectStatus").is_some(), "{out}");
    takeover(&b, Some("br1_7kq3"), false).unwrap();
    assert_eq!(
        b.takeovers(),
        vec![
            json!({ "confirm": true, "branch": "br1_7kq3" }),
            json!({ "confirm": false, "branch": "br1_7kq3" }),
        ]
    );
}

#[test]
fn takeover_branch_refuses_an_ambiguous_or_unknown_name_before_any_takeover() {
    let b = Recording::new(vec![
        view("main", "main", "main"),
        view("br1_7kq3", "x", "x#br1_7kq3"),
        view("br1_zzzz", "x", "x#br1_zzzz"),
    ]);
    let e = takeover(&b, Some("x"), false).unwrap_err();
    assert_eq!(e.code, "BRANCH_AMBIGUOUS", "{e:?}");
    assert_eq!(e.details["candidates"], json!(["x#br1_7kq3", "x#br1_zzzz"]));
    let e = takeover(&b, Some("nope"), false).unwrap_err();
    assert_eq!(e.code, "BRANCH_NOT_FOUND", "{e:?}");
    assert_eq!(b.takeovers(), Vec::<Value>::new(), "nothing taken over");
    takeover(&b, Some("x#br1_zzzz"), false).unwrap();
    assert_eq!(b.takeovers()[0]["branch"], "br1_zzzz");
}
