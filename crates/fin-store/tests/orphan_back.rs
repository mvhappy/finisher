//! The orphan rule's other half (U2 stage 2, spec 4 §4.9.2): an orphan comes back when its
//! parent's line does (`ORPHANED` rows' `current` follows the verdicts like `SUPERSEDED`),
//! its generation moves exactly once on orphaning and once on coming back, sessions follow
//! (a stale `sourceGeneration` merge is refused, writes work again after a re-read), and a
//! `recovered-*` copy made meanwhile stays beside it. Plus the malformed-ancestor trigger.
//!
//! Setup: A (epoch 1) writes, pauses, B takes over (epoch 2); A's late line (`x0` on `main`,
//! `side` forked there) reaches F and C before B's `u1`. F sees `u1` and orphans `side`. Then
//! C, which never saw `u1`, takes over (epoch 3) and extends A's line: the highest epoch is on
//! A's side now, so F rewinds `u1` and `side` comes back.

use crate::integration_support;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use fin_core::{CommittedTx, CoreError, Op, SCHEMA_VERSION, Tx};
use fin_store::segment::{self, Header};
use fin_store::{BranchCreate, MAIN, MergeReq, Store, StoreEvent};
use fin_store::{RecoverReq, RecoverSel};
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
    let base = s.head(branch);
    s.commit(tx(id, branch, base, ops)).unwrap()
}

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

fn new_files(dir: &Path, had: &BTreeSet<PathBuf>) -> Vec<PathBuf> {
    all_segments(dir)
        .into_iter()
        .filter(|p| !had.contains(p))
        .collect()
}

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

fn rewound(events: &[StoreEvent]) -> Vec<(String, u64)> {
    events
        .iter()
        .filter_map(|ev| match ev {
            StoreEvent::Rewound {
                branch, from_rev, ..
            } => Some((branch.clone(), *from_rev)),
            _ => None,
        })
        .collect()
}

fn db(s: &Store) -> Connection {
    Connection::open(s.db_path()).unwrap()
}

