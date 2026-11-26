//! The branch index on per-branch logs (U2 stage 2, spec 4 §4.9.2; plan Task 1): a format-4
//! `branch` record is the first record of its own branch, a `branchSet` is on the branch it
//! names, and older folders keep the old rule, told by the record's shape.

use std::collections::BTreeMap;

use fin_core::branch::{Absorbed, BranchIndex, BranchState};
use fin_core::{Link, LogPos, Record, SCHEMA_VERSION, Tx};

const DEV: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn record(branch: &str, seq: u64, parent_hash: Option<&str>, link: Link) -> Record {
    let intent = Tx {
        tx_id: format!("{branch}-{seq}"),
        author: "ann".into(),
        branch: branch.into(),
        base_rev: seq - 1,
        schema_version: SCHEMA_VERSION,
        ops: vec![],
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
    };
    let mut r = Record::new_edit(
        intent.tx_id.clone(),
        seq,
        SCHEMA_VERSION,
        parent_hash.map(Into::into),
        "ann".into(),
        1_000 + seq as i64,
        intent,
        vec![],
        vec![],
        BTreeMap::new(),
    );
    r.set_link(link);
    r
}

/// A format-4 `branch` record of `id` off `parent` at `fork_seq` (forkHash `h<forkSeq>`).
fn own(id: &str, parent: &str, fork_seq: u64) -> Link {
    Link::Branch {
        branch_id: id.into(),
        name: format!("n-{id}"),
        fork_seq,
        fork_hash: (fork_seq > 0).then(|| format!("h{fork_seq}")),
        epoch: 1,
        recovers: None,
        parent: Some(parent.into()),
        appender: Some(DEV.into()),
    }
}

/// An older folder's `branch` record (on the parent's log).
fn old(id: &str, fork_seq: u64) -> Link {
    Link::Branch {
        branch_id: id.into(),
        name: format!("n-{id}"),
        fork_seq,
        fork_hash: (fork_seq > 0).then(|| format!("h{fork_seq}")),
        epoch: 1,
        recovers: None,
        parent: None,
        appender: None,
    }
}

fn set(id: &str, name: Option<&str>, archived: Option<bool>) -> Link {
    Link::BranchSet {
        branch_id: id.into(),
        name: name.map(Into::into),
        archived,
        recovers: None,
        appender: None,
        from: None,
        at: None,
    }
}

fn first(ix: &mut BranchIndex, id: &str, parent: &str, fork_seq: u64) -> Absorbed {
    let hash = (fork_seq > 0).then(|| format!("h{fork_seq}"));
    let rec = record(id, fork_seq + 1, hash.as_deref(), own(id, parent, fork_seq));
    ix.absorb(id, fork_seq + 1, &rec, &format!("rec-{id}"))
        .unwrap()
}

fn refused(ix: &mut BranchIndex, branch: &str, seq: u64, rec: &Record) -> String {
    let before = ix.clone();
    let e = ix.absorb(branch, seq, rec, "bad").unwrap_err();
    assert_eq!(e.code, "INVALID_FORMAT", "{e}");
    assert_eq!(*ix, before, "a refused record leaves the index as it was");
    e.message
}

/// The `branch` record is the first record of the child's own log: seq `forkSeq + 1`, on
/// `forkHash` (none at 0); the index takes its parent from the record.
#[test]
fn branch_record_is_the_first_record_of_its_own_branch() {
    let mut ix = BranchIndex::with_main();
    assert_eq!(
        first(&mut ix, "br1", "main", 0),
        Absorbed::Made("br1".into())
    );
    assert_eq!(
        first(&mut ix, "br2", "br1", 3),
        Absorbed::Made("br2".into())
    );
    let b2 = ix.get("br2").unwrap();
    assert_eq!(b2.parent.as_deref(), Some("br1"));
    assert_eq!((b2.fork_seq, b2.fork_hash.as_deref()), (3, Some("h3")));
    assert_eq!(b2.created_seq, Some(4), "the seq of its branch record");
    assert_eq!(b2.record.as_deref(), Some("rec-br2"));
    assert_eq!(ix.parents_first(), ["main", "br1", "br2"]);
}

