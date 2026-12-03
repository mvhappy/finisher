//! The orphan rule (U2 stage 2, spec 4 §4.9.2; it replaces plan 4B's cascade): a child whose
//! fork point (its parent's record at `forkSeq`) is set aside is orphaned. Every exported record
//! of it is quarantined `ORPHANED` (detail `fork <hash12> at seq N set aside`), its unexported
//! ones `DIVERGED_TAIL`, its descendants follow, parents first; on the holder and on every
//! follower, in any arrival order, including one that never applied the child. Its generation
//! moves once, from `forkSeq + 1`. A child whose fork point survives is untouched. The derived
//! tables follow the log (`record_links`, the branch index).
//!
//! Setup as `tests/integration_rewind.rs`: A (epoch 1) writes, pauses, B takes over (epoch 2);
//! A's late files reach the follower F before B's.

use crate::integration_support;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use fin_core::{CommittedTx, CoreError, Op, SCHEMA_VERSION, Tx};
use fin_store::{BranchCreate, BranchSet, MAIN, ReadOnlyReason, Store, StoreEvent};
use integration_support::*;
use rusqlite::Connection;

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

fn tx(id: &str, branch: &str, base_rev: u64, ops: Vec<Op>) -> Tx {
    Tx {
        tx_id: id.into(),
        author: "test".into(),
        branch: branch.into(),
        base_rev,
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops,
    }
}

