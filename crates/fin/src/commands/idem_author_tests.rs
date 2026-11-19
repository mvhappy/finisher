//! A key is bound to its author (D3, #305), in `fin`'s own answers from `tx.get`: a retry that
//! finds its key committed before sending, and a commit whose answer was lost. When fin knows
//! its author (no credential), it compares it; when the server stamps it (an agent or MCP
//! credential), fin resends so the store's dedupe decides, except for a dry run.

use std::cell::RefCell;
use std::path::Path;

use fin_core::{CommittedTx, Rational, Tx, new_project};

use super::*;
use crate::backend::{Probed, Snapshot};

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

/// `IDEM_KEY_REUSED` naming `ann`'s key and this `fin`'s author.
fn anns(e: &CoreError) {
    assert_eq!(e.code, "IDEM_KEY_REUSED", "{e:?}");
    assert_eq!(e.details["author"], "ann", "{e:?}");
    assert_eq!(e.details["requestedAuthor"], author(), "{e:?}");
    assert_eq!(e.details["txId"], "k", "{e:?}");
}

#[test]
fn a_local_retry_of_another_authors_key_is_refused_before_sending() {
    for dry_run in [false, true] {
        let backend = scripted("ann", false, vec![]);
        anns(&run(&backend, false, dry_run).unwrap_err());
        assert!(backend.sent.borrow().is_empty(), "nothing is sent");
    }
    // Its own key: answered from the log, as before.
    let backend = scripted(&author(), false, vec![]);
    assert_eq!(run(&backend, false, false).unwrap()["rev"], 2);
    assert!(backend.sent.borrow().is_empty());
}

#[test]
fn a_local_lost_answer_found_as_another_authors_key_is_refused() {
    let backend = scripted("ann", true, vec![Err(lost())]);
    anns(&run(&backend, false, false).unwrap_err());
    assert_eq!(backend.sent.borrow().len(), 1, "no resend");
}

#[test]
fn a_stamped_retry_lets_the_store_decide() {
    // The store answers the record (the key is this principal's): the retry succeeds.
    let backend = scripted(
        "agent:editor:s1",
        false,
        vec![Ok(committed("k", "agent:editor:s1"))],
    );
    assert_eq!(run(&backend, true, false).unwrap()["rev"], 2);
    let sent = backend.sent.borrow();
    assert_eq!(sent.len(), 1, "one request, for the store's dedupe");
    assert_eq!(sent[0].tx_id, "k");
    assert_eq!(sent[0].ops, committed("k", "x").tx.ops, "the record's ops");
    assert!(sent[0].args_hash.is_some(), "this attempt's argsHash");
    drop(sent);
    // The store refuses another principal's key: so does fin.
    let refused =
        CoreError::new("IDEM_KEY_REUSED", "another author's").with_details(json!({ "txId": "k" }));
    let backend = scripted("agent:editor:s2", false, vec![Err(refused)]);
    assert_eq!(
        run(&backend, true, false).unwrap_err().code,
        "IDEM_KEY_REUSED"
    );
}

#[test]
fn a_stamped_dry_run_is_answered_from_the_record() {
    let backend = scripted("agent:editor:s2", false, vec![]);
    assert_eq!(run(&backend, true, true).unwrap()["rev"], 2);
    assert!(
        backend.sent.borrow().is_empty(),
        "a dry run sends no commit"
    );
}

#[test]
fn a_stamped_lost_answer_is_resent_once() {
    // Lost, found, resent: the store's answer stands, IDEM_KEY_REUSED included.
    let refused = CoreError::new("IDEM_KEY_REUSED", "another author's");
    let backend = scripted("agent:editor:s2", true, vec![Err(lost()), Err(refused)]);
    assert_eq!(
        run(&backend, true, false).unwrap_err().code,
        "IDEM_KEY_REUSED"
    );
    assert_eq!(backend.sent.borrow().len(), 2);
    // Its own: the commit.
    let own = committed("k", "agent:editor:s1");
    let backend = scripted("agent:editor:s1", true, vec![Err(lost()), Ok(own)]);
    assert_eq!(run(&backend, true, false).unwrap()["rev"], 2);
    // Lost again: the first error stands, and nothing more is sent.
    let backend = scripted(
        "agent:editor:s1",
        true,
        vec![
            Err(lost()),
            Err(CoreError::new("SERVER_UNAVAILABLE", "gone")),
        ],
    );
    assert_eq!(
        run(&backend, true, false).unwrap_err().code,
        "SERVER_TIMEOUT"
    );
    assert_eq!(backend.sent.borrow().len(), 2);
}
