//! The same branch id made on two servers across a takeover (plan 4B Decision 33): both
//! `branch` records are first records of the one directory `segments/<id>/` (U2 stage 2,
//! spec 4 §4.9.2), told apart by each segment's `branchRecord`. The eligible one with the
//! higher `epoch`, then the lower `txHash`, holds the id; the loser's records (its `branch`
//! record, its edits, its `branchSet`s, all on its own log) are set aside as `ID_COLLISION`,
//! with its subtree. Every follower converges whatever the arrival order, and the parent
//! chains keep following.
//!
//! Real-lease scenarios as `tests/cascade.rs`: A (epoch 1) writes, pauses, B takes over
//! (epoch 2); A's late files reach the follower F before B's. Test-lease scenarios as
//! `tests/branch_follow.rs`.
//!
//! Since spec 4 §4.9.1 every device tags its ids, so two servers mint the same id only when
//! they share a tag: a tag collision or a cloned server id, which the collision machinery is
//! kept for. Every server that mints here is a clone of the first (its `server-id` copied
//! before it first opens, without `server-id.origin`, so it is kept; its first claim adopts
//! the first server's): one tag, the same ids. Followers are other devices.

use crate::integration_support;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use fin_core::{CommittedTx, Op, Rational, SCHEMA_VERSION, Tx};
use fin_store::{BranchCreate, MAIN, ReadOnlyReason, Store, db_path};
use integration_support::*;
use rusqlite::Connection;
use tempfile::TempDir;

fn on(s: &mut Store, id: &str, branch: &str, ops: Vec<Op>) -> CommittedTx {
    let base = s.head(branch);
    s.commit(Tx {
        tx_id: id.into(),
        author: "test".into(),
        branch: branch.into(),
        base_rev: base,
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops,
    })
    .unwrap()
}

/// Makes branch `name` off `from` at its head; returns its id.
fn branch(s: &mut Store, tx_id: &str, name: &str, from: &str) -> String {
    s.create_branch(BranchCreate {
        tx_id: tx_id.into(),
        author: "test".into(),
        name: Some(name.into()),
        from: from.into(),
        at: None,
        dry_run: false,
        args_hash: None,
    })
    .unwrap()
    .branch
    .id
}

fn db(s: &Store) -> Connection {
    Connection::open(s.db_path()).unwrap()
}

/// Every branch's state at its head.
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

/// `(id, name, parent)` of every branch in the index.
fn names(s: &Store) -> Vec<(String, String, Option<String>)> {
    s.branches(true)
        .unwrap()
        .into_iter()
        .map(|b| (b.id, b.name, b.parent))
        .collect()
}

/// The `txHash`es set aside now.
fn aside(s: &Store) -> BTreeSet<String> {
    s.quarantined_for_test().into_iter().map(|q| q.0).collect()
}

