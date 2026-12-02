//! Branches on their own logs (U2 stage 2, spec 4 §4.9.2 and §4.9.6; plan Tasks 2–4): a
//! create writes the child's first record and leaves the parent's head alone, `branchSet` is
//! on the branch's own log, every segment written is format 4, and a follower learns a branch
//! from its directory's own first segment, waiting while the parent is short of the fork.

use crate::integration_support;

use std::fs;
use std::path::{Path, PathBuf};

use fin_core::{CommittedTx, Link, Op, SCHEMA_VERSION, Tx};
use fin_store::segment;
use fin_store::{At, BranchCreate, BranchCreated, BranchSet, MAIN, Store, StoreError};
use integration_support as is;

fn commit_on(
    s: &mut Store,
    id: &str,
    branch: &str,
    ops: Vec<Op>,
) -> Result<CommittedTx, StoreError> {
    s.commit(Tx {
        tx_id: id.into(),
        author: "test".into(),
        branch: branch.into(),
        base_rev: s.head(branch),
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops,
    })
}

fn create(s: &mut Store, tx_id: &str, name: &str, from: &str, at: Option<At>) -> BranchCreated {
    s.create_branch(BranchCreate {
        tx_id: tx_id.into(),
        author: "test".into(),
        name: Some(name.into()),
        from: from.into(),
        at,
        dry_run: false,
        args_hash: None,
    })
    .unwrap()
}

fn set(
    s: &mut Store,
    tx_id: &str,
    branch: &str,
    name: Option<&str>,
    archived: Option<bool>,
) -> CommittedTx {
    s.set_branch(BranchSet {
        tx_id: tx_id.into(),
        author: "test".into(),
        branch: branch.into(),
        name: name.map(String::from),
        archived,
        dry_run: false,
        args_hash: None,
        expect_head: None,
    })
    .unwrap()
}

fn files(dir: &Path, branch: &str) -> Vec<PathBuf> {
    let d = dir.join(".finisher").join("segments").join(branch);
    let mut v: Vec<PathBuf> = fs::read_dir(d)
        .map(|rd| rd.filter_map(|e| Some(e.ok()?.path())).collect())
        .unwrap_or_default();
    v.retain(|p| p.extension().is_some_and(|x| x == "fseg"));
    v.sort();
    v
}

fn states(s: &Store) -> Vec<(String, u64, fin_core::Project)> {
    s.branches(true)
        .unwrap()
        .into_iter()
        .map(|b| {
            let (rev, p) = s.snapshot(&b.id).unwrap();
            (b.id, rev, p)
        })
        .collect()
}

fn applied(s: &mut Store, e: &is::Env) -> Vec<(String, String)> {
    let r = e.poll(s);
    r.events
        .iter()
        .filter_map(|ev| match ev {
            fin_store::StoreEvent::Applied(c) => Some((c.tx.branch.clone(), c.tx.tx_id.clone())),
            _ => None,
        })
        .collect()
}

fn pair(b: &str, t: &str) -> (String, String) {
    (b.to_string(), t.to_string())
}

/// §4.9.6 "create records the child's first record and leaves the parent's head alone".
#[test]
fn create_records_the_childs_first_record_and_leaves_the_parent_head() {
    let e = is::env();
    let mut a = e.create("a");
    let a1 = is::tg(&a, "a1");
    let br1 = is::tg(&a, "br1");
    commit_on(&mut a, "t1", MAIN, vec![is::asset("/m/a.mov")]).unwrap();
    let t2 = commit_on(&mut a, "t2", MAIN, vec![is::insert(0, &a1)]).unwrap();
    let c = create(&mut a, "b1", "feature", MAIN, None);
    assert_eq!(c.record.tx.branch, br1, "the record is on the child's log");
    assert_eq!(c.record.rev, 3, "forkSeq + 1");
    assert_eq!((c.branch.fork_seq, c.branch.head), (2, 3));
    assert_eq!(a.head(MAIN), 2, "the parent's head does not move");
    assert_eq!(a.head(&br1), 3);
    let Some(Link::Branch {
        parent,
        appender,
        fork_hash,
        ..
    }) = c.record.link.as_deref()
    else {
        panic!("a branch record: {:?}", c.record.link);
    };
    assert_eq!(parent.as_deref(), Some(MAIN));
    let appender = appender.as_deref().unwrap();
    assert!(
        appender.len() == 64
            && appender
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
        "the creating device's hash: {appender}"
    );
    assert!(fork_hash.is_some());
    let _ = t2;
    let edit = commit_on(&mut a, "c1", "feature", vec![is::insert(1, &a1)]).unwrap();
    assert_eq!((edit.tx.branch.as_str(), edit.rev), (br1.as_str(), 4));
    assert_eq!(a.head(MAIN), 2);
    // Main's own edits continue at its own seq.
    let m = commit_on(&mut a, "t3", MAIN, vec![is::insert(2, &a1)]).unwrap();
    assert_eq!(m.rev, 3);
}

