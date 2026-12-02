//! Branch authority (U2 stage 2, spec 4 §4.9.4 "Branch authority"): a folder appends to a
//! branch only when the branch's effective appender (its latest valid transfer, else its
//! `branch` record's `appender`; `main`: the home folder) is claimed in its own `devices/`;
//! otherwise a write is `PROJECT_READ_ONLY` `REMOTE_OWNER`. Transfers are resolved before the
//! epoch rule (never a `CHAIN_FORK`): the lines they beat are `TRANSFERRED`, children forked
//! from those `ORPHANED`. A foreign archive is in effect while the archived branch's head is
//! its `at` and its log holds the merge. Stage 2 has no command that writes a transfer or a
//! foreign archive: the tests write those records directly (`append_link_for_test`).
//!
//! Folders: `P` is home (A writes it, F follows); `Q` is a copy of it made "by a pull": its
//! project file names `replicaOf`, and its `devices/` holds only B's claim.

use crate::integration_support;

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use fin_core::record::LogPos;
use fin_core::{CoreError, Link, Op, Rational, SCHEMA_VERSION, Tx};
use fin_store::{BranchCreate, BranchSet, MAIN, MergeReq, ReadOnlyReason, Store, db_path};
use integration_support::{asset, copy_dir, edit_project_file, insert, tg};
use rusqlite::Connection;
use tempfile::TempDir;

struct Env {
    _tmp: TempDir,
    root: PathBuf,
}

fn env() -> Env {
    let tmp = tempfile::tempdir().unwrap();
    Env {
        root: tmp.path().to_path_buf(),
        _tmp: tmp,
    }
}

impl Env {
    fn data(&self, server: &str) -> PathBuf {
        self.root.join(format!("server-{server}"))
    }
    fn dir(&self, folder: &str) -> PathBuf {
        self.root.join(folder)
    }
}

/// Server `name` opening `folder`, on the test lease at `epoch`.
fn open(e: &Env, name: &str, folder: &str, epoch: u64) -> Store {
    let mut s = Store::open(&e.data(name), &e.dir(folder)).unwrap();
    s.set_test_lease(epoch, true);
    s.import().unwrap();
    s
}

/// A server whose DB is a copy of `a`'s, on folder `folder`, test lease at `epoch`.
fn copy_of(e: &Env, a: &Store, name: &str, folder: &str, epoch: u64) -> Store {
    let to = db_path(&e.data(name), a.project_id());
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    Connection::open(a.db_path())
        .unwrap()
        .execute("VACUUM INTO ?1", [to.to_string_lossy()])
        .unwrap();
    let mut s = Store::open(&e.data(name), &e.dir(folder)).unwrap();
    s.set_test_lease(epoch, true);
    s
}

fn tx(s: &Store, id: &str, branch: &str, ops: Vec<Op>) -> Tx {
    Tx {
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
    }
}

fn on(s: &mut Store, id: &str, branch: &str, ops: Vec<Op>) {
    let t = tx(s, id, branch, ops);
    s.commit(t).unwrap();
}

/// A one-item insert on `branch` at `at`.
fn ins(s: &mut Store, id: &str, branch: &str, at: i64) {
    let a1 = a1(s);
    on(s, id, branch, vec![insert(at, &a1)]);
}

fn refused(s: &mut Store, id: &str, branch: &str) -> CoreError {
    let a1 = a1(s);
    let t = tx(s, id, branch, vec![insert(0, &a1)]);
    s.commit(t).unwrap_err().into()
}

fn branch(s: &mut Store, tx_id: &str, name: &str, from: &str) -> Result<String, CoreError> {
    s.create_branch(BranchCreate {
        tx_id: tx_id.into(),
        author: "test".into(),
        name: Some(name.into()),
        from: from.into(),
        at: None,
        dry_run: false,
        args_hash: None,
    })
    .map(|c| c.branch.id)
    .map_err(Into::into)
}