/// `(txId, reason)` of the current quarantine rows, sorted.
fn reasons(s: &Store) -> Vec<(String, String)> {
    let c = db(s);
    let mut stmt = c
        .prepare("SELECT record_bytes, reason FROM quarantine WHERE current = 1")
        .unwrap();
    let mut out: Vec<(String, String)> = stmt
        .query_map([], |r| {
            let bytes: Vec<u8> = r.get(0)?;
            let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            Ok((v["txId"].as_str().unwrap().to_string(), r.get(1)?))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    out.sort();
    out
}

/// `(txId, branch, seq, kind, ignored)` of every `record_links` row.
type Link = (String, String, i64, String, Option<String>);

fn links(s: &Store) -> Vec<Link> {
    let c = db(s);
    let mut stmt = c
        .prepare("SELECT tx_id, branch, seq, kind, ignored FROM record_links ORDER BY branch, seq")
        .unwrap();
    stmt.query_map([], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
    })
    .unwrap()
    .map(Result::unwrap)
    .collect()
}

fn ignored(s: &Store) -> Vec<String> {
    links(s)
        .into_iter()
        .filter(|l| l.4.is_some())
        .map(|l| l.0)
        .collect()
}

/// The `BRANCH_RECORDS_IGNORED` warning's text, if any.
fn ignored_warning(s: &Store) -> Option<String> {
    s.status()
        .warnings
        .into_iter()
        .find(|w| w.code == "BRANCH_RECORDS_IGNORED")
        .map(|w| w.message)
}

fn warns(s: &Store, code: &str) -> bool {
    s.status().warnings.iter().any(|w| w.code == code)
}

fn assert_verifies(s: &Store) {
    let v = s.verify();
    assert!(
        v.ok,
        "{:#?}",
        v.checks.iter().filter(|c| !c.ok).collect::<Vec<_>>()
    );
}

/// The follower `f` rebuilt from the folder (plan 4B Task 11) ends where it was: the same
/// states, index, links and quarantine set; and so does a server with no database. The
/// reasons are those of a follower that saw everything at once (`f`'s own `SUPERSEDED`
/// rows say what its old database did; the rebuilt one never applied them: `STALE_EPOCH`).
fn rebuild_matches(e: &Env, f: &mut Store) {
    let want = |s: &Store| (states(s), names(s), links(s), aside(s), ignored_warning(s));
    let before = want(f);
    let rep = f.rebuild().unwrap();
    assert_eq!(rep.import_error, None);
    assert!(rep.verify.ok, "{:#?}", rep.verify);
    e.poll(f);
    assert_eq!(want(f), before);
    assert_verifies(f);
    let fresh = e.open("rebuilt");
    assert_eq!(want(&fresh), before);
    assert_eq!(reasons(f), reasons(&fresh));
    assert_verifies(&fresh);
}

// ---- real lease ----------------------------------------------------------------------------

/// Gives server `to` the server id of `from` before `to` first opens (module docs).
fn clone_id(e: &Env, from: &str, to: &str) {
    fs::create_dir_all(e.data(to)).unwrap();
    fs::copy(e.data(from).join("server-id"), e.data(to).join("server-id")).unwrap();
}

/// `e.open(name)` as a clone of `a` (module docs).
fn open_clone(e: &Env, a: &Store, name: &str) -> Store {
    clone_id(e, "a", name);
    let s = e.open(name);
    assert_eq!((s.server_id(), tag(&s)), (a.server_id(), tag(a)));
    s
}

fn freeze(s: &Store) {
    s.lease().expect("holding").fail_heartbeats(u32::MAX);
}

fn poll_until_held(e: &Env, s: &mut Store, max: u64) {
    let mut waited = 0;
    while held_epoch(s).is_none() {
        assert!(waited <= max, "not acquired: {:?}", s.lease_state());
        e.advance(2);
        waited += 2;
        e.poll(s);
        // Leases are acquired on demand (U2 stage 3 Task 6): try as a write would.
        s.acquire_for_test(fin_store::MAIN);
    }
}

/// Every segment file of every branch directory.
fn all_segments(dir: &Path) -> Vec<PathBuf> {
    let root = dir.join(".finisher").join("segments");
    let mut out = vec![];
    for d in fs::read_dir(&root).into_iter().flatten().flatten() {
        if d.path().is_dir() {
            for f in fs::read_dir(d.path()).unwrap().flatten() {
                out.push(f.path());
            }
        }
    }
    out.sort();
    out
}

struct Split {
    b: Store,
    f: Store,
}

/// As `tests/cascade.rs`: A (epoch 1) commits `t0` and `before`, exports; F and B follow. A
/// pauses, B takes over (epoch 2). A's `late` writes (epoch 1) are exported and F applies
/// them before B, whose listing does not show them, writes `won` and exports. Then every
/// file is visible.
fn split(
    e: &Env,
    before: impl FnOnce(&mut Store),
    late: impl FnOnce(&mut Store),
    won: impl FnOnce(&mut Store),
) -> Split {
    split_with(e, true, before, late, won)
}

/// [`split`]; B is A's clone (one tag) only with `clone`.
fn split_with(
    e: &Env,
    clone: bool,
    before: impl FnOnce(&mut Store),
    late: impl FnOnce(&mut Store),
    won: impl FnOnce(&mut Store),
) -> Split {
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    before(&mut a);
    e.flush(&mut a);
    let mut f = e.open("f");
    let mut b = if clone {
        open_clone(e, &a, "b")
    } else {
        e.open("b")
    };
    freeze(&a);
    poll_until_held(e, &mut b, 80);
    assert_eq!(held_epoch(&b), Some(2));
    e.advance(10);
    e.poll(&mut b);
    assert_eq!(b.read_only(), None);

    a.set_test_lease(1, true);
    let had: BTreeSet<PathBuf> = all_segments(&e.dir).into_iter().collect();
    late(&mut a);
    e.flush(&mut a);
    let late_files: Vec<PathBuf> = all_segments(&e.dir)
        .into_iter()
        .filter(|p| !had.contains(p))
        .collect();
    e.poll(&mut f);
    for p in &late_files {
        fin_store::scan::hide_for_test(p);
    }
    won(&mut b);
    e.flush(&mut b);
    for p in &late_files {
        fin_store::scan::unhide_for_test(p);
    }
    drop(a);
    Split { b, f }
}

/// Every order in which the segments after the common one can reach a follower (one poll per
/// arrival) ends where a follower that saw them all at once is: the same states, quarantine
/// set, index and links, never `CHAIN_FORK`, nothing waiting. Exhaustive.
fn all_orders_converge(e: &Env, n_files: usize, n_aside: usize) {
    let root = e.dir.join(".finisher").join("segments");
    let files: Vec<PathBuf> = all_segments(&e.dir)
        .into_iter()
        .map(|p| p.strip_prefix(&root).unwrap().to_path_buf())
        .collect();
    assert_eq!(files.len(), n_files, "{files:?}");
    let first = segments(&e.dir)[0]
        .0
        .strip_prefix(&root)
        .unwrap()
        .to_path_buf();
    let rest: Vec<&PathBuf> = files.iter().filter(|p| **p != first).collect();
    let g = e.open("g");
    let want = |s: &Store| (states(s), aside(s), names(s), links(s), ignored_warning(s));
    let target = want(&g);
    assert_verifies(&g);
    assert_eq!(target.1.len(), n_aside, "{:?}", reasons(&g));

    let mut orders: Vec<Vec<usize>> = vec![vec![]];
    for _ in 0..rest.len() {
        orders = orders
            .into_iter()
            .flat_map(|o| {
                (0..rest.len())
                    .filter(|i| !o.contains(i))
                    .map(|i| {
                        let mut n = o.clone();
                        n.push(i);
                        n
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
    }
    par_each(&orders, |k, order| {
        let dir = e.root.join(format!("order-{k}"));
        copy_dir(&e.dir, &dir);
        for p in all_segments(&dir) {
            fs::remove_file(p).unwrap();
        }
        let put = |rel: &Path| {
            let to = dir.join(".finisher").join("segments").join(rel);
            fs::create_dir_all(to.parent().unwrap()).unwrap();
            fs::copy(root.join(rel), to).unwrap();
        };
        put(&first);
        let mut x = e.try_open_at(&format!("x{k}"), &dir).unwrap();
        for &i in order {
            put(rest[i]);
            e.poll(&mut x);
        }
        let seen: Vec<&PathBuf> = order.iter().map(|&i| rest[i]).collect();
        assert_eq!(want(&x), target, "order {seen:?}");
        assert_ne!(
            x.read_only_for(MAIN),
            Some(ReadOnlyReason::ChainFork),
            "{seen:?}"
        );
        assert!(x.status().unknown_branches.is_empty(), "{seen:?}");
        assert_verifies(&x);
    });
}

/// Review E4: A's late line (its `br1` and an edit on it) reaches F first; B's own `br1`
/// forks at the same point and has no edit of its own. F ends as B: B's empty br1, A's
/// records set aside.
#[test]
fn late_same_id_seen_first_converges() {
    let e = env();
    let Split { mut b, mut f } = split(
        &e,
        |_| {},
        |a| {
            let (br1, a1) = (tg(a, "br1"), tg(a, "a1"));
            assert_eq!(branch(a, "xb", "x-side", MAIN), br1);
            on(a, "x1", &br1, vec![insert(0, &a1)]);
        },
        |b| assert_eq!(branch(b, "yb", "y-side", MAIN), tg(b, "br1")),
    );
    let (br1, a1) = (tg(&b, "br1"), tg(&b, "a1"));
    assert_eq!(f.head(&br1), 3, "F applied A's late line");
    e.poll(&mut f);
    e.poll(&mut b);
    assert_eq!(states(&f), states(&b));
    assert_eq!(names(&f), names(&b));
    assert_eq!(f.head("y-side"), 2, "nothing of A's on B's br1");
    assert_eq!(aside(&f), aside(&b));
    assert_eq!(f.read_only_for(MAIN), Some(ReadOnlyReason::LeaseHeld));
    // B edits its br1; F follows.
    on(&mut b, "y1", &br1, vec![insert(3, &a1)]);
    e.flush(&mut b);
    e.poll(&mut f);
    assert_eq!(states(&f), states(&b));
    all_orders_converge(&e, 4, 2);
}

/// Task 10's reused-id case, every order (x1, yb, xb, y1 one poll each, …): A's late `br1`
/// with an edit, B's `br1` with an edit, same parent and fork point.
#[test]
fn reused_id_converges_in_every_arrival_order() {
    let e = env();
    split(
        &e,
        |_| {},
        |a| {
            let (br1, a1) = (tg(a, "br1"), tg(a, "a1"));
            assert_eq!(branch(a, "xb", "x-side", MAIN), br1);
            on(a, "x1", &br1, vec![insert(0, &a1)]);
        },
        |b| {
            let (br1, a1) = (tg(b, "br1"), tg(b, "a1"));
            assert_eq!(branch(b, "yb", "y-side", MAIN), br1);
            on(b, "y1", &br1, vec![insert(5, &a1)]);
        },
    );
    all_orders_converge(&e, 3, 2);
}

/// The new normal (spec 4 §4.9.1) beside [`reused_id_converges_in_every_arrival_order`]: two
/// devices (B not a clone) mint two ids, so nothing collides. A's late `branch` record is
/// the first record of its own log (spec 4 §4.9.2), so it competes with nothing on `main`:
/// A's branch is kept with its edit, B's is untouched, nothing is set aside.
#[test]
fn late_branches_of_two_devices_never_collide() {
    let e = env();
    let Split { mut b, mut f } = split_with(
        &e,
        false,
        |_| {},
        |a| {
            let (br1, a1) = (tg(a, "br1"), tg(a, "a1"));
            assert_eq!(branch(a, "xb", "x-side", MAIN), br1);
            on(a, "x1", &br1, vec![insert(0, &a1)]);
        },
        |b| assert_eq!(branch(b, "yb", "y-side", MAIN), tg(b, "br1")),
    );
    e.poll(&mut f);
    e.poll(&mut b);
    let ids: BTreeSet<String> = names(&f).into_iter().map(|n| n.0).collect();
    assert_eq!(ids.len(), 3, "{ids:?}");
    assert!(
        ids.contains(MAIN) && ids.contains(&tg(&b, "br1")),
        "{ids:?}"
    );
    assert_eq!(states(&f), states(&b));
    assert_eq!(names(&f), names(&b));
    assert_eq!(f.head("x-side"), 3, "A's branch with x1");
    assert_eq!(f.head("y-side"), 2);
    assert_eq!(reasons(&f), []);
    assert!(ignored(&f).is_empty());
    assert_verifies(&f);
}

/// Review E1 (B1): the same id on different parents. A's late `br2` is made on `br1`, on a
/// line nobody competes on, so it is applied; B's `br2` on `main` (epoch 2) holds the id. A's
/// `branch` record (the first of its own log, no longer an inert row on br1) and its edit are
/// `ID_COLLISION`; br1 keeps following, in every order.
#[test]
fn same_id_on_different_parents_converges_in_every_order() {
    let e = env();
    let Split { mut b, mut f } = split(
        &e,
        |a| assert_eq!(branch(a, "xs", "side", MAIN), tg(a, "br1")),
        |a| {
            let (br1, br2, a1) = (tg(a, "br1"), tg(a, "br2"), tg(a, "a1"));
            assert_eq!(branch(a, "xb", "x-deep", &br1), br2);
            on(a, "x2", &br2, vec![insert(0, &a1)]);
        },
        |b| {
            let (br2, a1) = (tg(b, "br2"), tg(b, "a1"));
            assert_eq!(branch(b, "yb", "y-two", MAIN), br2);
            on(b, "y2", &br2, vec![insert(4, &a1)]);
        },
    );
    let (br1, br2, a1) = (tg(&b, "br1"), tg(&b, "br2"), tg(&b, "a1"));
    assert_eq!(
        f.branches(true).unwrap()[2].name,
        "x-deep",
        "F followed A first"
    );
    e.poll(&mut f);
    e.poll(&mut b);
    assert_eq!(states(&f), states(&b));
    assert_eq!(
        names(&f)[2],
        (br2.clone(), "y-two".into(), Some(MAIN.into()))
    );
    assert_eq!(
        reasons(&f),
        [
            ("x2".to_string(), "ID_COLLISION".to_string()),
            ("xb".to_string(), "ID_COLLISION".to_string())
        ]
    );
    assert_eq!(reasons(&b), reasons(&f));
    assert!(ignored(&f).is_empty() && ignored(&b).is_empty());
    assert!(!warns(&f, "BRANCH_RECORDS_IGNORED"));
    assert!(
        f.head(&br1) == 2 && b.head(&br1) == 2,
        "br1 holds only its own branch record"
    );
    // br1 keeps following.
    on(&mut b, "s1", &br1, vec![insert(9, &a1)]);
    e.flush(&mut b);
    e.poll(&mut f);
    assert_eq!(states(&f), states(&b));
    assert_verifies(&f);
    assert_verifies(&b);
    rebuild_matches(&e, &mut f);
    all_orders_converge(&e, 5, 2);
}

fn new_files(dir: &Path, had: &BTreeSet<PathBuf>) -> Vec<PathBuf> {
    all_segments(dir)
        .into_iter()
        .filter(|p| !had.contains(p))
        .collect()
}

/// Re-review of 9b (H1): the record that won an id collision is set aside later (its parent
/// line loses to a third holder), so the loser holds the id again. A (epoch 1) makes `br1`;
/// A's late `br2` on `main` with an edit; B (epoch 2) writes `y1` on `br1` and makes its own
/// `br2` on it (its fork point is `y1`, since a `branch` record is the first of the child's
/// own log, spec 4 §4.9.2) with an edit, exported late; C (epoch 3) takes over without B's
/// files and writes on `br1` at the seq of `y1`. The follower sees A, then B, then C: B's
/// record wins `br2` first, then C's line takes out its fork point, and A's `br2` comes back
/// with its edit, as on a follower that saw everything at once; in every arrival order.
#[test]
fn winner_record_later_superseded_gives_the_id_back() {
    let e = env();
    let mut a = e.create("a");
    let [a1, br1, br2] = ["a1", "br1", "br2"].map(|i| tg(&a, i));
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    assert_eq!(branch(&mut a, "xs", "side", MAIN), br1);
    e.flush(&mut a);
    let mut f = e.open("f");
    let mut b = open_clone(&e, &a, "b");
    let mut c = open_clone(&e, &a, "c");
    freeze(&a);
    poll_until_held(&e, &mut b, 80);
    assert_eq!(held_epoch(&b), Some(2));
    e.advance(10);
    e.poll(&mut b);
    e.poll(&mut c);

    a.set_test_lease(1, true);
    let had: BTreeSet<PathBuf> = all_segments(&e.dir).into_iter().collect();
    assert_eq!(branch(&mut a, "xb", "x-two", MAIN), br2);
    on(&mut a, "x2", &br2, vec![insert(0, &a1)]);
    e.flush(&mut a);
    let late_a = new_files(&e.dir, &had);
    drop(a);
    e.poll(&mut f);
    assert_eq!(f.head(&br2), 3, "F applied A's br2");
    for p in &late_a {
        fin_store::scan::hide_for_test(p);
    }
    on(&mut b, "y1", &br1, vec![insert(3, &a1)]);
    assert_eq!(branch(&mut b, "yb", "y-two", &br1), br2);
    on(&mut b, "y2", &br2, vec![insert(4, &a1)]);
    for p in &late_a {
        fin_store::scan::unhide_for_test(p);
    }
    freeze(&b);
    poll_until_held(&e, &mut c, 80);
    assert_eq!(held_epoch(&c), Some(3));
    e.advance(10);
    e.poll(&mut c);
    b.set_test_lease(2, true);
    let had: BTreeSet<PathBuf> = all_segments(&e.dir).into_iter().collect();
    e.flush(&mut b);
    let late_b = new_files(&e.dir, &had);
    drop(b);
    e.poll(&mut f);
    assert_eq!(
        f.branches(true).unwrap()[2].name,
        "y-two",
        "B's br2 won on F"
    );
    assert_eq!(
        reasons(&f),
        [
            ("x2".to_string(), "ID_COLLISION".to_string()),
            ("xb".to_string(), "ID_COLLISION".to_string())
        ]
    );
    let held = f.generation_token(&br2);
    for p in &late_b {
        fin_store::scan::hide_for_test(p);
    }
    on(&mut c, "c1", &br1, vec![insert(9, &a1)]);
    e.flush(&mut c);
    for p in &late_b {
        fin_store::scan::unhide_for_test(p);
    }
    e.poll(&mut c);
    e.poll(&mut f);
    let g = e.open("g");
    for s in [&c, &f] {
        assert_eq!(states(s), states(&g));
        assert_eq!(names(s), names(&g));
        assert_eq!(aside(s), aside(&g));
        assert_eq!(links(s), links(&g));
    }
    assert_eq!(f.head("x-two"), 3, "A's br2 holds the id again, with x2");
    assert!(
        !reasons(&f).iter().any(|r| r.1 == "ID_COLLISION"),
        "{:?}",
        reasons(&f)
    );
    // The id's old rewinds were B's branch's: reported as an earlier branch's, never as
    // rewinds of A's; its generation moved on, so a caller holding B's is refused
    // (`HISTORY_REWOUND`, from rev 0).
    let about: Vec<String> = f
        .status()
        .warnings
        .into_iter()
        .map(|w| w.message)
        .filter(|m| m.contains(&format!("\"{br2}\"")))
        .collect();
    assert!(!about.is_empty(), "the cascade of B's br2 is reported");
    assert!(
        about
            .iter()
            .all(|m| m.starts_with(&format!("an earlier branch \"{br2}\""))),
        "{about:?}"
    );
    assert!(f.generation_token(&br2).n > held.n);
    assert_verifies(&f);
    assert_verifies(&c);
    assert_verifies(&g);
    drop(g);
    rebuild_matches(&e, &mut f);
    all_orders_converge(&e, 6, 3);
}

/// Review of 008c6ba (rv_x4): as above (B's `br2` forks at its `y1` on `br1`), with a
/// grandchild on A's `br2`. When A's `br2`
/// holds the id again, its child comes back with it; the follower, the holder, a fresh
/// server and a rebuild agree and verify.
#[test]
fn restored_branch_brings_back_its_child() {
    let e = env();
    let mut a = e.create("a");
    let [a1, br1, br2, br3] = ["a1", "br1", "br2", "br3"].map(|i| tg(&a, i));
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    assert_eq!(branch(&mut a, "xs", "side", MAIN), br1);
    e.flush(&mut a);
    let mut f = e.open("f");
    let mut b = open_clone(&e, &a, "b");
    let mut c = open_clone(&e, &a, "c");
    freeze(&a);
    poll_until_held(&e, &mut b, 80);
    e.advance(10);
    e.poll(&mut b);
    e.poll(&mut c);
    a.set_test_lease(1, true);
    let had: BTreeSet<PathBuf> = all_segments(&e.dir).into_iter().collect();
    assert_eq!(branch(&mut a, "xb", "x-two", MAIN), br2);
    on(&mut a, "x2", &br2, vec![insert(0, &a1)]);
    assert_eq!(branch(&mut a, "xg", "x-grand", &br2), br3);
    on(&mut a, "g3", &br3, vec![insert(2, &a1)]);
    e.flush(&mut a);
    let late_a = new_files(&e.dir, &had);
    drop(a);
    e.poll(&mut f);
    assert_eq!(f.head(&br3), 5);
    for p in &late_a {
        fin_store::scan::hide_for_test(p);
    }
    on(&mut b, "y1", &br1, vec![insert(3, &a1)]);
    assert_eq!(branch(&mut b, "yb", "y-two", &br1), br2);
    on(&mut b, "y2", &br2, vec![insert(4, &a1)]);
    for p in &late_a {
        fin_store::scan::unhide_for_test(p);
    }
    freeze(&b);
    poll_until_held(&e, &mut c, 80);
    e.advance(10);
    e.poll(&mut c);
    b.set_test_lease(2, true);
    let had: BTreeSet<PathBuf> = all_segments(&e.dir).into_iter().collect();
    e.flush(&mut b);
    let late_b = new_files(&e.dir, &had);
    drop(b);
    e.poll(&mut f);
    assert_eq!(
        names(&f).len(),
        3,
        "B's br2 holds the id, A's br3 went with A's br2"
    );
    // The id-collision trigger of the orphan rule (spec 4 §4.9.2): A's br2 lost its id, so its
    // child br3, forked on it, is an orphan.
    let r = |id: &str, why: &str| (id.to_string(), why.to_string());
    assert_eq!(
        reasons(&f),
        [
            r("g3", "ORPHANED"),
            r("x2", "ID_COLLISION"),
            r("xb", "ID_COLLISION"),
            r("xg", "ORPHANED")
        ]
    );
    for p in &late_b {
        fin_store::scan::hide_for_test(p);
    }
    on(&mut c, "c1", &br1, vec![insert(9, &a1)]);
    e.flush(&mut c);
    for p in &late_b {
        fin_store::scan::unhide_for_test(p);
    }
    e.poll(&mut c);
    e.poll(&mut f);
    let g = e.open("g");
    for s in [&c, &f] {
        assert_eq!(states(s), states(&g));
        assert_eq!(names(s), names(&g));
        assert_eq!(aside(s), aside(&g));
        assert_eq!(links(s), links(&g));
        assert_eq!(ignored_warning(s), ignored_warning(&g));
        assert_verifies(s);
    }
    assert_eq!(
        names(&f)[3],
        (br3.clone(), "x-grand".into(), Some(br2.clone()))
    );
    assert_eq!(f.head(&br3), 5, "with g3");
    drop(g);
    rebuild_matches(&e, &mut f);
}

// ---- test lease ------------------------------------------------------------------------

struct T {
    _tmp: TempDir,
    root: PathBuf,
    dir: PathBuf,
}

fn tenv() -> T {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().to_path_buf();
    T {
        dir: root.join("My Project"),
        root,
        _tmp: tmp,
    }
}

fn tcreate(t: &T) -> Store {
    Store::create(
        &t.root.join("server-a"),
        &t.dir,
        "Demo",
        Rational::from_int(30),
        None,
    )
    .unwrap()
}

/// Another server whose DB is a copy of `a`'s at rev 0, on the test lease at epoch 0.
fn server(t: &T, a: &Store, name: &str) -> Store {
    let data = t.root.join(format!("server-{name}"));
    let to = db_path(&data, a.project_id());
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    db(a)
        .execute("VACUUM INTO ?1", [to.to_string_lossy()])
        .unwrap();
    let mut s = Store::open(&data, &t.dir).unwrap();
    s.set_test_lease(0, true);
    s
}

/// [`server`] as a clone of server `of` (module docs).
fn twin(t: &T, a: &Store, name: &str, of: &str) -> Store {
    let data = t.root.join(format!("server-{name}"));
    fs::create_dir_all(&data).unwrap();
    let id = t.root.join(format!("server-{of}")).join("server-id");
    fs::copy(&id, data.join("server-id")).unwrap();
    let s = server(t, a, name);
    assert_eq!(s.server_id(), fs::read_to_string(&id).unwrap().trim());
    s
}

fn export(s: &mut Store) -> u32 {
    let at = Instant::now();
    s.tick_report(at).unwrap();
    let r = s.tick_report(at + Duration::from_secs(3)).unwrap().export;
    assert_eq!(r.error, None);
    r.segments_written
}

fn row_hash(s: &Store, tx_id: &str) -> String {
    db(s)
        .query_row("SELECT tx_hash FROM txs WHERE tx_id = ?1", [tx_id], |r| {
            r.get(0)
        })
        .unwrap()
}

/// Review E2 (B2): Y makes `br1` and edits it at epoch 2, re-acquires at 3 before exporting
/// and commits on `main`, so its `branch` record is exported in a segment labelled 3. X's
/// `br1` (epoch 1) lands too, in the same directory, and loses the id (`ID_COLLISION`, by
/// its record's epoch, not the segment's label). Followers follow Y's br1 by the record its segments name, not
/// by epoch labels; a compaction pack of Y's br1 names the same record.
#[test]
fn reacquired_holder_keeps_its_branch_on_followers() {
    let t = tenv();
    let a = tcreate(&t);
    let mut x = server(&t, &a, "x");
    let [a1, br1] = ["a1", "br1"].map(|i| tg(&x, i));
    let mut y = twin(&t, &a, "y", "x");
    let mut f = server(&t, &a, "f");
    x.set_test_lease(1, true);
    on(&mut x, "r1", MAIN, vec![asset("/m/a.mov")]);
    export(&mut x);
    y.import().unwrap();
    y.set_test_lease(2, true);
    assert_eq!(branch(&mut y, "yb", "y-side", MAIN), br1);
    on(&mut y, "y2", "y-side", vec![insert(0, &a1)]);
    assert_eq!(branch(&mut x, "xb", "x-side", MAIN), br1);
    on(&mut x, "x2", "x-side", vec![insert(5, &a1)]);
    export(&mut x);
    y.set_test_lease(3, true);
    on(&mut y, "y3", MAIN, vec![insert(7, &a1)]);
    y.import().unwrap();
    assert_eq!(export(&mut y), 2);
    let r = f.import().unwrap();
    assert!(r.unknown_branches.is_empty() && r.waiting.is_empty() && r.pending.is_empty());
    assert_eq!(states(&f), states(&y));
    assert_eq!(
        reasons(&f),
        [
            ("x2".to_string(), "ID_COLLISION".to_string()),
            ("xb".to_string(), "ID_COLLISION".to_string())
        ]
    );
    on(&mut y, "y4", "y-side", vec![insert(9, &a1)]);
    export(&mut y);
    f.import().unwrap();
    assert_eq!(states(&f), states(&y));

    // Compaction packs Y's br1 (relabelled at its highest epoch): the pack names yb.
    y.set_compaction_grace_for_test(Duration::from_secs(1));
    let yb = row_hash(&y, "yb");
    let br1 = t.dir.join(".finisher").join("segments").join(&br1);
    let packs = |dir: &Path| -> Vec<fin_store::segment::Segment> {
        fs::read_dir(dir)
            .unwrap()
            .flatten()
            .filter_map(|e| fin_store::segment::decode(&fs::read(e.path()).ok()?).ok())
            .filter(|s| s.header.pack)
            .collect()
    };
    for _ in 0..3 {
        if !packs(&br1).is_empty() {
            break;
        }
        y.compact(true).unwrap();
    }
    let p = packs(&br1);
    assert_eq!(p.len(), 1, "a pack of Y's br1");
    assert_eq!(p[0].header.branch_record.as_deref(), Some(yb.as_str()));
    assert_eq!(p[0].header.epoch, 3);
    let mut g = server(&t, &a, "g");
    g.import().unwrap();
    assert_eq!(states(&g), states(&y));
    assert_eq!(aside(&g), aside(&f));
}

/// Plan 4B Task 11: compaction packs only the segments naming the branch's `branch` record,
/// so a branch's first record is never packed with another branch's records. `segments/br1`
/// holds X's three segments (its `br1`, first record of its own log, lost the id:
/// `ID_COLLISION`) and Y's three; Y's are packed and deleted after the grace period, X's are
/// never packed or deleted, and followers read the same before and after.
#[test]
fn compaction_never_packs_across_branch_records() {
    let t = tenv();
    let a = tcreate(&t);
    let mut x = server(&t, &a, "x");
    let [a1, br1] = ["a1", "br1"].map(|i| tg(&x, i));
    let mut y = twin(&t, &a, "y", "x");
    let mut f = server(&t, &a, "f");
    x.set_test_lease(1, true);
    on(&mut x, "r1", MAIN, vec![asset("/m/a.mov")]);
    export(&mut x);
    y.import().unwrap();
    assert_eq!(branch(&mut x, "xb", "x-side", MAIN), br1);
    export(&mut x);
    for i in 0..2 {
        on(&mut x, &format!("x{i}"), &br1, vec![insert(i, &a1)]);
        export(&mut x);
    }
    y.set_test_lease(2, true);
    assert_eq!(branch(&mut y, "yb", "y-side", MAIN), br1);
    export(&mut y);
    for i in 0..2 {
        on(&mut y, &format!("y{i}"), &br1, vec![insert(5 + i, &a1)]);
        export(&mut y);
    }
    y.import().unwrap();
    f.import().unwrap();
    assert_eq!(states(&f), states(&y));
    let br1 = t.dir.join(".finisher").join("segments").join(&br1);
    let named = |rec: &str| -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = fs::read_dir(&br1)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                fin_store::segment::decode(&fs::read(p).unwrap())
                    .unwrap()
                    .header
                    .branch_record
                    .as_deref()
                    == Some(rec)
            })
            .collect();
        v.sort();
        v
    };
    let xb = aside(&y)
        .into_iter()
        .find(|h| named(h).len() == 3)
        .expect("X's br1 record is set aside, its three segments name it");
    let yb = row_hash(&y, "yb");
    let theirs = named(&xb);
    assert_eq!(named(&yb).len(), 3);

    y.set_compaction_grace_for_test(Duration::from_secs(1));
    let r = y.compact(true).unwrap();
    assert!(r.packs_written >= 1, "{r:?}");
    for _ in 0..4 {
        if named(&yb).len() == 1 {
            break;
        }
        std::thread::sleep(Duration::from_millis(1100));
        y.compact(true).unwrap();
    }
    let ours = named(&yb);
    assert_eq!(ours.len(), 1, "Y's three segments became one pack");
    assert!(
        fin_store::segment::decode(&fs::read(&ours[0]).unwrap())
            .unwrap()
            .header
            .pack
    );
    assert_eq!(named(&xb), theirs, "X's segments are left alone");
    f.import().unwrap();
    let mut g = server(&t, &a, "g");
    g.import().unwrap();
    for s in [&f, &g] {
        assert_eq!(states(s), states(&y));
        assert_eq!(aside(s), aside(&y));
        assert_verifies(s);
    }
    assert_verifies(&y);
}

/// Review E1 on the test lease: X's `br2` on `br1` lands first and alone on F2; Y's `br2` on
/// `main` (epoch 2) wins on every follower, X's `branch` record is set aside
/// (`ID_COLLISION`), and `main` keeps following.
#[test]
fn same_id_on_different_parents_test_lease() {
    let t = tenv();
    let a = tcreate(&t);
    let mut x = server(&t, &a, "x");
    let [a1, br1, br2] = ["a1", "br1", "br2"].map(|i| tg(&x, i));
    let mut y = twin(&t, &a, "y", "x");
    let mut f1 = server(&t, &a, "f1");
    let mut f2 = server(&t, &a, "f2");
    x.set_test_lease(1, true);
    on(&mut x, "r1", MAIN, vec![asset("/m/a.mov")]);
    assert_eq!(branch(&mut x, "xb1", "side", MAIN), br1);
    export(&mut x);
    for s in [&mut y, &mut f1, &mut f2] {
        s.import().unwrap();
    }
    y.set_test_lease(2, true);
    assert_eq!(branch(&mut x, "xb2", "x-deep", &br1), br2);
    assert_eq!(branch(&mut y, "yb2", "y-two", MAIN), br2);
    export(&mut x);
    f2.import().unwrap();
    assert_eq!(f2.branches(true).unwrap()[2].name, "x-deep");
    y.import().unwrap();
    export(&mut y);
    on(&mut y, "y3", MAIN, vec![insert(0, &a1)]);
    export(&mut y);
    let r = f2.import().unwrap();
    assert_eq!(r.error, None);
    f1.import().unwrap();
    for s in [&f1, &f2] {
        assert_eq!(states(s), states(&y));
        assert_eq!(names(s), names(&y));
        assert_eq!(
            reasons(s),
            [("xb2".to_string(), "ID_COLLISION".to_string())]
        );
        assert!(ignored(s).is_empty());
        assert_eq!(s.read_only(), None);
        assert!(!warns(s, "BRANCH_RECORDS_IGNORED"));
    }
    assert_eq!(f2.head(MAIN), 2, "main keeps following");
}

/// Review (b): a rebuild seeds from a folder snapshot instead of replaying everything. Seeds
/// stop below a chain's first `branch` record; since `main`'s branches' records are on their
/// own logs (spec 4 §4.9.2), `main` holds none and seeds from its highest snapshot, past the
/// fork point; the child seeds from none (its first record is its own) and still matches.
#[test]
fn rebuild_seeds_main_past_a_fork_point() {
    let t = tenv();
    let a = tcreate(&t);
    let mut x = server(&t, &a, "x");
    let [a1] = ["a1"].map(|i| tg(&x, i));
    let mut f = server(&t, &a, "f");
    x.set_test_lease(1, true);
    x.set_compaction_grace_for_test(Duration::from_secs(1));
    let snaps = |t: &T| -> Vec<String> {
        let dir = t.dir.join(".finisher").join("snapshots").join(MAIN);
        let mut v: Vec<String> = fs::read_dir(dir)
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        v.sort();
        v
    };
    on(&mut x, "r1", MAIN, vec![asset("/m/a.mov")]);
    export(&mut x);
    on(&mut x, "r2", MAIN, vec![insert(0, &a1)]);
    export(&mut x);
    x.compact(true).unwrap();
    assert_eq!(snaps(&t).len(), 1, "a snapshot at seq 2");
    branch(&mut x, "xb", "side", MAIN);
    export(&mut x);
    for i in 3..=4 {
        on(&mut x, &format!("r{i}"), MAIN, vec![insert(i, &a1)]);
        export(&mut x);
    }
    // The first compaction's grace period passes, then the next plans seqs 3–4.
    for _ in 0..4 {
        if snaps(&t).len() == 2 {
            break;
        }
        std::thread::sleep(Duration::from_millis(1100));
        x.compact(true).unwrap();
    }
    assert_eq!(snaps(&t).len(), 2, "and one at seq 4, above the fork point");
    f.import().unwrap();
    assert_eq!(states(&f), states(&x));
    let rep = f.rebuild().unwrap();
    assert_eq!(rep.seeded_from_snapshot, Some(4));
    assert_eq!(states(&f), states(&x));
    assert_eq!(names(&f), names(&x));
}

/// Opens a server on `dir` that holds no database yet (a rebuild of what `dir` holds), on
/// the test lease at epoch 0.
fn fresh_at(t: &T, name: &str, dir: &Path) -> Store {
    let mut s = Store::open(&t.root.join(format!("server-{name}")), dir).unwrap();
    s.set_test_lease(0, true);
    s
}

/// Test-lease version of [`all_orders_converge`]: the segments after `main`'s first reach a
/// fresh follower in every order (a fixed sample of 60 beyond 5 files), one import per
/// arrival; each ends as `g`, which imported everything at once (states, quarantine set,
/// index, links, the `BRANCH_RECORDS_IGNORED` text), and verifies.
fn t_all_orders(t: &T, g: &Store) {
    let root = t.dir.join(".finisher").join("segments");
    let files: Vec<PathBuf> = all_segments(&t.dir)
        .into_iter()
        .map(|p| p.strip_prefix(&root).unwrap().to_path_buf())
        .collect();
    let first = files
        .iter()
        .find(|p| {
            p.starts_with(MAIN)
                && fin_store::segment::decode(&fs::read(root.join(p)).unwrap())
                    .unwrap()
                    .header
                    .first_seq
                    == 1
        })
        .unwrap()
        .clone();
    let rest: Vec<&PathBuf> = files.iter().filter(|p| **p != first).collect();
    let want = |s: &Store| (states(s), aside(s), names(s), links(s), ignored_warning(s));
    let target = want(g);
    let n = rest.len();
    let mut orders: Vec<Vec<usize>> = vec![vec![]];
    for _ in 0..n {
        orders = orders
            .into_iter()
            .flat_map(|o| {
                (0..n)
                    .filter(|i| !o.contains(i))
                    .map(|i| [o.clone(), vec![i]].concat())
                    .collect::<Vec<_>>()
            })
            .collect();
    }
    if orders.len() > 60 {
        // A fixed sample: every k-th order, first and last included.
        let k = orders.len() / 59;
        let last = orders.last().cloned().unwrap();
        orders = orders.into_iter().step_by(k).take(59).collect();
        orders.push(last);
    }
    for (k, order) in orders.iter().enumerate() {
        let dir = t.root.join(format!("order-{k}")).join("My Project");
        copy_dir(&t.dir, &dir);
        for p in all_segments(&dir) {
            fs::remove_file(p).unwrap();
        }
        let put = |rel: &Path| {
            let to = dir.join(".finisher").join("segments").join(rel);
            fs::create_dir_all(to.parent().unwrap()).unwrap();
            fs::copy(root.join(rel), to).unwrap();
        };
        put(&first);
        let mut x = fresh_at(t, &format!("x{k}"), &dir);
        for &i in order {
            put(rest[i]);
            x.import().unwrap();
        }
        let seen: Vec<&PathBuf> = order.iter().map(|&i| rest[i]).collect();
        assert_eq!(want(&x), target, "order {seen:?}");
        assert!(x.status().unknown_branches.is_empty(), "{seen:?}");
        assert_verifies(&x);
    }
}

/// Test-lease version of [`rebuild_matches`].
fn t_rebuild_matches(t: &T, f: &mut Store, g: &Store) {
    let want = |s: &Store| (states(s), names(s), links(s), aside(s), ignored_warning(s));
    let before = want(f);
    assert_eq!(before, want(g));
    let rep = f.rebuild().unwrap();
    assert_eq!(rep.import_error, None);
    assert!(rep.verify.ok, "{:#?}", rep.verify);
    f.import().unwrap();
    assert_eq!(want(f), before);
    assert_verifies(f);
    let _ = t;
}

/// Review of b6fdab8 (rv_x3): three `branch` records for `br3` on three parents (epochs 1,
/// 2, 3: X's on `main`, Y's on `br1`, Z's on `br2`), all first records of `segments/br3`.
/// F sees Z's (the holder) first, then X's, then Y's; Z's holds the id and every record of
/// the two that lost (their `branch` records and edits) is `ID_COLLISION`, whatever it lost
/// to first, on F, on a server that saw everything at once, after a rebuild and in every
/// order. (Losers are no longer inert rows on a parent, so there is no mark naming the
/// holder any more.)
#[test]
fn three_way_collision_sets_aside_both_losers() {
    let t = tenv();
    let a = tcreate(&t);
    let mut x = server(&t, &a, "x");
    let [a1, br1, br2, br3] = ["a1", "br1", "br2", "br3"].map(|i| tg(&x, i));
    let mut y = twin(&t, &a, "y", "x");
    let mut z = twin(&t, &a, "z", "x");
    let mut f = server(&t, &a, "f");
    x.set_test_lease(1, true);
    on(&mut x, "r1", MAIN, vec![asset("/m/a.mov")]);
    assert_eq!(branch(&mut x, "b1", "one", MAIN), br1);
    assert_eq!(branch(&mut x, "b2", "two", MAIN), br2);
    export(&mut x);
    for s in [&mut y, &mut z, &mut f] {
        s.import().unwrap();
    }
    y.set_test_lease(2, true);
    z.set_test_lease(3, true);
    let had: BTreeSet<PathBuf> = all_segments(&t.dir).into_iter().collect();
    assert_eq!(branch(&mut z, "zb", "zed", &br2), br3);
    on(&mut z, "z4", &br3, vec![insert(1, &a1)]);
    export(&mut z);
    let z_files = new_files(&t.dir, &had);
    f.import().unwrap();
    assert_eq!(branch(&mut x, "xb", "ex", MAIN), br3);
    on(&mut x, "x4", &br3, vec![insert(2, &a1)]);
    // X exports before it sees Z's `br3`, deliberately (as Y below): a tick that polls first
    // would let Z's record (epoch 3) take X's unexported br3 out as `DIVERGED_TAIL`. Without
    // the hiding this rested on the tick cadence (`tick/phased.rs` `poll_due`: X's second
    // export fell inside the poll interval, so it never imported first).
    for p in &z_files {
        fin_store::scan::hide_for_test(p);
    }
    assert_eq!(export(&mut x), 1);
    for p in &z_files {
        fin_store::scan::unhide_for_test(p);
    }
    f.import().unwrap();
    assert_eq!(branch(&mut y, "yb", "why", &br1), br3);
    on(&mut y, "y4", &br3, vec![insert(3, &a1)]);
    // Y exports before it sees Z's and X's `br3`: a holder imports before it exports, and
    // Z's record (epoch 3) would take Y's unexported br3 out (`DIVERGED_TAIL`) first.
    let others = new_files(&t.dir, &had);
    for p in &others {
        fin_store::scan::hide_for_test(p);
    }
    assert_eq!(export(&mut y), 1);
    for p in &others {
        fin_store::scan::unhide_for_test(p);
    }
    f.import().unwrap();
    let mut g = server(&t, &a, "g");
    g.import().unwrap();
    for s in [&f, &g] {
        assert_eq!(states(s), states(&g));
        assert_eq!(names(s)[3], (br3.clone(), "zed".into(), Some(br2.clone())));
        assert_eq!(s.head(&br3), 4, "Z's br3 with z4");
        let collided =
            ["x4", "xb", "y4", "yb"].map(|id| (id.to_string(), "ID_COLLISION".to_string()));
        assert_eq!(reasons(s), collided);
        assert!(ignored(s).is_empty());
        assert_verifies(s);
    }
    assert_eq!(links(&f), links(&g));
    t_rebuild_matches(&t, &mut f, &g);
    t_all_orders(&t, &g);
}

/// Review of b6fdab8 (rv_x5): X's `br2` (on `main`) loses to Y's (on `br1`, epoch 2), then
/// X renames and archives its `br2` (a `branchSet` on that branch's own log). The two
/// `branch` records for one id are held by (epoch desc, txHash asc): X's is the loser, and
/// its whole log, the `branchSet` included, is `ID_COLLISION` (no longer an inert row on
/// `main`); Y's br2 keeps its name on every follower, in every order, and after a rebuild.
#[test]
fn branch_set_after_a_lost_collision_is_inert() {
    let t = tenv();
    let a = tcreate(&t);
    let mut x = server(&t, &a, "x");
    let [br1, br2] = ["br1", "br2"].map(|i| tg(&x, i));
    let mut y = twin(&t, &a, "y", "x");
    let mut f = server(&t, &a, "f");
    x.set_test_lease(1, true);
    on(&mut x, "r1", MAIN, vec![asset("/m/a.mov")]);
    assert_eq!(branch(&mut x, "b1", "one", MAIN), br1);
    export(&mut x);
    for s in [&mut y, &mut f] {
        s.import().unwrap();
    }
    y.set_test_lease(2, true);
    assert_eq!(branch(&mut y, "yb", "why", &br1), br2);
    export(&mut y);
    f.import().unwrap();
    assert_eq!(branch(&mut x, "xb", "ex", MAIN), br2);
    x.set_branch(fin_store::BranchSet {
        tx_id: "xs".into(),
        author: "test".into(),
        branch: br2.clone(),
        name: Some("ex-renamed".into()),
        archived: Some(true),
        dry_run: false,
        args_hash: None,
        expect_head: None,
    })
    .unwrap();
    export(&mut x);
    f.import().unwrap();
    let mut g = server(&t, &a, "g");
    g.import().unwrap();
    for s in [&f, &g] {
        assert_eq!(names(s)[2], (br2.clone(), "why".into(), Some(br1.clone())));
        assert_eq!(
            reasons(s),
            [
                ("xb".to_string(), "ID_COLLISION".to_string()),
                ("xs".to_string(), "ID_COLLISION".to_string())
            ]
        );
        assert!(ignored(s).is_empty(), "{:?}", links(s));
        assert!(!warns(s, "BRANCH_RECORDS_IGNORED"));
        assert_verifies(s);
    }
    assert_eq!(links(&f), links(&g));
    t_rebuild_matches(&t, &mut f, &g);
    t_all_orders(&t, &g);
}
