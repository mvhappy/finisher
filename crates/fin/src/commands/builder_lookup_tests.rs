//! How often a keyed dry run looks its key up after planning (#617): a marked plan or a local
//! apply asks no second time, an unmarked plan or a failed one asks exactly once more.

use super::*;

/// A plan a server marks as one (`deduped` absent under `tx.commit.dryRun.deduped`) is the
/// answer with no second `tx.get`, and so is the local plan of a server that does not plan (the
/// apply path): only the lookup before planning asks (#617).
#[test]
fn a_marked_plan_or_a_local_apply_asks_no_second_lookup() {
    let planned = committed_k(json!([caption()]), json!({ "$cap": "cap1_x" }));
    for answer in [Answer::Commit(Some(false)), Answer::Local] {
        for batch in [false, true] {
            let backend = race(&planned, false, answer);
            let doc = write_caption_as(&backend, &keyed_dry_run(), batch).unwrap();
            let case = format!("{answer:?}, batch {batch}: {doc}");
            assert_eq!(doc["dryRun"], true, "{case}");
            assert_eq!(doc["txId"], "k", "{case}");
            assert_eq!(*backend.asked.borrow(), 1, "{case}");
        }
    }
}

/// A commit found after the plan (the plan's own marked answer, or the second lookup's of an
/// older server's unmarked one) is refused as the first lookup would refuse it: another
/// author's (#305), another command's (`argsHash`) or another branch's (D3) is
/// `IDEM_KEY_REUSED`, never this attempt's answer (#617).
#[test]
fn a_commit_found_after_the_plan_by_another_author_command_or_branch_is_refused() {
    let base = committed_k(json!([caption()]), json!({ "$cap": "cap1" }));
    let mut theirs = base.clone();
    theirs.tx.author = "someone-else".into();
    let mut other_command = base.clone();
    other_command.tx.args_hash = Some(args_hash(&[json!({ "cmd": "track.add" })]));
    let mut other_branch = base.clone();
    other_branch.tx.branch = "br9".into();
    let cases = [
        ("author", theirs, "requestedAuthor"),
        ("command", other_command, "txId"),
        ("branch", other_branch, "requestedBranch"),
    ];
    STAMPED.set(Some(false));
    for (what, committed, detail) in cases {
        for deduped in [None, Some(true)] {
            let backend = race(&committed, false, Answer::Commit(deduped));
            let e = write_caption_as(&backend, &keyed_dry_run(), false).unwrap_err();
            let case = format!("another {what}, deduped {deduped:?}: {e:?}");
            assert_eq!(e.code, "IDEM_KEY_REUSED", "{case}");
            assert!(e.details.get(detail).is_some(), "{case}");
            let lookups = if deduped.is_some() { 1 } else { 2 };
            assert_eq!(*backend.asked.borrow(), lookups, "{case}");
        }
    }
    STAMPED.set(None);
}

/// An older server's unmarked plan answer whose second lookup fails: on the transport, the
/// plan stands (the degraded case a marking server avoids); set aside, `TX_SET_ASIDE` is the
/// answer. Either way the key is looked up twice, never a third time (#617).
#[test]
fn a_failed_second_lookup_after_an_unmarked_plan() {
    let committed = committed_k(json!([caption()]), json!({ "$cap": "cap1" }));
    let mut lost = race(&committed, false, Answer::Commit(None));
    lost.later = |_| {
        Err(CoreError::new(
            "SERVER_UNAVAILABLE",
            "the connection dropped",
        ))
    };
    let doc = write_caption_as(&lost, &keyed_dry_run(), false).unwrap();
    assert_eq!(doc["dryRun"], true, "{doc}");
    assert_eq!(*lost.asked.borrow(), 2);
    let mut aside = race(&committed, false, Answer::Commit(None));
    aside.later = |_| {
        Ok(TxLookup::SetAside(
            json!({ "txId": "k", "reason": "REWOUND" }),
        ))
    };
    let e = write_caption_as(&aside, &keyed_dry_run(), false).unwrap_err();
    assert_eq!(e.code, "TX_SET_ASIDE", "{e:?}");
    assert_eq!(*aside.asked.borrow(), 2);
}

/// A dry-run plan that fails, and whose lookup then fails too (`TX_SET_ASIDE`) or finds another
/// command's commit: that answer stands, with no third `tx.get` (#617: the plan's failure is
/// looked up once, not again by `answer_or`).
#[test]
fn a_failed_plan_looks_its_key_up_once() {
    let committed = committed_k(json!([caption()]), json!({ "$cap": "cap1" }));
    let mut aside = race(&committed, false, Answer::Fails);
    aside.later = |_| {
        Ok(TxLookup::SetAside(
            json!({ "txId": "k", "reason": "REWOUND" }),
        ))
    };
    let e = write_caption_as(&aside, &keyed_dry_run(), false).unwrap_err();
    assert_eq!(e.code, "TX_SET_ASIDE", "{e:?}");
    assert_eq!(*aside.asked.borrow(), 2);
    let mut other_command = committed.clone();
    other_command.tx.args_hash = Some(args_hash(&[json!({ "cmd": "track.add" })]));
    let backend = race(&other_command, false, Answer::Fails);
    let e = write_caption_as(&backend, &keyed_dry_run(), false).unwrap_err();
    assert_eq!(e.code, "IDEM_KEY_REUSED", "{e:?}");
    assert_eq!(*backend.asked.borrow(), 2);
}

/// A server that does not plan dry runs (the local apply path) whose local plan fails, the key
/// set aside meanwhile: `TX_SET_ASIDE` is the answer, after the lookup before planning and the
/// one the failure asks, never a third (#617; Codex review of fu-l2-617).
#[test]
fn a_failed_local_plan_looks_its_key_up_once() {
    let committed = committed_k(json!([caption()]), json!({ "$cap": "cap1" }));
    let mut aside = race(&committed, false, Answer::Local);
    aside.bad_pin = true;
    aside.later = |_| {
        Ok(TxLookup::SetAside(
            json!({ "txId": "k", "reason": "REWOUND" }),
        ))
    };
    let e = write_caption_as(&aside, &keyed_dry_run(), false).unwrap_err();
    assert_eq!(e.code, "TX_SET_ASIDE", "{e:?}");
    assert_eq!(*aside.asked.borrow(), 2);
    // Not set aside, the local plan's own failure is the answer.
    let mut unknown = race(&committed, false, Answer::Local);
    unknown.bad_pin = true;
    unknown.later = |_| Ok(TxLookup::Unknown);
    let e = write_caption_as(&unknown, &keyed_dry_run(), false).unwrap_err();
    assert_eq!(e.code, "NOT_FOUND", "{e:?}");
    assert_eq!(*unknown.asked.borrow(), 2);
}