fn set(
    s: &mut Store,
    tx_id: &str,
    b: &str,
    name: Option<&str>,
    archived: Option<bool>,
) -> Result<(), CoreError> {
    s.set_branch(BranchSet {
        tx_id: tx_id.into(),
        author: "test".into(),
        branch: b.into(),
        name: name.map(Into::into),
        archived,
        dry_run: false,
        args_hash: None,
        expect_head: None,
    })
    .map(|_| ())
    .map_err(Into::into)
}

fn export(s: &mut Store) -> u32 {
    let t = Instant::now();
    s.tick_report(t).unwrap();
    let r = s.tick_report(t + Duration::from_secs(3)).unwrap().export;
    assert_eq!(r.error, None);
    r.segments_written
}

fn a1(s: &Store) -> String {
    let (_, p) = s.snapshot(MAIN).unwrap();
    p.assets.keys().next().unwrap().clone()
}

/// `(seq, txHash)` of `branch`'s head.
fn head_pos(s: &Store, branch: &str) -> LogPos {
    let c = Connection::open(s.db_path()).unwrap();
    let (seq, hash): (i64, String) = c
        .query_row(
            "SELECT seq, tx_hash FROM txs WHERE branch = ?1 ORDER BY seq DESC LIMIT 1",
            [branch],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    LogPos {
        seq: seq as u64,
        hash,
    }
}

fn transfer(branch: &str, to: &str, from: &str, at: LogPos) -> Link {
    Link::BranchSet {
        branch_id: branch.into(),
        name: None,
        archived: None,
        recovers: None,
        appender: Some(to.into()),
        from: Some(from.into()),
        at: Some(at),
    }
}

/// `(txId, reason)` of the current quarantine rows, sorted.
fn reasons(s: &Store) -> Vec<(String, String)> {
    let c = Connection::open(s.db_path()).unwrap();
    let mut stmt = c
        .prepare("SELECT record_bytes, reason FROM quarantine WHERE current = 1")
        .unwrap();
    let mut out: Vec<(String, String)> = stmt
        .query_map([], |r| {
            let b: Vec<u8> = r.get(0)?;
            let v: serde_json::Value = serde_json::from_slice(&b).unwrap();
            Ok((v["txId"].as_str().unwrap().to_string(), r.get(1)?))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    out.sort();
    out
}

fn assert_remote(err: &CoreError, b: &str) {
    assert_eq!(err.code, "PROJECT_READ_ONLY", "{err:?}");
    assert_eq!(err.details["reason"], "REMOTE_OWNER", "{err:?}");
    assert_eq!(err.details["branch"], b, "{err:?}");
    assert!(
        err.fix
            .as_deref()
            .unwrap_or("")
            .contains("fin branch new --from"),
        "{err:?}"
    );
}

/// The segments of `branch` in folder `from` copied into folder `to` (a push or a pull).
fn carry(e: &Env, from: &str, to: &str, branch: &str) {
    let src = e.dir(from).join(".finisher/segments").join(branch);
    copy_dir(&src, &e.dir(to).join(".finisher/segments").join(branch));
}

/// `P` with `main` (`t0`) and `one` (`br1`, A's), exported; `Q` a pulled copy of it.
fn two_folders(e: &Env) -> (Store, String) {
    let mut a = Store::create(
        &e.data("a"),
        &e.dir("P"),
        "Demo",
        Rational::from_int(30),
        None,
    )
    .unwrap();
    a.set_test_lease(1, true);
    let one = tg(&a, "br1");
    on(&mut a, "t0", MAIN, vec![asset("/m/0.mov")]);
    assert_eq!(branch(&mut a, "b1", "one", MAIN).unwrap(), one);
    export(&mut a);
    copy_dir(&e.dir("P"), &e.dir("Q"));
    let q = e.dir("Q");
    fs::remove_dir_all(q.join(".finisher/devices")).unwrap();
    let _ = fs::remove_dir_all(q.join(".finisher/leases"));
    let serving = a.device_hash_for_test();
    edit_project_file(&q, |m| {
        m.insert("replicaOf".into(), serving.into());
    });
    (a, one)
}

#[test]
fn a_replica_appends_only_to_its_own_branches() {
    let e = env();
    let (mut a, one) = two_folders(&e);
    let mut b = open(&e, "b", "Q", 1);
    // `main` (Q is not home) and A's `one` are another device's.
    for br in [MAIN, one.as_str()] {
        assert_eq!(
            b.read_only_for(br),
            Some(ReadOnlyReason::RemoteOwner),
            "{br}"
        );
        assert_remote(&refused(&mut b, &format!("w-{br}"), br), br);
    }
    assert_eq!(b.read_only(), None, "a per-branch reason");
    let ro = |s: &Store| -> Vec<(String, Option<ReadOnlyReason>)> {
        s.status()
            .branches
            .into_iter()
            .map(|x| (x.branch, x.read_only.map(|r| r.reason)))
            .collect()
    };
    let remote = Some(ReadOnlyReason::RemoteOwner);
    assert_eq!(ro(&b), [(MAIN.to_string(), remote), (one.clone(), remote)]);
    // Renaming or archiving it is refused too; forking a child is the fix, and the child is B's.
    let err = set(&mut b, "ren", &one, Some("mine"), None).unwrap_err();
    assert_remote(&err, &one);
    let err = set(&mut b, "arc", &one, None, Some(true)).unwrap_err();
    assert_remote(&err, &one);
    let kid = branch(&mut b, "bk", "kid", &one).unwrap();
    ins(&mut b, "k1", &kid, 0);
    assert_eq!(b.read_only_for(&kid), None);

    // The home folder appends to both; so does a copy of it (it carries its claims).
    assert_eq!(a.read_only_for(MAIN), None);
    ins(&mut a, "t1", MAIN, 0);
    ins(&mut a, "x1", &one, 0);
    export(&mut a);
    copy_dir(&e.dir("P"), &e.dir("P2"));
    let mut c = open(&e, "c", "P2", 1);
    assert_eq!((c.read_only_for(MAIN), c.read_only_for(&one)), (None, None));
    ins(&mut c, "c1", &one, 1);
}

#[test]
fn a_transfer_moves_the_appender() {
    let e = env();
    let (mut a, one) = two_folders(&e);
    let mut b = open(&e, "b", "Q", 1);
    let mut f = copy_of(&e, &a, "f", "P", 0);
    let (ha, hb) = (a.device_hash_for_test(), b.device_hash_for_test());
    // A hands `one` over to B at its exported head: A's later writes are refused.
    let at = head_pos(&a, &one);
    a.append_link_for_test("tr", &one, transfer(&one, &hb, &ha, at))
        .unwrap();
    assert_remote(&refused(&mut a, "x2", &one), &one);
    export(&mut a);
    // B reads it (a pull): `one` is B's now.
    carry(&e, "P", "Q", &one);
    b.import().unwrap();
    assert_eq!(b.read_only_for(&one), None);
    ins(&mut b, "y1", &one, 0);
    // A follower in P sees the same appender; any other `from` is malformed.
    f.import().unwrap();
    assert_eq!(f.head(&one), a.head(&one));
    assert!(reasons(&f).is_empty(), "{:?}", reasons(&f));

    // `main`: a transfer from "home" moves it; one from a device hash is MALFORMED.
    let at = head_pos(&a, MAIN);
    a.append_link_for_test("bad", MAIN, transfer(MAIN, &hb, &ha, at.clone()))
        .unwrap();
    export(&mut a);
    f.import().unwrap();
    assert_eq!(reasons(&f), [("bad".to_string(), "MALFORMED".to_string())]);
}

#[test]
fn a_transfer_of_main_from_home() {
    let e = env();
    let (mut a, _) = two_folders(&e);
    let mut b = open(&e, "b", "Q", 1);
    let hb = b.device_hash_for_test();
    let at = head_pos(&a, MAIN);
    a.append_link_for_test("tm", MAIN, transfer(MAIN, &hb, "home", at))
        .unwrap();
    export(&mut a);
    assert_remote(&refused(&mut a, "m1", MAIN), MAIN);
    carry(&e, "P", "Q", MAIN);
    b.import().unwrap();
    assert_eq!(
        b.read_only_for(MAIN),
        None,
        "the replica appends to main now"
    );
    ins(&mut b, "m2", MAIN, 0);
}

/// At one seq a valid transfer beats a sibling that is not one, whatever the epochs; the
/// lost line is `TRANSFERRED` (a follower that applied it rewinds it), a child forked on it is
/// `ORPHANED`; a fresh follower agrees.
#[test]
fn a_transfer_beats_its_sibling_and_its_line() {
    let e = env();
    let (mut a, one) = two_folders(&e);
    let mut d = copy_of(&e, &a, "d", "P", 5);
    let mut f = copy_of(&e, &a, "f", "P", 0);
    let mut g = copy_of(&e, &a, "g", "P", 0);
    let ha = a.device_hash_for_test();
    let hd = d.device_hash_for_test();
    let at = head_pos(&a, &one);
    // A (epoch 1) hands `one` to D at its head; D (epoch 5), not seeing it, keeps writing
    // on `one` and forks `kid` there, and exports first.
    a.set_test_lease(1, true);
    a.append_link_for_test("tr", &one, transfer(&one, &hd, &ha, at))
        .unwrap();
    ins(&mut d, "d1", &one, 0);
    let kid = branch(&mut d, "dk", "kid", &one).unwrap();
    ins(&mut d, "d2", &kid, 1);
    let had = all_files(&e);
    export(&mut d);
    f.import().unwrap();
    assert_eq!(f.head(&kid), d.head(&kid), "F applied D's line");
    // A exports without importing D's line first.
    hidden(&new_since(&e, &had), || export(&mut a));
    let r = f.import().unwrap();
    assert!(r.fork.is_none(), "never a CHAIN_FORK: {r:?}");
    let want = [
        ("d1".to_string(), "TRANSFERRED".to_string()),
        ("d2".to_string(), "ORPHANED".to_string()),
        ("dk".to_string(), "ORPHANED".to_string()),
    ];
    assert_eq!(reasons(&f), want);
    g.import().unwrap();
    assert_eq!(reasons(&g), want);
    assert_eq!(g.snapshot(&one).unwrap(), f.snapshot(&one).unwrap());
}

/// The reviewer's scenario: two copies of a home folder. S, in the copy, hands A's `one` to
/// itself (unexported); A's ordinary record at the same seq, at a higher epoch, arrives first.
/// S keeps its transfer and A's record is `TRANSFERRED`, as a follower that sees both exported
/// decides; never a `CHAIN_FORK`.
#[test]
fn an_unexported_transfer_keeps_against_an_arriving_sibling() {
    let e = env();
    let (mut a, one) = two_folders(&e);
    copy_dir(&e.dir("P"), &e.dir("P2"));
    let mut s = open(&e, "s", "P2", 1);
    let (ha, hs) = (a.device_hash_for_test(), s.device_hash_for_test());
    let at = head_pos(&s, &one);
    s.append_link_for_test("T", &one, transfer(&one, &hs, &ha, at))
        .unwrap();
    a.set_test_lease(5, true);
    ins(&mut a, "R", &one, 0);
    export(&mut a);
    carry(&e, "P", "P2", &one);
    let r = s.import().unwrap();
    assert!(r.fork.is_none(), "never a CHAIN_FORK: {r:?}");
    assert_eq!(reasons(&s), [("R".to_string(), "TRANSFERRED".to_string())]);
    assert_eq!(head_pos(&s, &one).hash, hash_of(&s, "T"), "S keeps T");
    assert_eq!(s.read_only_for(&one), None, "S's own now");
    // A follower of P2 that sees both exported agrees.
    export(&mut s);
    let mut f = open(&e, "f", "P2", 0);
    assert_eq!(reasons(&f), [("R".to_string(), "TRANSFERRED".to_string())]);
    assert_eq!(head_pos(&f, &one).hash, hash_of(&s, "T"));
    f.import().unwrap();
}

/// A foreign archive: on `main`, after a merge of `two` whose `sourceAt` is `two`'s head, it
/// archives `two`; a later record on `two` voids it; without the merge it is inert.
#[test]
fn a_foreign_archive_needs_the_merge_and_the_head() {
    let e = env();
    let (mut a, _) = two_folders(&e);
    let two = branch(&mut a, "b2", "two", MAIN).unwrap();
    ins(&mut a, "w1", &two, 0);
    let three = branch(&mut a, "b3", "three", MAIN).unwrap();
    let archive = |b: &str, at: LogPos| Link::BranchSet {
        branch_id: b.into(),
        name: None,
        archived: Some(true),
        recovers: None,
        appender: None,
        from: None,
        at: Some(at),
    };
    // Without a merge: inert.
    let at = head_pos(&a, &three);
    let r = a
        .append_link_for_test("fa3", MAIN, archive(&three, at))
        .unwrap();
    assert_eq!(r.tx.branch, MAIN, "on its writer's log (its seen window)");
    let active = |s: &Store, b: &str| s.branches(false).unwrap().iter().any(|v| v.id == b);
    assert!(active(&a, &three));
    // With the merge of `two` at its head: archived.
    a.merge(MergeReq {
        tx_id: "m".into(),
        author: "test".into(),
        from: two.clone(),
        into: MAIN.into(),
        skip_conflicting: false,
        include: None,
        source_up_to: None,
        dry_run: false,
        args_hash: None,
        source_generation: None,
    })
    .unwrap();
    let at = head_pos(&a, &two);
    a.append_link_for_test("fa2", MAIN, archive(&two, at))
        .unwrap();
    assert!(!active(&a, &two), "archived by the foreign archive");
    // A later record on `two` (its appender's restore, here a rename) voids it.
    a.append_link_for_test(
        "own",
        &two,
        Link::BranchSet {
            branch_id: two.clone(),
            name: Some("two-b".into()),
            archived: None,
            recovers: None,
            appender: None,
            from: None,
            at: None,
        },
    )
    .unwrap();
    assert!(active(&a, &two), "the appender's own record wins");
}

/// A claim set that does not decode fails closed: device-owned branches are `REMOTE_OWNER`,
/// `main` (home) stays writable.
#[test]
fn an_undecodable_claim_set_fails_closed() {
    let e = env();
    let (mut a, one) = two_folders(&e);
    ins(&mut a, "x0", &one, 0);
    let set = fin_store::names::ClaimSetName::new();
    let dir = e.dir("P").join(".finisher/devices");
    fs::write(dir.join(set.to_string()), b"{not json").unwrap();
    a.import().unwrap();
    assert_eq!(a.read_only_for(&one), Some(ReadOnlyReason::RemoteOwner));
    assert_remote(&refused(&mut a, "x", &one), &one);
    // Its committed record still exports: fail-closed refuses new writes only.
    assert_eq!(export(&mut a), 1);
    assert_eq!(a.read_only_for(MAIN), None);
    fs::remove_file(dir.join(set.to_string())).unwrap();
    a.import().unwrap();
    assert_eq!(a.read_only_for(&one), None);
}

fn hash_of(s: &Store, tx_id: &str) -> String {
    Connection::open(s.db_path())
        .unwrap()
        .query_row("SELECT tx_hash FROM txs WHERE tx_id = ?1", [tx_id], |r| {
            r.get(0)
        })
        .unwrap()
}

/// Two valid transfers at one seq: the lowest `txHash` wins, the other is `TRANSFERRED`.
#[test]
fn among_transfers_the_lowest_tx_hash_wins() {
    let e = env();
    let (mut a, one) = two_folders(&e);
    let mut d = copy_of(&e, &a, "d", "P", 5);
    let mut f = copy_of(&e, &a, "f", "P", 0);
    let b = open(&e, "b", "Q", 1);
    let (ha, hb, hd) = (
        a.device_hash_for_test(),
        b.device_hash_for_test(),
        d.device_hash_for_test(),
    );
    let at = head_pos(&a, &one);
    a.append_link_for_test("ta", &one, transfer(&one, &hb, &ha, at.clone()))
        .unwrap();
    d.append_link_for_test("td", &one, transfer(&one, &hd, &ha, at))
        .unwrap();
    // Each exports without seeing the other's.
    let had = all_files(&e);
    export(&mut a);
    hidden(&new_since(&e, &had), || export(&mut d));
    let r = f.import().unwrap();
    assert!(r.fork.is_none(), "{r:?}");
    let (win, lose) = if hash_of(&a, "ta") < hash_of(&d, "td") {
        ("ta", "td")
    } else {
        ("td", "ta")
    };
    assert_eq!(reasons(&f), [(lose.to_string(), "TRANSFERRED".to_string())]);
    assert_eq!(hash_of(&f, win), head_pos(&f, &one).hash);
    // To B (not claimed in P), `one` is foreign here; to D, it is D's (claimed in P).
    let foreign = win == "ta";
    assert_eq!(
        f.read_only_for(&one),
        foreign.then_some(ReadOnlyReason::RemoteOwner)
    );
}

/// A transfer whose parent record is set aside (a stale line) falls with it: the `branch`
/// record's appender governs again.
#[test]
fn a_transfer_falls_with_its_set_aside_parent() {
    let e = env();
    let (mut a, one) = two_folders(&e);
    let mut d = copy_of(&e, &a, "d", "P", 5);
    let mut f = copy_of(&e, &a, "f", "P", 0);
    let b = open(&e, "b", "Q", 1);
    let (ha, hb) = (a.device_hash_for_test(), b.device_hash_for_test());
    // A (epoch 1) writes x on `one`, then hands it to B after x; D (epoch 5) writes y at
    // the seq of x without seeing it.
    ins(&mut a, "x", &one, 0);
    let at = head_pos(&a, &one);
    a.append_link_for_test("tr", &one, transfer(&one, &hb, &ha, at))
        .unwrap();
    ins(&mut d, "y", &one, 1);
    export(&mut a);
    export(&mut d);
    f.import().unwrap();
    assert_eq!(
        reasons(&f),
        [
            ("tr".to_string(), "STALE_EPOCH".to_string()),
            ("x".to_string(), "STALE_EPOCH".to_string()),
        ]
    );
    assert_eq!(f.read_only_for(&one), None, "A's again, claimed here");
}

/// Every segment file in `P`.
fn all_files(e: &Env) -> Vec<PathBuf> {
    let root = e.dir("P").join(".finisher/segments");
    let mut out = vec![];
    for d in fs::read_dir(&root).unwrap().flatten() {
        for f in fs::read_dir(d.path()).unwrap().flatten() {
            out.push(f.path());
        }
    }
    out
}

fn new_since(e: &Env, had: &[PathBuf]) -> Vec<PathBuf> {
    all_files(e)
        .into_iter()
        .filter(|p| !had.contains(p))
        .collect()
}

/// `f` while `files` are hidden from listings.
fn hidden<T>(files: &[PathBuf], f: impl FnOnce() -> T) -> T {
    for p in files {
        fin_store::scan::hide_for_test(p);
    }
    let out = f();
    for p in files {
        fin_store::scan::unhide_for_test(p);
    }
    out
}

/// A merge whose source records later turn `TRANSFERRED` stays (its ops are copied) with its
/// `record_links` row, and `merged` is re-derived: the same as a follower that sees it all.
#[test]
fn a_merge_of_records_later_transferred_stays() {
    let e = env();
    let (mut a, one) = two_folders(&e);
    let mut d = copy_of(&e, &a, "d", "P", 5);
    let mut f = copy_of(&e, &a, "f", "P", 0);
    let mut g = copy_of(&e, &a, "g", "P", 0);
    let (ha, hd) = (a.device_hash_for_test(), d.device_hash_for_test());
    let at = head_pos(&a, &one);
    a.append_link_for_test("tr", &one, transfer(&one, &hd, &ha, at))
        .unwrap();
    ins(&mut d, "d1", &one, 0);
    let had = all_files(&e);
    export(&mut d);
    f.import().unwrap();
    f.merge(MergeReq {
        tx_id: "mg".into(),
        author: "test".into(),
        from: one.clone(),
        into: MAIN.into(),
        skip_conflicting: false,
        include: None,
        source_up_to: None,
        dry_run: false,
        args_hash: None,
        source_generation: None,
    })
    .unwrap();
    let merged = |s: &Store| {
        s.branches(true)
            .unwrap()
            .iter()
            .find(|b| b.id == one)
            .map(|b| b.state == fin_core::branch::BranchState::Merged)
    };
    assert_eq!(merged(&f), Some(true));
    hidden(&new_since(&e, &had), || export(&mut a));
    f.import().unwrap();
    assert_eq!(reasons(&f), [("d1".to_string(), "TRANSFERRED".to_string())]);
    let links: i64 = Connection::open(f.db_path())
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM record_links WHERE tx_id LIKE 'mg%' AND kind = 'merge'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(links, 1, "the merge keeps its link row");
    export(&mut f);
    g.import().unwrap();
    assert_eq!(reasons(&g), reasons(&f));
    assert_eq!(merged(&f), merged(&g), "re-derived as from scratch");
}

/// Resolving a branch, the status and an ordinary write read the authority kept beside the
/// index: none derives it from the whole log again; a `branchSet` write does, once.
#[test]
fn resolves_and_status_never_scan_the_log() {
    let e = env();
    let (mut a, one) = two_folders(&e);
    let two = branch(&mut a, "b2", "two", MAIN).unwrap();
    ins(&mut a, "w1", &two, 0);
    let n = Store::authority_scans_for_test();
    let _ = a.status();
    let _ = a.branches(true).unwrap();
    for b in [MAIN, one.as_str(), two.as_str()] {
        assert_eq!(a.read_only_for(b), None, "{b}");
        let _ = a.snapshot(b).unwrap();
    }
    ins(&mut a, "w2", &two, 0);
    let three = branch(&mut a, "b3", "three", &two).unwrap();
    ins(&mut a, "w3", &three, 0);
    assert_eq!(
        Store::authority_scans_for_test(),
        n,
        "no scan per resolve or write"
    );
    set(&mut a, "ren", &two, Some("deux"), None).unwrap();
    assert_eq!(
        Store::authority_scans_for_test(),
        n + 1,
        "a branchSet derives it once"
    );
}

/// The `branch_index` check's entries that name the authority rows.
fn authority_findings(s: &Store) -> Vec<serde_json::Value> {
    let r = s.verify();
    let c = r.checks.iter().find(|c| c.name == "branch_index").unwrap();
    c.details["index"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|v| v.get("authority").is_some())
        .cloned()
        .collect()
}

/// Batch B fix round (plan owner): the authority rows (`meta` `authority:<branch>`) are derived
/// state, so `verify` compares them with a fresh derivation and reports a mismatch with the
/// other `branch_index` drift: a changed, a missing and a stale row.
#[test]
fn verify_checks_the_authority_rows_against_the_log() {
    let e = env();
    let (a, one) = two_folders(&e);
    assert!(a.verify().ok, "{:#?}", a.verify());
    assert!(authority_findings(&a).is_empty());
    let db = a.db_path().to_path_buf();
    let key = format!("authority:{one}");
    let kept: String = Connection::open(&db)
        .unwrap()
        .query_row("SELECT value FROM meta WHERE key = ?1", [&key], |r| {
            r.get(0)
        })
        .unwrap();
    let tamper = |sql: &str| Connection::open(&db).unwrap().execute_batch(sql).unwrap();
    tamper(&format!(
        "UPDATE meta SET value = '{{\"appender\":\"{}\"}}' WHERE key = '{key}'",
        "cd".repeat(32)
    ));
    tamper("INSERT INTO meta VALUES ('authority:br9_zzzz', '{\"appender\":\"x\"}')");
    let found = authority_findings(&a);
    assert!(!a.verify().ok);
    let named: Vec<&str> = found
        .iter()
        .map(|v| v["branch"].as_str().unwrap())
        .collect();
    assert_eq!(named, [one.as_str(), "br9_zzzz"], "{found:#?}");
    assert_eq!(
        found[0]["authority"]["fromLog"],
        serde_json::from_str::<serde_json::Value>(&kept).unwrap()
    );
    assert_eq!(found[1]["authority"]["fromLog"], serde_json::Value::Null);
    tamper(&format!(
        "DELETE FROM meta WHERE key IN ('{key}', 'authority:br9_zzzz')"
    ));
    let found = authority_findings(&a);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert_eq!(found[0]["authority"]["stored"], serde_json::Value::Null);
}
