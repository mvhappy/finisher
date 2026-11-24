//! A folder snapshot that differs from the log (#577, spec §3.4, §3.8, §3.9): seeding skips a
//! seq whose snapshots disagree, compaction never builds on a seed not yet compared or found
//! to differ, and the lease holder supersedes a differing snapshot without touching it.

mod integration_support;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use fin_core::{Project, SCHEMA_VERSION, Tx};
use fin_store::names::{SnapName, hash12};
use fin_store::snapfile::{self, SnapHeader};
use fin_store::{At, BranchCreate, MAIN, Store};
use integration_support::*;
use rusqlite::Connection;

const GRACE: Duration = Duration::from_secs(5);

fn snap_dir(dir: &Path, branch: &str) -> PathBuf {
    dir.join(".finisher").join("snapshots").join(branch)
}

/// The snapshot file names of `branch`, sorted.
fn snapshots(dir: &Path, branch: &str) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(snap_dir(dir, branch))
        .map(|rd| {
            rd.filter_map(|e| e.ok()?.file_name().into_string().ok())
                .filter(|n| n.ends_with(".fsnap"))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// Writes a folder snapshot of `project` on `branch` claiming to be the state after `seq`
/// (`tx_hash`), by `writer`; its file name.
fn write_snapshot(
    dir: &Path,
    project_id: &str,
    (branch, seq, tx_hash): (&str, u64, &str),
    project: &Project,
    writer: &str,
) -> String {
    let header = SnapHeader {
        format_version: snapfile::FORMAT_VERSION,
        min_reader_version: snapfile::MIN_READER_VERSION,
        project_id: project_id.to_string(),
        branch: branch.to_string(),
        seq,
        tx_hash: tx_hash.to_string(),
        model_schema_version: project.schema_version,
        min_model_schema_version: None,
        writer_id: writer.to_string(),
        epoch: 1,
        genesis_hash: fin_store::project_file::genesis_hash(
            &fin_store::read_project_file(dir).unwrap().genesis.unwrap(),
        ),
    };
    let (bytes, hash) = snapfile::encode(&header, project);
    let name = SnapName::new(seq, hash12(&hash).unwrap())
        .unwrap()
        .to_string();
    let d = snap_dir(dir, branch);
    fs::create_dir_all(&d).unwrap();
    fs::write(d.join(&name), bytes).unwrap();
    name
}

fn tx_hash_at(db: &Path, branch: &str, seq: u64) -> String {
    Connection::open(db)
        .unwrap()
        .query_row(
            "SELECT tx_hash FROM txs WHERE branch = ?1 AND seq = ?2",
            rusqlite::params![branch, seq as i64],
            |r| r.get(0),
        )
        .unwrap()
}

/// `n` commits on `main`, alternating an asset and an insert.
fn commits(s: &mut Store, n: usize) {
    for i in 0..n {
        if i % 2 == 0 {
            commit(s, &format!("t{i}"), vec![asset(&format!("/m/{i}.mov"))]);
        } else {
            let a1 = tg(s, "a1");
            commit(s, &format!("t{i}"), vec![insert(0, &a1)]);
        }
    }
}

/// `project` renamed: a state the log never had.
fn wrong(mut project: Project) -> Project {
    project.name = "Wrong".into();
    project
}

fn set_meta(s: &Store, key: &str, value: Option<&str>) {
    let c = Connection::open(s.db_path()).unwrap();
    match value {
        Some(v) => c
            .execute(
                "INSERT INTO meta (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                rusqlite::params![key, v],
            )
            .unwrap(),
        None => c.execute("DELETE FROM meta WHERE key = ?1", [key]).unwrap(),
    };
}

fn meta(s: &Store, key: &str) -> Option<String> {
    Connection::open(s.db_path())
        .unwrap()
        .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
        .ok()
}

fn seed_differs(s: &Store) -> bool {
    s.status().warnings.iter().any(|w| w.code == "SEED_DIFFERS")
}

fn poll_until_held(e: &Env, s: &mut Store) {
    let mut waited = 0;
    while held_epoch(s).is_none() || s.read_only().is_some() {
        assert!(waited <= 120, "not writable: {:?}", s.read_only());
        e.advance(2);
        waited += 2;
        e.poll(s);
    }
}

/// `n` commits by `a` (closed, so all exported), then a snapshot whose state is wrong at
/// `seed`; `lied` opens seeded from it, finds the difference, and its next open rebuilds from
/// the log alone. Returns that store, holding the lease and writable.
fn rebuilt_after_a_lie(e: &Env, n: usize, seed: u64) -> (Store, String) {
    let mut a = e.create("a");
    commits(&mut a, n);
    let id = a.project_id().to_string();
    let hash = tx_hash_at(a.db_path(), MAIN, seed);
    let at = wrong(a.project_at(MAIN, seed).unwrap());
    a.close().unwrap();
    let lie = write_snapshot(&e.dir, &id, (MAIN, seed, &hash), &at, "test");
    let mut s = e.open("lied");
    assert_eq!(s.last_rebuild().unwrap().seeded_from_snapshot, Some(seed));
    poll_until_held(e, &mut s);
    assert!(seed_differs(&s), "{:?}", s.status().warnings);
    // A database that rests on a differing seed writes no snapshot.
    e.poll(&mut s);
    assert_eq!(snapshots(&e.dir, MAIN), vec![lie.clone()]);
    s.close().unwrap();
    let mut s = e.open("lied");
    assert_eq!(s.last_rebuild().unwrap().reason, "seedDiffers");
    poll_until_held(e, &mut s);
    (s, lie)
}

/// §3.8 Seeding: a seq at which two on-chain snapshots hold different states seeds nothing,
/// and the next lower one is tried; equal states under different headers are one.
#[test]
fn a_seq_whose_snapshots_disagree_seeds_nothing() {
    let e = env();
    let mut a = e.create("a");
    commits(&mut a, 6);
    let id = a.project_id().to_string();
    let (h4, h6) = (
        tx_hash_at(a.db_path(), MAIN, 4),
        tx_hash_at(a.db_path(), MAIN, 6),
    );
    let (at4, at6) = (
        a.project_at(MAIN, 4).unwrap(),
        a.project_at(MAIN, 6).unwrap(),
    );
    a.close().unwrap();
    write_snapshot(&e.dir, &id, (MAIN, 4, &h4), &at4, "x");
    write_snapshot(&e.dir, &id, (MAIN, 6, &h6), &at6, "x");
    write_snapshot(&e.dir, &id, (MAIN, 6, &h6), &at6, "y");
    let b = e.open("b");
    assert_eq!(
        b.last_rebuild().unwrap().seeded_from_snapshot,
        Some(6),
        "equal states under two headers are one"
    );
    drop(b);
    write_snapshot(&e.dir, &id, (MAIN, 6, &h6), &wrong(at6), "z");
    let mut c = e.open("c");
    assert_eq!(c.last_rebuild().unwrap().seeded_from_snapshot, Some(4));
    e.poll(&mut c);
    assert!(!seed_differs(&c), "{:?}", c.status().warnings);
    assert_eq!(c.project_at(MAIN, 6).unwrap().name, "Demo");
}

/// Three one-record segments on `main`, exported, by a holder with a short grace period.
fn three_segments(e: &Env) -> Store {
    let mut a = e.create("a");
    a.set_compaction_grace_for_test(GRACE);
    for i in 0..3 {
        commit(
            &mut a,
            &format!("t{i}"),
            vec![asset(&format!("/m/{i}.mov"))],
        );
        assert_eq!(e.flush(&mut a), 1);
    }
    a
}

fn waits_for_seed(r: &fin_store::CompactReport, what: &str) -> bool {
    r.waiting.iter().any(|(w, why)| w == what && why == "seed")
}

/// §3.9: phase 1 waits for a branch whose state rests on a seed not yet compared
/// (`diffsPending`) or found to differ (`seedDiffers`), and writes nothing.
#[test]
fn phase_1_waits_on_a_seed_not_compared_or_differing() {
    let e = env();
    let mut a = three_segments(&e);
    for key in ["diffsPending.main", "seedDiffers.main"] {
        set_meta(&a, key, Some("2"));
        let r = a.compact(true).unwrap();
        assert!(waits_for_seed(&r, MAIN), "{key}: {r:?}");
        assert!(r.manifests.is_empty(), "{key}: {r:?}");
        assert!(snapshots(&e.dir, MAIN).is_empty(), "{key}");
        set_meta(&a, key, None);
    }
    let r = a.compact(true).unwrap();
    assert_eq!(r.manifests.len(), 1, "{r:?}");
}

/// §3.9: phase 2 waits too (status `waiting`, reason `seed`), deleting nothing, and
/// finishes once the seed is settled.
#[test]
fn phase_2_waits_on_a_seed() {
    let e = env();
    let mut a = three_segments(&e);
    assert_eq!(a.compact(true).unwrap().manifests.len(), 1);
    let before = segments(&e.dir).len();
    set_meta(&a, "seedDiffers.main", Some("2"));
    e.advance(GRACE.as_secs() + 1);
    let r = e.poll(&mut a).compact;
    assert!(r.finished.is_empty(), "{r:?}");
    let p = &a.compaction_status().pending;
    assert_eq!(p.len(), 1, "{p:?}");
    assert_eq!(
        (p[0].state.as_str(), p[0].reason.as_deref()),
        ("waiting", Some("seed"))
    );
    assert_eq!(segments(&e.dir).len(), before, "nothing deleted");
    set_meta(&a, "seedDiffers.main", None);
    e.advance(61);
    let r = e.poll(&mut a).compact;
    assert_eq!(r.finished.len(), 1, "{r:?}");
}

/// Commits `n` records on `branch` (an asset each), each exported in its own segment.
fn on_branch(e: &Env, s: &mut Store, branch: &str, prefix: &str, n: usize) {
    for i in 0..n {
        let id = format!("{prefix}{i}");
        s.commit(Tx {
            tx_id: id.clone(),
            author: "test".into(),
            branch: branch.into(),
            base_rev: s.head(branch),
            schema_version: SCHEMA_VERSION,
            args_hash: None,
            via: None,
            seen_rev: None,
            stack: None,
            subject: None,
            ops: vec![asset(&format!("/m/{id}.mov"))],
        })
        .unwrap();
        assert_eq!(e.flush(s), 1, "{id}");
    }
}

fn make_branch(s: &mut Store, name: &str) -> String {
    let head = s.head(MAIN);
    s.create_branch(BranchCreate {
        tx_id: format!("mk-{name}"),
        author: "test".into(),
        name: Some(name.into()),
        from: MAIN.into(),
        at: Some(At::Seq(head)),
        dry_run: false,
        args_hash: None,
    })
    .unwrap()
    .branch
    .id
}

/// §3.9: a child's state rests on its parent's at the fork, so a seed on an ancestor holds
/// the child's compaction too.
#[test]
fn a_child_waits_on_its_parents_seed() {
    let e = env();
    let mut a = three_segments(&e);
    let br = make_branch(&mut a, "side");
    e.flush(&mut a);
    on_branch(&e, &mut a, &br, "b", 3);
    set_meta(&a, "diffsPending.main", Some("2"));
    let r = a.compact(true).unwrap();
    assert!(waits_for_seed(&r, &br), "{r:?}");
    assert!(r.manifests.is_empty(), "{r:?}");
}

/// #577 "a child branch ever seeds": a child seeds from a snapshot in its own directory (its
/// records hold no `branch` record of its own; `main`'s does, so `main` seeds below it).
#[test]
fn a_child_branch_seeds_from_its_own_snapshot() {
    let e = env();
    let mut a = e.create("a");
    commits(&mut a, 2);
    let br = make_branch(&mut a, "side");
    for i in 0..3 {
        a.commit(Tx {
            tx_id: format!("b{i}"),
            author: "test".into(),
            branch: br.clone(),
            base_rev: a.head(&br),
            schema_version: SCHEMA_VERSION,
            args_hash: None,
            via: None,
            seen_rev: None,
            stack: None,
            subject: None,
            ops: vec![asset(&format!("/m/b{i}.mov"))],
        })
        .unwrap();
    }
    let id = a.project_id().to_string();
    let head = a.head(&br);
    let hash = tx_hash_at(a.db_path(), &br, head);
    let at = a.project_at(&br, head).unwrap();
    let want = a.project_at(&br, head).unwrap();
    a.close().unwrap();
    write_snapshot(&e.dir, &id, (&br, head, &hash), &at, "x");
    let mut b = e.open("b");
    assert_eq!(
        meta(&b, &format!("diffsPending.{br}")),
        Some(head.to_string()),
        "the child seeded at its head"
    );
    e.poll(&mut b);
    assert_eq!(b.project_at(&br, head).unwrap(), want);
    assert!(!seed_differs(&b), "{:?}", b.status().warnings);
}

/// §3.8 Superseding: the holder whose database was rebuilt from the log writes a snapshot at
/// the exported head, above the differing one, which stays as it is; a fresh database seeds
/// from the new one, once.
#[test]
fn the_holder_supersedes_a_differing_snapshot_above_it() {
    let e = env();
    let (mut s, lie) = rebuilt_after_a_lie(&e, 6, 4);
    let lie_bytes = fs::read(snap_dir(&e.dir, MAIN).join(&lie)).unwrap();
    e.poll(&mut s);
    let all = snapshots(&e.dir, MAIN);
    assert_eq!(all.len(), 2, "{all:?}");
    assert!(
        all.iter().any(|n| n.starts_with("000000000006-")),
        "{all:?}"
    );
    assert_eq!(
        fs::read(snap_dir(&e.dir, MAIN).join(&lie)).unwrap(),
        lie_bytes,
        "the differing snapshot is never modified"
    );
    for _ in 0..3 {
        e.poll(&mut s);
    }
    assert_eq!(snapshots(&e.dir, MAIN).len(), 2, "written once");
    let mut c = e.open("c");
    assert_eq!(c.last_rebuild().unwrap().seeded_from_snapshot, Some(6));
    e.poll(&mut c);
    assert!(!seed_differs(&c), "{:?}", c.status().warnings);
}

/// At the differing snapshot's own seq the two disagree, so that seq seeds nothing; once the
/// exported head moves, the second (and last) file goes there.
#[test]
fn at_the_differing_seq_the_second_file_waits_for_the_head_to_move() {
    let e = env();
    let (mut s, _) = rebuilt_after_a_lie(&e, 6, 6);
    e.poll(&mut s);
    let at6: Vec<_> = snapshots(&e.dir, MAIN);
    assert_eq!(at6.len(), 2, "{at6:?}");
    assert!(
        at6.iter().all(|n| n.starts_with("000000000006-")),
        "{at6:?}"
    );
    let c = e.open("c");
    assert_eq!(c.last_rebuild().unwrap().seeded_from_snapshot, None);
    drop(c);
    commit(&mut s, "late", vec![asset("/m/late.mov")]);
    e.flush(&mut s);
    for _ in 0..3 {
        e.poll(&mut s);
    }
    let all = snapshots(&e.dir, MAIN);
    assert_eq!(all.len(), 3, "{all:?}");
    assert!(
        all.iter().any(|n| n.starts_with("000000000007-")),
        "{all:?}"
    );
    let mut d = e.open("d");
    assert_eq!(d.last_rebuild().unwrap().seeded_from_snapshot, Some(7));
    e.poll(&mut d);
    assert!(!seed_differs(&d), "{:?}", d.status().warnings);
    commit(&mut s, "later", vec![asset("/m/later.mov")]);
    e.flush(&mut s);
    for _ in 0..3 {
        e.poll(&mut s);
    }
    assert_eq!(snapshots(&e.dir, MAIN).len(), 3, "at most two files");
}

/// A matching snapshot is left alone: nothing is written.
#[test]
fn a_matching_snapshot_is_not_superseded() {
    let e = env();
    let mut a = e.create("a");
    commits(&mut a, 6);
    let id = a.project_id().to_string();
    let hash = tx_hash_at(a.db_path(), MAIN, 4);
    let at = a.project_at(MAIN, 4).unwrap();
    a.close().unwrap();
    write_snapshot(&e.dir, &id, (MAIN, 4, &hash), &at, "x");
    let mut b = e.open("b");
    poll_until_held(&e, &mut b);
    for _ in 0..3 {
        e.poll(&mut b);
    }
    assert!(!seed_differs(&b));
    assert_eq!(snapshots(&e.dir, MAIN).len(), 1);
}

/// A server that does not hold the lease repairs nothing, even with a log-built database.
#[test]
fn a_server_without_the_lease_repairs_nothing() {
    let e = env();
    let (mut s, _) = rebuilt_after_a_lie(&e, 6, 4);
    s.set_test_lease(0, false);
    for _ in 0..3 {
        e.poll(&mut s);
    }
    assert_eq!(snapshots(&e.dir, MAIN).len(), 1);
}

/// §3.9 phase 1 step 4: a differing snapshot at the exported head is left in place and a new
/// one written (it never blocks compaction); with a matching one there too, that one is
/// used.
#[test]
fn phase_1_writes_its_own_snapshot_beside_a_differing_one() {
    for with_good in [false, true] {
        let e = env();
        let mut a = three_segments(&e);
        let id = a.project_id().to_string();
        let hash = tx_hash_at(a.db_path(), MAIN, 3);
        let at = a.project_at(MAIN, 3).unwrap();
        let lie = write_snapshot(&e.dir, &id, (MAIN, 3, &hash), &wrong(at.clone()), "x");
        let good = with_good.then(|| write_snapshot(&e.dir, &id, (MAIN, 3, &hash), &at, "y"));
        let r = a.compact(true).unwrap();
        assert_eq!(r.manifests.len(), 1, "{r:?}");
        let m: serde_json::Value = {
            let dir = e.dir.join(".finisher").join("compaction");
            let f = fs::read_dir(dir).unwrap().next().unwrap().unwrap().path();
            serde_json::from_slice(&fs::read(f).unwrap()).unwrap()
        };
        let named = m["snapshot"].as_str().unwrap().to_string();
        assert_ne!(named, lie);
        if let Some(good) = good {
            assert_eq!(named, good);
        }
        assert_eq!(snapshots(&e.dir, MAIN).len(), 2, "{with_good}");
        e.advance(GRACE.as_secs() + 1);
        let r = e.poll(&mut a).compact;
        assert_eq!(r.finished.len(), 1, "{with_good}: {r:?}");
    }
}