/// §4.9.6 "an archived branch takes its own `branchSet` and refuses content".
#[test]
fn branch_set_is_on_the_branchs_own_log() {
    let e = is::env();
    let mut a = e.create("a");
    let a1 = is::tg(&a, "a1");
    let br1 = is::tg(&a, "br1");
    commit_on(&mut a, "t1", MAIN, vec![is::asset("/m/a.mov")]).unwrap();
    create(&mut a, "b1", "feature", MAIN, None);
    let r = set(&mut a, "s1", "feature", Some("cut"), None);
    assert_eq!((r.tx.branch.as_str(), r.rev), (br1.as_str(), 3));
    let r = set(&mut a, "s2", "cut", None, Some(true));
    assert_eq!((r.tx.branch.as_str(), r.rev), (br1.as_str(), 4));
    assert_eq!(a.head(MAIN), 1, "nothing on the parent");
    let err = fin_core::CoreError::from(
        commit_on(&mut a, "c1", &br1, vec![is::insert(0, &a1)]).unwrap_err(),
    );
    assert_eq!(err.code, "BRANCH_ARCHIVED");
    let r = set(&mut a, "s3", &format!("cut#{br1}"), None, Some(false));
    assert_eq!((r.tx.branch.as_str(), r.rev), (br1.as_str(), 5));
    commit_on(&mut a, "c2", &br1, vec![is::insert(0, &a1)]).unwrap();
}

/// A retried create (same txId) answers the branch it made, bound to the child's parent.
#[test]
fn a_retried_create_answers_the_same_branch() {
    let e = is::env();
    let mut a = e.create("a");
    let br1 = is::tg(&a, "br1");
    commit_on(&mut a, "t1", MAIN, vec![is::asset("/m/a.mov")]).unwrap();
    let first = create(&mut a, "b1", "feature", MAIN, None);
    let again = create(&mut a, "b1", "feature", MAIN, None);
    assert_eq!(again.branch.id, br1);
    assert_eq!(again.record.rev, first.record.rev);
    assert_eq!(
        a.branches(true).unwrap().len(),
        2,
        "main and the one branch"
    );
}

/// §4.9.6 "every segment and record written is format 4", `main` included.
#[test]
fn every_segment_written_is_format_4() {
    let e = is::env();
    let mut a = e.create("a");
    let a1 = is::tg(&a, "a1");
    let br1 = is::tg(&a, "br1");
    commit_on(&mut a, "t1", MAIN, vec![is::asset("/m/a.mov")]).unwrap();
    create(&mut a, "b1", "feature", MAIN, None);
    commit_on(&mut a, "c1", "feature", vec![is::insert(0, &a1)]).unwrap();
    e.flush(&mut a);
    for b in [MAIN, br1.as_str()] {
        let fs = files(&e.dir, b);
        assert!(!fs.is_empty(), "{b} exported");
        for p in fs {
            let seg = segment::decode(&fs::read(&p).unwrap()).unwrap();
            assert_eq!(
                (seg.header.format_version, seg.header.min_reader_version),
                (4, 4),
                "{}",
                p.display()
            );
        }
    }
    // The child's first segment names its own first record, at forkSeq + 1, with no prev.
    let seg = segment::decode(&fs::read(&files(&e.dir, &br1)[0]).unwrap()).unwrap();
    assert_eq!(seg.header.prev_segment_hash, None);
    assert_eq!(seg.header.first_seq, 2);
    let first = format!("blake3:{}", blake3::hash(&seg.records[0]).to_hex());
    assert_eq!(seg.header.branch_record.as_deref(), Some(first.as_str()));
    // Main's log holds no branch record.
    for p in files(&e.dir, MAIN) {
        let seg = segment::decode(&fs::read(&p).unwrap()).unwrap();
        for r in &seg.records {
            let v: serde_json::Value = serde_json::from_slice(r).unwrap();
            assert_ne!(v["kind"], "branch");
        }
    }
}

