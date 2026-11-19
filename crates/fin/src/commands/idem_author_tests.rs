//! A key is bound to its author (D3, #305), in `fin`'s own answers from `tx.get`: a retry that
//! finds its key committed before sending, and a commit whose answer was lost. When fin knows
//! its author (no credential), it compares it; when the server stamps it (an agent or MCP
//! credential), the record is answered as before (#339 asks the owner how fin should learn it).

use std::cell::RefCell;
use std::path::Path;

use fin_core::{CommittedTx, Rational, Tx, new_project};

use super::*;
use crate::backend::{Probed, Snapshot};

/// Another author than this `fin`'s, whatever `$FIN_AUTHOR` says.
const OTHER: &str = "another-author-305";

/// An empty project at rev 1. `tx.get` answers `found` (after the first commit was sent when
/// `after_send`); each commit answers the next of `answers` and records the tx sent.
struct Scripted {
    found: CommittedTx,
    after_send: bool,
    answers: RefCell<Vec<Result<CommittedTx, CoreError>>>,
    sent: RefCell<Vec<Tx>>,
}

fn scripted(
    author: &str,
    after_send: bool,
    answers: Vec<Result<CommittedTx, CoreError>>,
) -> Scripted {
    Scripted {
        found: committed("k", author),
        after_send,
        answers: RefCell::new(answers),
        sent: RefCell::default(),
    }
}

/// What the server holds under `tx_id`: `author`'s delete of c9, at rev 2.
fn committed(tx_id: &str, author: &str) -> CommittedTx {
    serde_json::from_value(json!({
        "rev": 2,
        "tx": { "txId": tx_id, "author": author, "branch": "main", "baseRev": 1, "schemaVersion": 2,
                "ops": [{ "op": "item.delete", "item": "c9", "mode": "ripple" }] },
        "bindings": {},
        "diff": { "changes": [], "shifts": [] },
    }))
    .unwrap()
}

fn lost() -> CoreError {
    CoreError::new("SERVER_TIMEOUT", "slow")
}

impl Backend for Scripted {
    fn snapshot(&self, _branch: &str) -> Result<Snapshot, CoreError> {
        let rate: Rational = "30".parse()?;
        Ok(Snapshot {
            rev: 1,
            project: new_project("p".into(), "P".into(), rate)?,
            generation: None,
        })
    }
    fn commit(&self, tx: &Tx, _generation: Option<&Value>) -> Result<CommittedTx, CoreError> {
        self.sent.borrow_mut().push(tx.clone());
        self.answers.borrow_mut().remove(0)
    }
    fn tx_get(&self, _tx_id: &str) -> Result<TxLookup, CoreError> {
        Ok(if self.after_send && self.sent.borrow().is_empty() {
            TxLookup::Unknown
        } else {
            TxLookup::Committed(Box::new(self.found.clone()))
        })
    }
    fn project_call(&self, _tag: &str, _payload: Value) -> Result<Value, CoreError> {
        unreachable!()
    }
    fn rebuild(&self) -> Result<(Value, bool), CoreError> {
        unreachable!()
    }
    fn probe(&self, _path: &Path) -> Result<Probed, CoreError> {
        unreachable!()
    }
    fn create_project(
        &self,
        _dir: &Path,
        _name: &str,
        _rate: Rational,
        _idem: Option<&str>,
    ) -> Result<Value, CoreError> {
        unreachable!()
    }
    fn open_project(&self, _dir: &Path, _relocate: bool) -> Result<Value, CoreError> {
        unreachable!()
    }
}

fn run(backend: &Scripted, stamped: bool, dry_run: bool) -> Result<Value, CoreError> {
    STAMPED.set(Some(stamped));
    let globals = Globals {
        idem_key: Some("k".into()),
        dry_run,
        ..Globals::default()
    };
    let step = Write::ClipDelete(clip::DeleteArgs {
        clip: "c9".into(),
        mode: None,
    });
    write(backend, &globals, step)
}

/// `IDEM_KEY_REUSED` naming [`OTHER`]'s key and this `fin`'s author.
fn others(e: &CoreError) {
    assert_eq!(e.code, "IDEM_KEY_REUSED", "{e:?}");
    assert_eq!(e.details["author"], OTHER, "{e:?}");
    assert_eq!(e.details["requestedAuthor"], author(), "{e:?}");
    assert_eq!(e.details["txId"], "k", "{e:?}");
}

#[test]
fn a_local_retry_of_another_authors_key_is_refused_before_sending() {
    for dry_run in [false, true] {
        let backend = scripted(OTHER, false, vec![]);
        others(&run(&backend, false, dry_run).unwrap_err());
        assert!(backend.sent.borrow().is_empty(), "nothing is sent");
    }
    // Its own key: answered from the log, as before.
    let backend = scripted(&author(), false, vec![]);
    assert_eq!(run(&backend, false, false).unwrap()["rev"], 2);
    assert!(backend.sent.borrow().is_empty());
}

#[test]
fn a_local_lost_answer_found_as_another_authors_key_is_refused() {
    let backend = scripted(OTHER, true, vec![Err(lost())]);
    others(&run(&backend, false, false).unwrap_err());
    assert_eq!(backend.sent.borrow().len(), 1, "no resend");
}

#[test]
fn a_stamped_retry_is_answered_from_the_record_as_before() {
    // Under a credential fin cannot know the author the server stamps (#339): the record is
    // the answer, real run or dry run, and nothing is sent.
    for dry_run in [false, true] {
        let backend = scripted("agent:editor:s2", false, vec![]);
        assert_eq!(run(&backend, true, dry_run).unwrap()["rev"], 2);
        assert!(backend.sent.borrow().is_empty());
    }
}

#[test]
fn the_stores_idem_key_reused_stands_over_a_local_error() {
    // The lookup missed, another principal claimed the key before the send: the store's
    // verdict is the answer, not this plan's own validation error (c9 is not in the project).
    let refused = CoreError::new("IDEM_KEY_REUSED", "another author's")
        .with_details(json!({ "txId": "k", "author": OTHER }));
    let backend = scripted(OTHER, true, vec![Err(refused)]);
    let e = run(&backend, false, false).unwrap_err();
    assert_eq!(e.code, "IDEM_KEY_REUSED", "{e:?}");
    assert_eq!(e.details["author"], OTHER);
}
