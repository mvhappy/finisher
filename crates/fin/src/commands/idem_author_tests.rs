//! A key is bound to its author (D3, #305), in `fin`'s own answers from `tx.get`: a retry that
//! finds its key committed before sending, and a commit whose answer was lost. Without a
//! credential fin compares the author it sends; under one (the server stamps it) the author
//! `auth.whoami` names (#339), asked only when a record is found; a server that names none
//! (older) leaves the record answered.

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
    /// What `auth.whoami` names as the stamped author, and how often it was asked.
    whoami: Result<Option<String>, CoreError>,
    asked: std::cell::Cell<u32>,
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
        whoami: Ok(None),
        asked: std::cell::Cell::new(0),
    }
}

/// [`scripted`] under a credential whose `auth.whoami` answers `whoami`.
fn stamped_as(
    author: &str,
    after_send: bool,
    answers: Vec<Result<CommittedTx, CoreError>>,
    whoami: Result<Option<String>, CoreError>,
) -> Scripted {
    Scripted {
        whoami,
        ..scripted(author, after_send, answers)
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
            served_schema: None,
        })
    }
    fn commit(
        &self,
        tx: &Tx,
        _generation: Option<&Value>,
        _opts: &crate::backend::CommitOpts,
    ) -> Result<CommittedTx, CoreError> {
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
    fn stamped_author(&self) -> Result<Option<String>, CoreError> {
        self.asked.set(self.asked.get() + 1);
        self.whoami.clone()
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

/// The session's author as the server stamps it.
const SESSION: &str = "agent:editor:s2";

#[test]
fn a_stamped_retry_compares_the_author_whoami_names() {
    for dry_run in [false, true] {
        // Another principal's record: refused naming the stamped author, nothing sent.
        let backend = stamped_as(OTHER, false, vec![], Ok(Some(SESSION.into())));
        let e = run(&backend, true, dry_run).unwrap_err();
        assert_eq!(e.code, "IDEM_KEY_REUSED", "{e:?}");
        assert_eq!(e.details["author"], OTHER);
        assert_eq!(e.details["requestedAuthor"], SESSION);
        assert!(backend.sent.borrow().is_empty());
        assert_eq!(backend.asked.get(), 1, "asked once");
        // Its own record: answered from the log.
        let backend = stamped_as(SESSION, false, vec![], Ok(Some(SESSION.into())));
        assert_eq!(run(&backend, true, dry_run).unwrap()["rev"], 2);
        assert!(backend.sent.borrow().is_empty());
    }
}

#[test]
fn a_stamped_lost_answer_found_as_another_principals_key_is_refused() {
    let backend = stamped_as(OTHER, true, vec![Err(lost())], Ok(Some(SESSION.into())));
    let e = run(&backend, true, false).unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["requestedAuthor"]),
        ("IDEM_KEY_REUSED", &json!(SESSION))
    );
    assert_eq!(backend.sent.borrow().len(), 1, "no resend");
}

#[test]
fn a_failing_whoami_fails_closed() {
    // The first lookup found a record: whoami's error, nothing sent, real run or dry run.
    let denied = || CoreError::new("SCOPE_DENIED", "no server.read");
    for dry_run in [false, true] {
        let backend = stamped_as(SESSION, false, vec![], Err(denied()));
        let e = run(&backend, true, dry_run).unwrap_err();
        assert_eq!(e.code, "SCOPE_DENIED");
        assert!(
            e.fix.as_deref().is_some_and(|f| f.contains("server.read")),
            "{e:?}"
        );
        assert!(backend.sent.borrow().is_empty());
    }
    // A lost answer whose author cannot be asked: the in-flight error stands.
    let backend = stamped_as(SESSION, true, vec![Err(lost())], Err(denied()));
    assert_eq!(
        run(&backend, true, false).unwrap_err().code,
        "SERVER_TIMEOUT"
    );
}

#[test]
fn whoami_is_asked_only_under_a_credential_and_only_for_a_record_with_an_author() {
    // Unstamped: fin compares its own author, no RPC.
    let backend = stamped_as(OTHER, false, vec![], Ok(Some(SESSION.into())));
    others(&run(&backend, false, false).unwrap_err());
    assert_eq!(backend.asked.get(), 0);
    // A record without an author is not compared.
    let backend = stamped_as("", false, vec![], Ok(Some(SESSION.into())));
    assert_eq!(run(&backend, true, false).unwrap()["rev"], 2);
    assert_eq!(backend.asked.get(), 0);
}

#[test]
fn a_credentialed_miss_asks_nothing() {
    // No record under the key: the commit goes out, and auth.whoami is never asked.
    let backend = stamped_as(
        SESSION,
        true,
        vec![Ok(committed("k", SESSION))],
        Ok(Some(SESSION.into())),
    );
    assert_eq!(run(&backend, true, false).unwrap()["rev"], 2);
    assert_eq!(backend.sent.borrow().len(), 1);
    assert_eq!(backend.asked.get(), 0);
}

#[test]
fn a_server_that_names_no_stamped_author_answers_the_record_as_before() {
    // An older server: no `author` in `auth.whoami`'s answer.
    for dry_run in [false, true] {
        let backend = stamped_as(SESSION, false, vec![], Ok(None));
        let backend = Scripted {
            found: committed("k", OTHER),
            ..backend
        };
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

#[test]
fn whoami_answers_are_checked_and_only_a_valid_one_is_kept() {
    use std::cell::{Cell, OnceCell};
    let asked = Cell::new(0);
    let counter = &asked;
    let cell = OnceCell::new();
    let ask = |answer: Result<Value, CoreError>| {
        move || {
            counter.set(counter.get() + 1);
            answer
        }
    };
    // A failure is not kept: the next lookup asks again.
    let e = stamped_author_once(&cell, ask(Err(lost()))).unwrap_err();
    assert_eq!(e.code, "SERVER_TIMEOUT");
    assert!(cell.get().is_none());
    // Malformed answers are refused, never read as an older server.
    for bad in [
        json!({ "author": null }),
        json!({ "author": "" }),
        json!({ "author": 7 }),
        json!({}),
        json!({ "principal": {}, "author": null }),
        json!(null),
    ] {
        assert!(
            stamped_author_once(&cell, ask(Ok(bad.clone()))).is_err(),
            "{bad}"
        );
        assert!(cell.get().is_none(), "{bad}");
    }
    // A valid answer is kept: asked once.
    let named = json!({ "principal": {}, "author": SESSION });
    assert_eq!(
        stamped_author_once(&cell, ask(Ok(named)))
            .unwrap()
            .as_deref(),
        Some(SESSION)
    );
    let before = asked.get();
    assert_eq!(
        stamped_author_once(&cell, ask(Ok(json!({}))))
            .unwrap()
            .as_deref(),
        Some(SESSION)
    );
    assert_eq!(asked.get(), before, "the kept answer, not asked again");
    // An older server: no field, `None`, kept too.
    let older = OnceCell::new();
    assert_eq!(
        stamped_author_once(&older, ask(Ok(json!({ "principal": {} })))).unwrap(),
        None
    );
    assert_eq!(older.get(), Some(&None));
}