/// `(txId, reason, current)` of every quarantine row, sorted.
fn quarantine(s: &Store) -> Vec<(String, String, bool)> {
    let c = db(s);
    let mut stmt = c
        .prepare("SELECT record_bytes, reason, current FROM quarantine")
        .unwrap();
    let mut out: Vec<(String, String, bool)> = stmt
        .query_map([], |r| {
            let bytes: Vec<u8> = r.get(0)?;
            let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            Ok((
                v["txId"].as_str().unwrap().to_string(),
                r.get(1)?,
                r.get(2)?,
            ))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    out.sort();
    out
}

/// `(id, name)` of every indexed branch.
fn names(s: &Store) -> Vec<(String, String)> {
    s.branches(true)
        .unwrap()
        .into_iter()
        .map(|b| (b.id, b.name))
        .collect()
}

fn states(s: &Store) -> Vec<(String, fin_core::Project)> {
    s.branches(true)
        .unwrap()
        .into_iter()
        .map(|b| {
            let (_, p) = s.snapshot(&b.id).unwrap();
            (b.id, p)
        })
        .collect()
}

fn a1(s: &Store) -> String {
    let (_, p) = s.snapshot(MAIN).unwrap();
    p.assets.keys().next().unwrap().clone()
}

/// `x0` on main (seq 2), then `side` (`br1`) forked there (its `branch` record `xb` at seq 3
/// of its own log) with `x1` (seq 4).
fn late_child(a: &mut Store) {
    let br1 = tg(a, "br1");
    let a1 = a1(a);
    commit(a, "x0", vec![insert(0, &a1)]);
    assert_eq!(branch(a, "xb", "side", MAIN), br1);
    on(a, "x1", &br1, vec![insert(0, &a1)]);
}

fn assert_verifies(s: &Store) {
    let r = s.verify();
    assert!(r.ok, "{r:#?}");
}

#[test]
fn orphan_comes_back_with_its_parents_line() {
    let e = env();
    let mut a = e.create("a");
    let br1 = tg(&a, "br1");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    e.flush(&mut a);
    let mut f = e.open("f");
    let mut b = e.open("b");
    let mut c = e.open("c");
    freeze(&a);
    poll_until_held(&e, &mut b, 80);
    assert_eq!(held_epoch(&b), Some(2));
    e.advance(10);
    e.poll(&mut b);

    // A's late line reaches F and C.
    a.set_test_lease(1, true);
    let had: BTreeSet<PathBuf> = all_segments(&e.dir).into_iter().collect();
    late_child(&mut a);
    e.flush(&mut a);
    let late_a = new_files(&e.dir, &had);
    drop(a);
    e.poll(&mut f);
    e.poll(&mut c);
    assert_eq!((f.head(&br1), c.head(&br1)), (4, 4));
    let held = f.generation_token(&br1);
    assert_eq!(held.n, 0);

    // B, which never saw it, writes `u1` at main seq 2: F orphans `side`, once.
    let had: BTreeSet<PathBuf> = all_segments(&e.dir).into_iter().collect();
    hidden(&late_a, || {
        let a1 = a1(&b);
        commit(&mut b, "u1", vec![insert(0, &a1)]);
        e.flush(&mut b);
    });
    let late_b = new_files(&e.dir, &had);
    let r = e.poll(&mut f);
    assert_eq!(
        rewound(&r.events),
        [(MAIN.to_string(), 2), (br1.clone(), 3)],
        "the generation moves once, from forkSeq + 1"
    );
    let orphaned = f.generation_token(&br1);
    assert_eq!(orphaned.n, held.n + 1);
    assert!(!names(&f).iter().any(|n| n.0 == br1));
    let q = quarantine(&f);
    assert!(q.contains(&("xb".into(), "ORPHANED".into(), true)), "{q:?}");
    assert!(q.contains(&("x1".into(), "ORPHANED".into(), true)), "{q:?}");
    assert_verifies(&f);
    let r = e.poll(&mut f);
    assert!(rewound(&r.events).is_empty(), "stable");
    assert_eq!(f.generation_token(&br1).n, orphaned.n);

    // Recovery offers the orphan's records (`ORPHANED`, recoverable) on a child of `x0`'s line.
    let groups = f.recover_groups().unwrap();
    let orphan = groups
        .iter()
        .find(|g| g.records_branch == br1)
        .expect("the orphan's group");
    assert_eq!(orphan.reasons.get("ORPHANED"), Some(&2), "{orphan:?}");
    assert!(
        orphan.recoverable && orphan.problems.is_empty(),
        "{orphan:?}"
    );
    assert!(
        orphan.fork_group.is_some(),
        "on the copy of x0's line: {groups:?}"
    );
    // A `recovered-*` copy of the orphan, made while it is orphaned: `x0`'s line, and the
    // orphan's records on a child of it.
    f.set_test_lease(2, true);
    let rep = f
        .recover(RecoverReq {
            tx_id: "rec".into(),
            author: "rec".into(),
            create: Some(RecoverSel::All),
            import_dir: None,
            dismiss: None,
            dry_run: false,
        })
        .unwrap();
    let recovered: Vec<String> = names(&f)
        .into_iter()
        .filter(|n| n.1.starts_with("recovered-"))
        .map(|n| n.0)
        .collect();
    assert_eq!(recovered.len(), 2, "{rep:?}");
    f.set_test_lease(2, false);

    // C takes over (epoch 3) without B's `u1` and extends A's line: A's line wins on F.
    hidden(&late_b, || {
        freeze(&b);
        poll_until_held(&e, &mut c, 80);
        assert_eq!(held_epoch(&c), Some(3));
        e.advance(10);
        e.poll(&mut c);
        let a1 = a1(&c);
        commit(&mut c, "c1", vec![insert(1, &a1)]);
        e.flush(&mut c);
    });
    drop(b);
    let r = e.poll(&mut f);
    let back: Vec<(String, u64)> = rewound(&r.events)
        .into_iter()
        .filter(|w| w.0 == br1)
        .collect();
    assert_eq!(back, [(br1.clone(), 3)], "the generation moves once more");
    let returned = f.generation_token(&br1);
    assert_eq!(returned.n, orphaned.n + 1);
    assert_eq!(f.head(&br1), 4, "side with x1");
    assert_eq!(f.snapshot(&br1).unwrap(), c.snapshot(&br1).unwrap());
    let q = quarantine(&f);
    assert!(
        !q.iter().any(|r| r.1 == "ORPHANED" && r.2),
        "no current ORPHANED row: {q:?}"
    );
    assert!(
        q.contains(&("u1".into(), "SUPERSEDED".into(), true)),
        "{q:?}"
    );
    // The recovered copy stays beside it: nothing merges or removes either.
    let now = names(&f);
    assert!(now.iter().any(|n| n.0 == br1 && n.1 == "side"), "{now:?}");
    for id in &recovered {
        assert!(now.iter().any(|n| &n.0 == id), "{now:?}");
    }
    assert_verifies(&f);
    let r = e.poll(&mut f);
    assert!(rewound(&r.events).is_empty(), "stable");

    // Sessions: a merge from `side` keyed on a generation from before is refused; a write
    // made against the orphaned state too; after a re-read both work.
    f.set_test_lease(3, true);
    let merge = |sg: Option<fin_store::Generation>| MergeReq {
        tx_id: "m1".into(),
        author: "test".into(),
        from: br1.clone(),
        into: MAIN.into(),
        skip_conflicting: false,
        include: None,
        source_up_to: None,
        dry_run: true,
        args_hash: None,
        source_generation: sg,
    };
    for stale in [&held, &orphaned] {
        let err: CoreError = f.merge(merge(Some(stale.clone()))).unwrap_err().into();
        assert_eq!(err.code, "HISTORY_REWOUND", "{err:?}");
    }
    f.merge(merge(Some(returned.clone()))).unwrap();
    let a1 = a1(&f);
    let err: CoreError = f
        .commit_at_generation(tx("s1", &br1, 4, vec![insert(2, &a1)]), Some(&orphaned))
        .unwrap_err()
        .into();
    assert_eq!(err.code, "HISTORY_REWOUND", "{err:?}");
    let ok = f
        .commit_at_generation(tx("s2", &br1, 4, vec![insert(2, &a1)]), Some(&returned))
        .unwrap();
    assert_eq!(ok.rev, 5);

    // A fresh follower that saw every file at once agrees, and never moved a generation.
    let g = e.open("g");
    assert_eq!(g.snapshot(MAIN).unwrap(), c.snapshot(MAIN).unwrap());
    assert_eq!(g.snapshot(&br1).unwrap(), c.snapshot(&br1).unwrap());
    assert_eq!(g.generation(&br1), 0);
    assert_verifies(&g);
    // A rebuild of F from the folder (with its recovered copies exported) gives what F has.
    f.set_test_lease(3, true);
    let t = std::time::Instant::now();
    f.tick_report(t).unwrap();
    f.tick_report(t + std::time::Duration::from_secs(3))
        .unwrap();
    let before = states(&f);
    let rep = f.rebuild().unwrap();
    assert!(rep.verify.ok, "{:#?}", rep.verify);
    assert_eq!(states(&f), before);
}

/// The malformed-ancestor trigger (spec 4 §4.9.2): `main`'s segment holding a child's fork
/// point is malformed (it names a predecessor whose last record is not its first record's
/// parent), so its record is set aside `MALFORMED` and the child is an orphan.
#[test]
fn malformed_ancestor_orphans_child() {
    let e = env();
    let mut a = e.create("a");
    a.set_test_lease(2, true);
    let br1 = tg(&a, "br1");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    e.flush(&mut a);
    let a1 = a1(&a);
    commit(&mut a, "t1", vec![insert(0, &a1)]);
    e.flush(&mut a);
    let had: BTreeSet<PathBuf> = all_segments(&e.dir).into_iter().collect();
    late_child(&mut a);
    e.flush(&mut a);
    let late: Vec<PathBuf> = new_files(&e.dir, &had);
    assert_eq!(late.len(), 2, "x0 on main, side's own segment");
    // Re-plant `main`'s segment with `x0`, naming t0's segment as its predecessor.
    let main = segments(&e.dir);
    let (x0_path, _, x0_seg) = main.last().unwrap().clone();
    let t0_seg = &main[main.len() - 3].2;
    assert!(late.contains(&x0_path));
    let header = Header {
        prev_segment_hash: Some(t0_seg.hash.clone()),
        ..x0_seg.header.clone()
    };
    let recs: Vec<&[u8]> = x0_seg.records.iter().map(Vec::as_slice).collect();
    let (bytes, hash) = segment::encode(&header, &recs);
    let name = fin_store::names::SegmentName::new(
        header.epoch,
        header.first_seq,
        header.last_seq,
        fin_store::names::hash12(&hash).unwrap(),
    )
    .unwrap();
    fs::remove_file(&x0_path).unwrap();
    fs::write(seg_dir(&e.dir).join(name.to_string()), bytes).unwrap();

    let g = e.open("g");
    let q = quarantine(&g);
    assert_eq!(
        q,
        [
            ("x0".into(), "MALFORMED".into(), true),
            ("x1".into(), "ORPHANED".into(), true),
            ("xb".into(), "ORPHANED".into(), true),
        ]
    );
    assert!(!names(&g).iter().any(|n| n.0 == br1));
    assert!(g.status().unknown_branches.is_empty());
}