/// §4.9.6 "import classifies a directory by its own first segment": a branch, a fork below
/// the head, a fork at 0 and a grandchild reach a follower.
#[test]
fn follower_learns_a_branch_from_its_own_first_segment() {
    let e = is::env();
    let mut a = e.create("a");
    let a1 = is::tg(&a, "a1");
    let (br1, br2, br3) = (is::tg(&a, "br1"), is::tg(&a, "br2"), is::tg(&a, "br3"));
    let mut b = e.open("b");
    commit_on(&mut a, "t1", MAIN, vec![is::asset("/m/a.mov")]).unwrap();
    commit_on(&mut a, "t2", MAIN, vec![is::insert(0, &a1)]).unwrap();
    create(&mut a, "b1", "feature", MAIN, None);
    commit_on(&mut a, "c1", "feature", vec![is::insert(1, &a1)]).unwrap();
    create(&mut a, "b2", "zero", MAIN, Some(At::Seq(0)));
    create(&mut a, "b3", "deep", "feature", None);
    commit_on(&mut a, "d1", "deep", vec![is::insert(2, &a1)]).unwrap();
    e.flush(&mut a);
    let got = applied(&mut b, &e);
    for want in [
        pair(MAIN, "t2"),
        pair(&br1, "b1"),
        pair(&br1, "c1"),
        pair(&br2, "b2"),
        pair(&br3, "b3"),
        pair(&br3, "d1"),
    ] {
        assert!(got.contains(&want), "{want:?} in {got:?}");
    }
    assert_eq!(b.branches(true).unwrap(), a.branches(true).unwrap());
    assert_eq!(states(&b), states(&a));
    assert!(b.status().unknown_branches.is_empty());
}

/// §4.9.2 "Waiting": a child waits while its parent's chain has not reached `forkSeq`, and
/// is applied once it has.
#[test]
fn a_child_waits_until_its_parent_reaches_the_fork() {
    let e = is::env();
    let mut a = e.create("a");
    let a1 = is::tg(&a, "a1");
    let br1 = is::tg(&a, "br1");
    let mut b = e.open("b");
    commit_on(&mut a, "t1", MAIN, vec![is::asset("/m/a.mov")]).unwrap();
    e.flush(&mut a);
    let early = files(&e.dir, MAIN);
    commit_on(&mut a, "t2", MAIN, vec![is::insert(0, &a1)]).unwrap();
    create(&mut a, "b1", "feature", MAIN, None);
    commit_on(&mut a, "c1", "feature", vec![is::insert(1, &a1)]).unwrap();
    e.flush(&mut a);
    let hidden = e.root.join("hidden");
    fs::create_dir_all(&hidden).unwrap();
    let late: Vec<PathBuf> = files(&e.dir, MAIN)
        .into_iter()
        .filter(|p| !early.contains(p))
        .collect();
    assert_eq!(late.len(), 1);
    for p in &late {
        fs::rename(p, hidden.join(p.file_name().unwrap())).unwrap();
    }
    let got = applied(&mut b, &e);
    assert_eq!(got, [pair(MAIN, "t1")]);
    assert_eq!(b.status().unknown_branches, std::slice::from_ref(&br1));
    for p in &late {
        fs::rename(hidden.join(p.file_name().unwrap()), p).unwrap();
    }
    let got = applied(&mut b, &e);
    assert_eq!(got, [pair(MAIN, "t2"), pair(&br1, "b1"), pair(&br1, "c1")]);
    assert!(b.status().unknown_branches.is_empty());
    assert_eq!(states(&b), states(&a));
}

/// A grandchild waits on its parent the same way, parents first.
#[test]
fn a_grandchild_waits_on_its_parent() {
    let e = is::env();
    let mut a = e.create("a");
    let a1 = is::tg(&a, "a1");
    let (br1, br2) = (is::tg(&a, "br1"), is::tg(&a, "br2"));
    let mut b = e.open("b");
    commit_on(&mut a, "t1", MAIN, vec![is::asset("/m/a.mov")]).unwrap();
    create(&mut a, "b1", "feature", MAIN, None);
    commit_on(&mut a, "c1", "feature", vec![is::insert(0, &a1)]).unwrap();
    create(&mut a, "b2", "deep", "feature", None);
    commit_on(&mut a, "d1", "deep", vec![is::insert(1, &a1)]).unwrap();
    e.flush(&mut a);
    let hidden = e.root.join("hidden");
    fs::create_dir_all(&hidden).unwrap();
    let child = files(&e.dir, &br1);
    for p in &child {
        fs::rename(p, hidden.join(p.file_name().unwrap())).unwrap();
    }
    let got = applied(&mut b, &e);
    assert_eq!(got, [pair(MAIN, "t1")]);
    let mut waiting = b.status().unknown_branches;
    waiting.sort();
    assert_eq!(waiting, std::slice::from_ref(&br2));
    for p in &child {
        fs::rename(hidden.join(p.file_name().unwrap()), p).unwrap();
    }
    let got = applied(&mut b, &e);
    assert_eq!(
        got,
        [
            pair(&br1, "b1"),
            pair(&br1, "c1"),
            pair(&br2, "b2"),
            pair(&br2, "d1")
        ]
    );
    assert_eq!(states(&b), states(&a));
}