#[test]
fn branch_record_off_its_place_is_refused() {
    let mut ix = BranchIndex::with_main();
    // On the parent's log (where an older folder kept it).
    let on_parent = record("main", 4, Some("h3"), own("br1", "main", 3));
    assert!(refused(&mut ix, "main", 4, &on_parent).contains("own"));
    // Not right after the fork.
    let late = record("br1", 5, Some("h3"), own("br1", "main", 3));
    assert!(refused(&mut ix, "br1", 5, &late).contains("forkSeq"));
    // Not on the fork's hash.
    let elsewhere = record("br1", 4, Some("h9"), own("br1", "main", 3));
    assert!(refused(&mut ix, "br1", 4, &elsewhere).contains("forkHash"));
    let rootless = record("br1", 1, Some("h0"), own("br1", "main", 0));
    assert!(refused(&mut ix, "br1", 1, &rootless).contains("forkHash"));
    // Off an unknown parent.
    let orphan = record("br1", 4, Some("h3"), own("br1", "br7", 3));
    assert!(refused(&mut ix, "br1", 4, &orphan).contains("br7"));
    // An older folder's record as a child's first record.
    let old_first = record("br1", 4, Some("h3"), old("br1", 3));
    assert!(refused(&mut ix, "br1", 4, &old_first).contains("parent's log"));
}

/// Older folders (u2s1, 4B, 4C): a `branch` record without `parent` and `appender` is placed
/// by the old rule, on its parent's log, and its `branchSet` there too.
#[test]
fn old_shaped_records_keep_the_old_rule() {
    let mut ix = BranchIndex::with_main();
    let rec = record("main", 4, None, old("br1", 3));
    assert_eq!(
        ix.absorb("main", 4, &rec, "r1").unwrap(),
        Absorbed::Made("br1".into())
    );
    assert_eq!(ix.get("br1").unwrap().parent.as_deref(), Some("main"));
    assert_eq!(ix.get("br1").unwrap().created_seq, Some(4));
    let rename = record("main", 5, None, set("br1", Some("renamed"), None));
    assert_eq!(
        ix.absorb("main", 5, &rename, "r2").unwrap(),
        Absorbed::Set("br1".into())
    );
    assert_eq!(ix.get("br1").unwrap().name, "renamed");
}

/// A `branchSet` is on the branch it names; an archived branch takes its own `branchSet`
/// records and refuses content (fold level; the store refuses the write).
#[test]
fn branch_set_on_its_own_branch_and_archived_refuses_content() {
    let mut ix = BranchIndex::with_main();
    first(&mut ix, "br1", "main", 2);
    let rename = record("br1", 4, Some("h3"), set("br1", Some("renamed"), None));
    assert_eq!(
        ix.absorb("br1", 4, &rename, "s1").unwrap(),
        Absorbed::Set("br1".into())
    );
    let archive = record("br1", 5, Some("s1"), set("br1", None, Some(true)));
    assert_eq!(
        ix.absorb("br1", 5, &archive, "s2").unwrap(),
        Absorbed::Set("br1".into())
    );
    assert_eq!(ix.get("br1").unwrap().state(), BranchState::Archived);
    let edit = record("br1", 6, Some("s2"), Link::Edit);
    assert!(refused(&mut ix, "br1", 6, &edit).contains("archived"));
    let restore = record("br1", 6, Some("s2"), set("br1", None, Some(false)));
    assert_eq!(
        ix.absorb("br1", 6, &restore, "s3").unwrap(),
        Absorbed::Set("br1".into())
    );
    assert_eq!(ix.get("br1").unwrap().state(), BranchState::Active);
    assert_eq!(
        ix.absorb("br1", 7, &record("br1", 7, Some("s3"), Link::Edit), "e")
            .unwrap(),
        Absorbed::Nothing
    );
}

/// A new-style `branchSet` (a transfer, or any with `at` or `appender`) is accepted only on
/// the branch it names; a foreign archive (`archived` with `at`, no `appender`, on another
/// log) is not the fold's to apply: its validity is branch authority's (plan Task 7).
#[test]
fn new_style_branch_set_only_on_the_branch_it_names() {
    let mut ix = BranchIndex::with_main();
    first(&mut ix, "br1", "main", 0);
    let at = Some(LogPos {
        seq: 1,
        hash: "rec-br1".into(),
    });
    let transfer = Link::BranchSet {
        branch_id: "br1".into(),
        name: None,
        archived: None,
        recovers: None,
        appender: Some(DEV.into()),
        from: Some(DEV.into()),
        at: at.clone(),
    };
    let on_parent = record("main", 3, None, transfer.clone());
    assert!(refused(&mut ix, "main", 3, &on_parent).contains("br1"));
    let own_log = record("br1", 2, Some("rec-br1"), transfer);
    assert_eq!(
        ix.absorb("br1", 2, &own_log, "t1").unwrap(),
        Absorbed::Set("br1".into())
    );
    let foreign = Link::BranchSet {
        branch_id: "br1".into(),
        name: None,
        archived: Some(true),
        recovers: None,
        appender: None,
        from: None,
        at,
    };
    let before = ix.clone();
    assert_eq!(
        ix.absorb("main", 3, &record("main", 3, None, foreign), "fa")
            .unwrap(),
        Absorbed::Nothing
    );
    assert_eq!(ix, before);
}