fn on(s: &mut Store, id: &str, branch: &str, ops: Vec<Op>) -> CommittedTx {
    write_retrying(s, |s| {
        let base = s.head(branch);
        s.commit(tx(id, branch, base, ops.clone()))
            .map_err(CoreError::from)
    })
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

fn rename(s: &mut Store, tx_id: &str, b: &str, name: &str) {
    write_retrying(s, |s| {
        s.set_branch(BranchSet {
            tx_id: tx_id.into(),
            author: "test".into(),
            branch: b.into(),
            name: Some(name.into()),
            archived: None,
            dry_run: false,
            args_hash: None,
            expect_head: None,
        })
        .map_err(CoreError::from)
    });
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
    a: Store,
    b: Store,
    f: Store,
}

/// A (epoch 1) creates the project, commits `t0` (an asset) and `before`, and exports; F and
/// B follow. A pauses, B takes over (epoch 2). A's `late` writes (still epoch 1) are exported
/// and F applies them before B writes. B, whose listing does not show A's late files, writes
/// `won` and exports. Then everyone sees every file.
fn split(
    e: &Env,
    before: impl FnOnce(&mut Store),
    late: impl FnOnce(&mut Store),
    won: impl FnOnce(&mut Store),
) -> Split {
    split_with(e, false, before, late, won)
}

/// [`split`]; with `twin`, B is a clone of A: A's `server-id` copied into B's server data
/// before B first opens (without `server-id.origin`, so it is kept), so B adopts A's claim and
/// mints A's tagged ids (spec 4 §4.9.1, cloned server ids).
fn split_with(
    e: &Env,
    twin: bool,
    before: impl FnOnce(&mut Store),
    late: impl FnOnce(&mut Store),
    won: impl FnOnce(&mut Store),
) -> Split {
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    before(&mut a);
    e.flush(&mut a);
    let mut f = e.open("f");
    if twin {
        fs::create_dir_all(e.data("b")).unwrap();
        fs::copy(e.data("a").join("server-id"), e.data("b").join("server-id")).unwrap();
    }
    let mut b = e.open("b");
    assert_eq!(twin, b.server_id() == a.server_id());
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
    Split { a, b, f }
}

fn rewound(events: &[StoreEvent]) -> Vec<(String, u64, u32, bool, u64)> {
    events
        .iter()
        .filter_map(|ev| match ev {
            StoreEvent::Rewound {
                branch,
                from_rev,
                quarantined,
                own,
                generation,
            } => Some((branch.clone(), *from_rev, *quarantined, *own, *generation)),
            _ => None,
        })
        .collect()
}

fn applied(events: &[StoreEvent]) -> Vec<String> {
    events
        .iter()
        .filter_map(|ev| match ev {
            StoreEvent::Applied(c) => Some(c.tx.tx_id.clone()),
            _ => None,
        })
        .collect()
}

fn db(s: &Store) -> Connection {
    Connection::open(s.db_path()).unwrap()
}

/// `(txId, branch, reason, origin)` of the current quarantine rows, sorted.
fn quarantine(s: &Store) -> Vec<(String, String, String, String)> {
    let c = db(s);
    let mut stmt = c
        .prepare("SELECT record_bytes, branch, reason, origin FROM quarantine WHERE current = 1")
        .unwrap();
    let mut out: Vec<_> = stmt
        .query_map([], |r| {
            let bytes: Vec<u8> = r.get(0)?;
            let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            Ok((
                v["txId"].as_str().unwrap().to_string(),
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
            ))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    out.sort();
    out
}

/// The `txHash`es set aside now.
fn aside(s: &Store) -> BTreeSet<String> {
    s.quarantined_for_test().into_iter().map(|q| q.0).collect()
}

/// `(txId, branch, seq, kind)` of every `record_links` row.
fn links(s: &Store) -> Vec<(String, String, i64, String)> {
    let c = db(s);
    let mut stmt = c
        .prepare("SELECT tx_id, branch, seq, kind FROM record_links ORDER BY branch, seq")
        .unwrap();
    stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

/// `(id, name)` of every branch in the index.
fn names(s: &Store) -> Vec<(String, String)> {
    s.branches(true)
        .unwrap()
        .into_iter()
        .map(|b| (b.id, b.name))
        .collect()
}

/// Rows of `branch` in `txs`, `snapshots` and `segments`.
fn rows_of(s: &Store, branch: &str) -> (i64, i64, i64) {
    let c = db(s);
    let n = |t: &str| -> i64 {
        c.query_row(
            &format!("SELECT COUNT(*) FROM {t} WHERE branch = ?1"),
            [branch],
            |r| r.get(0),
        )
        .unwrap()
    };
    (n("txs"), n("snapshots"), n("segments"))
}

/// The current quarantine rows of every branch but `main`, as [`quarantine`] gives them.
fn off_main(s: &Store) -> Vec<(String, String, String, String)> {
    quarantine(s).into_iter().filter(|q| q.1 != MAIN).collect()
}

/// The `detail` of the quarantine row of `tx_id`.
fn detail(s: &Store, tx_id: &str) -> String {
    let c = db(s);
    let mut stmt = c
        .prepare("SELECT record_bytes, detail FROM quarantine")
        .unwrap();
    let rows: Vec<(Vec<u8>, String)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    rows.into_iter()
        .find(|(b, _)| {
            let v: serde_json::Value = serde_json::from_slice(b).unwrap();
            v["txId"] == tx_id
        })
        .map(|r| r.1)
        .unwrap_or_else(|| panic!("no quarantine row for {tx_id}"))
}

/// The `txHash` of `tx_id`, in `txs` or in quarantine.
fn hash_of(s: &Store, tx_id: &str) -> String {
    let c = db(s);
    if let Ok(h) = c.query_row("SELECT tx_hash FROM txs WHERE tx_id = ?1", [tx_id], |r| {
        r.get::<_, String>(0)
    }) {
        return h;
    }
    let mut stmt = c
        .prepare("SELECT record_bytes, tx_hash FROM quarantine")
        .unwrap();
    let rows: Vec<(Vec<u8>, String)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    rows.into_iter()
        .find(|(b, _)| serde_json::from_slice::<serde_json::Value>(b).unwrap()["txId"] == tx_id)
        .map(|r| r.1)
        .unwrap_or_else(|| panic!("no record {tx_id}"))
}

/// The project's first asset (A's `a1_<tag>`), as `s` sees it.
fn a1(s: &Store) -> String {
    let (_, p) = s.snapshot(MAIN).unwrap();
    p.assets.keys().next().unwrap().clone()
}

/// `x0` on main (seq 2), then `side` (`br1`) forked there (fork point main seq 2, its `branch`
/// record `xb` at seq 3 of its own log) with `x1` (seq 4).
fn late_child(a: &mut Store) {
    let br1 = tg(a, "br1");
    let a1 = a1(a);
    commit(a, "x0", vec![insert(0, &a1)]);
    assert_eq!(branch(a, "xb", "side", MAIN), br1);
    on(a, "x1", &br1, vec![insert(0, &a1)]);
}

fn winner(b: &mut Store) {
    let a1 = a1(b);
    commit(b, "u1", vec![insert(0, &a1)]);
}

#[test]
fn rewind_orphans_child() {
    let e = env();
    let Split { a, b, mut f } = split(&e, |_| {}, late_child, winner);
    let br1 = tg(&a, "br1");
    assert_eq!(
        (f.head(MAIN), f.head(&br1)),
        (2, 4),
        "F applied the late line"
    );
    let r = e.poll(&mut f);
    assert_eq!(
        rewound(&r.events),
        [
            (MAIN.to_string(), 2, 1, false, 1),
            (br1.clone(), 3, 2, false, 1)
        ],
        "{:?}",
        r.events
    );
    assert_eq!(applied(&r.events), ["u1"]);
    assert_ne!(f.read_only_for(MAIN), Some(ReadOnlyReason::ChainFork));
    assert_eq!(f.snapshot(MAIN).unwrap(), b.snapshot(MAIN).unwrap());
    assert_eq!(names(&f), [(MAIN.to_string(), MAIN.to_string())]);
    assert_eq!(
        rows_of(&f, &br1),
        (0, 0, 0),
        "rows, snapshots and segments rows gone"
    );
    assert_eq!(f.generation(&br1), 1);
    let q = |id: &str, b: &str, why: &str| (id.into(), b.into(), why.into(), "folder".into());
    assert_eq!(
        quarantine(&f),
        [
            q("x0", MAIN, "SUPERSEDED"),
            q("x1", &br1, "ORPHANED"),
            q("xb", &br1, "ORPHANED")
        ]
    );
    let fork = format!("fork {} at seq 2 set aside", &hash_of(&f, "x0")[7..19]);
    assert_eq!(detail(&f, "xb"), fork);
    assert_eq!(detail(&f, "x1"), fork);
    assert!(f.status().unknown_branches.is_empty());

    // G saw every file at once and never applied the child: the same state, quarantine set,
    // index, and the child's records with the same reason and detail (`main`'s `x0` is
    // `STALE_EPOCH` there: G never applied it either).
    let g = e.open("g");
    assert_eq!(g.snapshot(MAIN).unwrap(), f.snapshot(MAIN).unwrap());
    assert_eq!(aside(&g), aside(&f));
    assert_eq!(names(&g), names(&f));
    assert_eq!(links(&g), links(&f));
    assert_eq!(off_main(&g), off_main(&f));
    assert_eq!(detail(&g, "xb"), fork);
    assert_eq!(g.generation(&br1), 0, "G never applied it: nothing to move");

    // Stable: the next poll rewinds and changes nothing.
    let r = e.poll(&mut f);
    assert!(rewound(&r.events).is_empty());
    assert_eq!(quarantine(&f).len(), 3);
    assert_eq!(f.generation(&br1), 1);
}

/// The child forks at main seq 2, below the lost rows (from seq 3): it keeps its rows, its
/// late `x2` included.
#[test]
fn rewind_keeps_child_whose_fork_point_survives() {
    let e = env();
    let Split { a, mut f, .. } = split(
        &e,
        late_child,
        |a| {
            commit(a, "t1", vec![asset("/m/1.mov")]);
            let (br1, a1) = (tg(a, "br1"), a1(a));
            on(a, "x2", &br1, vec![insert(1, &a1)]);
        },
        winner,
    );
    let br1 = tg(&a, "br1");
    assert_eq!((f.head(MAIN), f.head(&br1)), (3, 5));
    let r = e.poll(&mut f);
    assert_eq!(rewound(&r.events), [(MAIN.to_string(), 3, 1, false, 1)]);
    assert_eq!(f.generation(&br1), 0);
    assert_eq!(f.head(&br1), 5, "the child keeps its rows");
    assert_eq!(names(&f).len(), 2);
    let g = e.open("g");
    assert_eq!(g.snapshot(MAIN).unwrap(), f.snapshot(MAIN).unwrap());
    assert_eq!(g.snapshot(&br1).unwrap(), f.snapshot(&br1).unwrap());
    assert_eq!(aside(&g), aside(&f));
    assert_eq!(names(&g), names(&f));
}

/// A's unexported tail on main holds the child's fork point (main seq 2).
#[test]
fn diverged_tail_with_fork_point_orphans_child() {
    let e = env();
    let Split { mut a, b, .. } = split(&e, |_| {}, |_| {}, winner);
    let (br1, br2) = (tg(&a, "br1"), tg(&a, "br2"));
    late_child(&mut a); // never exported
    a.set_test_lease(1, false);
    let r = e.poll(&mut a);
    assert_eq!(
        rewound(&r.events),
        [
            (MAIN.to_string(), 2, 1, true, 1),
            (br1.clone(), 3, 2, true, 1)
        ]
    );
    assert_eq!(applied(&r.events), ["u1"]);
    assert_eq!(a.snapshot(MAIN).unwrap(), b.snapshot(MAIN).unwrap());
    assert_eq!(names(&a), [(MAIN.to_string(), MAIN.to_string())]);
    assert_eq!(rows_of(&a, &br1), (0, 0, 0));
    let q = |id: &str, b: &str| (id.into(), b.into(), "DIVERGED_TAIL".into(), "local".into());
    assert_eq!(
        quarantine(&a),
        [q("x0", MAIN), q("x1", &br1), q("xb", &br1)]
    );
    assert!(
        links(&a).is_empty(),
        "the lost branch record's link is gone"
    );

    // A writes again later: the id the lost record used is never handed out again.
    a.set_test_lease(3, true);
    assert_eq!(branch(&mut a, "zb", "again", MAIN), br2);
}

/// `late_child`, then `deeper` (`br2`) forked on `br1` at its head (seq 4, `x1`): its
/// `branch` record `xg` at seq 5, `x2` at seq 6.
fn late_grandchild(a: &mut Store) {
    late_child(a);
    let (br1, br2, a1) = (tg(a, "br1"), tg(a, "br2"), a1(a));
    assert_eq!(branch(a, "xg", "deeper", &br1), br2);
    on(a, "x2", &br2, vec![insert(2, &a1)]);
}

#[test]
fn orphan_rule_recurses_to_grandchildren() {
    let e = env();
    let Split { a, b, mut f } = split(&e, |_| {}, late_grandchild, winner);
    let (br1, br2) = (tg(&a, "br1"), tg(&a, "br2"));
    assert_eq!(names(&f).len(), 3, "F applied the late line");
    let r = e.poll(&mut f);
    assert_eq!(
        rewound(&r.events),
        [
            (MAIN.to_string(), 2, 1, false, 1),
            (br1.clone(), 3, 2, false, 1),
            (br2.clone(), 5, 2, false, 1),
        ]
    );
    assert_eq!(f.snapshot(MAIN).unwrap(), b.snapshot(MAIN).unwrap());
    assert_eq!(names(&f).len(), 1);
    assert_eq!(rows_of(&f, &br2), (0, 0, 0));
    let ids: Vec<(String, String)> = quarantine(&f).into_iter().map(|q| (q.0, q.2)).collect();
    let o = |id: &str| (id.to_string(), "ORPHANED".to_string());
    assert_eq!(
        ids,
        [
            ("x0".to_string(), "SUPERSEDED".to_string()),
            o("x1"),
            o("x2"),
            o("xb"),
            o("xg")
        ]
    );
    let deeper = format!("fork {} at seq 4 set aside", &hash_of(&f, "x1")[7..19]);
    assert_eq!(detail(&f, "xg"), deeper);
    let g = e.open("g");
    assert_eq!(aside(&g), aside(&f));
    assert_eq!(names(&g), names(&f));
    assert_eq!(off_main(&g), off_main(&f));
}

/// Every branch's state at its head.
fn states(s: &Store) -> Vec<(String, u64, fin_core::Project)> {
    names(s)
        .into_iter()
        .map(|(id, _)| {
            let (rev, p) = s.snapshot(&id).unwrap();
            (id, rev, p)
        })
        .collect()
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
    // The common segment (seq 1 on main) is there from the start.
    let first = segments(&e.dir)[0]
        .0
        .strip_prefix(&root)
        .unwrap()
        .to_path_buf();
    let rest: Vec<&PathBuf> = files.iter().filter(|p| **p != first).collect();
    let g = e.open("g");
    let want = |s: &Store| (states(s), aside(s), names(s), links(s), off_main(s));
    let target = want(&g);
    assert_eq!(target.1.len(), n_aside);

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
    assert_eq!(orders.len(), (1..=rest.len()).product::<usize>());
    for (k, order) in orders.iter().enumerate() {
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
    }
}

/// The late loser, its child and the winner, in every order.
#[test]
fn orphan_converges_in_every_arrival_order() {
    let e = env();
    split(&e, |_| {}, late_child, winner);
    all_orders_converge(&e, 4, 3);
}

/// §3.12's arrival test extended to a parent rewind under a child and a grandchild: the late
/// `main` line, `br1`, `br2` and the winner reach a follower in every order (one that never
/// applies the child included: the winner first), and every follower ends with the same
/// quarantine set and reasons.
#[test]
fn orphan_with_grandchild_converges_in_every_arrival_order() {
    let e = env();
    split(&e, |_| {}, late_grandchild, winner);
    all_orders_converge(&e, 5, 5);
}

/// Sessions on an orphan (spec 4 §4.9.2 "Live sessions"): the child's subscribers learn of it
/// from its own `Rewound` event (finisherd ends them `HISTORY_REWOUND`), and a write on it is
/// `BRANCH_NOT_FOUND` with `details.reason: orphaned` and the `fin project recover` fix.
#[test]
fn write_on_an_orphan_is_branch_not_found_orphaned() {
    let e = env();
    let Split { a, mut f, .. } = split(&e, |_| {}, late_child, winner);
    let br1 = tg(&a, "br1");
    let r = e.poll(&mut f);
    assert!(rewound(&r.events).contains(&(br1.clone(), 3, 2, false, 1)));
    f.set_test_lease(9, true);
    let a1 = a1(&f);
    let err: CoreError = f
        .commit(tx("s1", &br1, 4, vec![insert(1, &a1)]))
        .unwrap_err()
        .into();
    assert_eq!(err.code, "BRANCH_NOT_FOUND", "{err:?}");
    assert_eq!(err.details["reason"], "orphaned");
    assert_eq!(err.details["branch"], br1.as_str());
    assert!(
        err.fix
            .as_deref()
            .unwrap_or("")
            .contains("fin project recover"),
        "{err:?}"
    );
    // An id nothing orphaned stays a plain `BRANCH_NOT_FOUND`.
    let err: CoreError = f
        .commit(tx("s2", "br99", 0, vec![insert(1, &a1)]))
        .unwrap_err()
        .into();
    assert_eq!(err.code, "BRANCH_NOT_FOUND");
    assert!(err.details.get("reason").is_none(), "{err:?}");
}

#[test]
fn record_links_follow_rewound_rows() {
    // A's late `branchSet` (a rename at seq 3 of `br1`'s own log, spec 4 §4.9.2) loses to B's
    // `branchSet` at the same seq: the link of the lost record goes, B's takes its seq, and the
    // index forgets A's rename. `br1`'s `branch` record (its seq 2) survives.
    let e = env();
    let Split { a, b, mut f } = split(
        &e,
        |a| assert_eq!(branch(a, "xb", "side", MAIN), tg(a, "br1")),
        |a| rename(a, "xs", &tg(a, "br1"), "renamed"),
        |b| {
            let br1 = names(b)[1].0.clone(); // A's `br1`, as B knows it
            rename(b, "ys", &br1, "b-renamed");
        },
    );
    let br1 = tg(&a, "br1");
    assert_eq!(names(&f)[1].1, "renamed");
    let r = e.poll(&mut f);
    assert_eq!(rewound(&r.events), [(br1.clone(), 3, 1, false, 1)]);
    assert_eq!(
        names(&f),
        [
            (MAIN.to_string(), MAIN.to_string()),
            (br1.clone(), "b-renamed".to_string())
        ]
    );
    let link = |id: &str, seq: i64, kind: &str| (id.into(), br1.clone(), seq, kind.into());
    assert_eq!(
        links(&f),
        [link("xb", 2, "branch"), link("ys", 3, "branchSet")]
    );
    assert_eq!(links(&b), links(&f));
    let g = e.open("g");
    assert_eq!(names(&g), names(&f));
    assert_eq!(links(&g), links(&f));
}

/// The orphaned child's subscribers learn of it from the child's own `Rewound` event (from
/// `forkSeq + 1`, spec 4 §4.9.2 "Generations"), and a caller holding the child's old
/// generation is refused from there even when the winner made a branch under the same id at
/// the same fork point (main seq 2, where A's lost `x0` and B's `u1` sit).
/// Since spec 4 §4.9.1 only a clone mints the same id (B is A's twin here); two devices'
/// branches never share one.
#[test]
fn subscriber_on_orphaned_branch_gets_history_rewound() {
    let e = env();
    let Split { a, b, mut f } = split_with(
        &e,
        true,
        |_| {},
        |a| {
            let (br1, a1) = (tg(a, "br1"), a1(a));
            commit(a, "x0", vec![insert(0, &a1)]);
            assert_eq!(branch(a, "xb", "a-side", MAIN), br1);
            on(a, "x1", &br1, vec![insert(0, &a1)]);
        },
        |b| {
            let (br1, a1) = (tg(b, "br1"), a1(b));
            commit(b, "u1", vec![insert(0, &a1)]);
            assert_eq!(branch(b, "yb", "b-side", MAIN), br1);
            on(b, "y1", &br1, vec![insert(4, &a1)]);
        },
    );
    let (br1, a1) = (tg(&a, "br1"), a1(&a));
    assert_eq!(br1, tg(&b, "br1"));
    let (old, ops) = f.ops_since_at(&br1, 0).unwrap();
    assert_eq!(ops.last().unwrap().tx.tx_id, "x1");
    let r = e.poll(&mut f);
    assert_eq!(
        rewound(&r.events),
        [
            (MAIN.to_string(), 2, 1, false, 1),
            (br1.clone(), 3, 2, false, 1)
        ]
    );
    assert_eq!(applied(&r.events), ["u1", "yb", "y1"]);
    assert_eq!(names(&f)[1], (br1.clone(), "b-side".to_string()));
    assert_eq!(f.snapshot(&br1).unwrap(), b.snapshot(&br1).unwrap());
    let ids: Vec<(String, String)> = quarantine(&f).into_iter().map(|q| (q.0, q.2)).collect();
    assert_eq!(
        ids,
        [
            ("x0".to_string(), "SUPERSEDED".to_string()),
            ("x1".to_string(), "ORPHANED".to_string()),
            ("xb".to_string(), "ORPHANED".to_string())
        ]
    );
    let (now, _) = f.ops_since_at(&br1, 0).unwrap();
    assert_eq!(now.n, 1);

    // A commit made against the old child (any base from its first record on) is refused.
    f.set_test_lease(9, true);
    let err: CoreError = f
        .commit_at_generation(tx("s1", &br1, 3, vec![insert(1, &a1)]), Some(&old))
        .unwrap_err()
        .into();
    assert_eq!(err.code, "HISTORY_REWOUND", "{err:?}");
    assert_eq!(err.details["rev"], 3);
    let base = f.head(&br1);
    let ok = f
        .commit_at_generation(tx("s2", &br1, base, vec![insert(1, &a1)]), Some(&now))
        .unwrap();
    assert_eq!(ok.rev, base + 1);
}

/// A holder at epoch E whose own edits at E sit on a child that a rewind would orphan has
/// lost itself (rule (b), the orphaned rows included): no rewind, `CHAIN_FORK`, nothing lost.
#[test]
fn holder_with_own_edits_on_a_lost_child_does_not_rewind() {
    let e = env();
    let Split { a, b, mut f } = split(&e, |_| {}, late_child, winner);
    let won: Vec<PathBuf> = segments(&e.dir)
        .iter()
        .filter(|s| s.1.epoch() == 2)
        .map(|s| s.0.clone())
        .collect();
    assert_eq!(won.len(), 1);
    for p in &won {
        fin_store::scan::hide_for_test(p);
    }
    drop(b);
    poll_until_held(&e, &mut f, 80);
    let epoch = held_epoch(&f).unwrap();
    assert!(epoch >= 3);
    e.advance(10);
    e.poll(&mut f);
    let (br1, a1) = (tg(&a, "br1"), a1(&f));
    on(&mut f, "f1", &br1, vec![insert(3, &a1)]);
    for p in &won {
        fin_store::scan::unhide_for_test(p);
    }
    let r = e.poll(&mut f);
    assert!(rewound(&r.events).is_empty(), "{:?}", r.events);
    assert_eq!(f.read_only_for(MAIN), Some(ReadOnlyReason::ChainFork));
    assert_eq!(f.head(&br1), 5, "nothing taken out");
    assert_eq!(f.generation(&br1), 0);
}

/// A child whose fork point lies beyond an unsettled `CHAIN_FORK` on its parent is `pending`,
/// not orphaned (spec 4 §4.9.2): on a sync folder `main`'s two lines (A's late `x0`, B's `u1`)
/// fork, so `x0` is neither applied nor set aside, and `br1`'s segment is listed as pending.
#[test]
fn child_beyond_an_unsettled_fork_is_pending() {
    let e = env();
    let Split { a, .. } = split(&e, |_| {}, late_child, winner);
    let br1 = tg(&a, "br1");
    let mut g = e.open("g");
    assert_eq!(off_main(&g).len(), 2, "orphaned on local storage");
    g.set_test_storage_kind(fin_store::storage_kind::StorageKind::Sync(
        fin_store::conflict_names::Provider::Dropbox,
    ));
    e.poll(&mut g);
    assert_eq!(g.read_only_for(MAIN), Some(ReadOnlyReason::ChainFork));
    assert!(off_main(&g).is_empty(), "{:?}", quarantine(&g));
    let child: Vec<String> = all_segments(&e.dir)
        .into_iter()
        .filter(|p| p.parent().unwrap().ends_with(&br1))
        .map(|p| {
            let name = p.file_name().unwrap().to_str().unwrap();
            fin_store::names::SegmentName::parse(name)
                .unwrap()
                .hash12()
                .to_string()
        })
        .collect();
    assert_eq!(child.len(), 1);
    let st = g.status();
    assert!(st.unknown_branches.is_empty(), "{st:?}");
    for c in &child {
        assert!(
            st.pending.iter().any(|p| p[7..].starts_with(c.as_str())),
            "{c} not pending: {:?}",
            st.pending
        );
    }
}
