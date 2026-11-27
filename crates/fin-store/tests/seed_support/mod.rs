//! Helpers for the seed supersede tests (#577: `tests/seed_supersede.rs`,
//! `tests/seed_supersede_light.rs`).
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use fin_core::Project;
use fin_store::lease::MonoClock;
use fin_store::names::{SnapName, hash12};
use fin_store::snapfile::{self, SnapHeader};
use fin_store::{MAIN, Store, StoreAccess, TickOptions, TickReport};
use rusqlite::Connection;

use crate::integration_support::*;

pub const GRACE: Duration = Duration::from_secs(5);

pub fn snap_dir(dir: &Path, branch: &str) -> PathBuf {
    dir.join(".finisher").join("snapshots").join(branch)
}

/// The snapshot file names of `branch`, sorted.
pub fn snapshots(dir: &Path, branch: &str) -> Vec<String> {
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
pub fn write_snapshot(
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

pub fn tx_hash_at(db: &Path, branch: &str, seq: u64) -> String {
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
pub fn commits(s: &mut Store, n: usize) {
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
pub fn wrong(mut project: Project) -> Project {
    project.name = "Wrong".into();
    project
}

pub fn set_meta(s: &Store, key: &str, value: Option<&str>) {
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

pub fn meta(s: &Store, key: &str) -> Option<String> {
    Connection::open(s.db_path())
        .unwrap()
        .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
        .ok()
}

pub fn seed_differs(s: &Store) -> bool {
    s.status().warnings.iter().any(|w| w.code == "SEED_DIFFERS")
}

pub fn poll_until_held(e: &Env, s: &mut Store) {
    poll_until_held_with(e, s, false);
}

/// Polls until `s` holds the lease and is writable; `light`: fin-node's light tick
/// (compaction only noted due, [`LIGHT`]).
pub fn poll_until_held_with(e: &Env, s: &mut Store, light: bool) {
    let mut waited = 0;
    // `main`'s lease writable: a differing seed's own `CATCHING_UP` (#578, reported by
    // `read_only_for` since U2 stage 3 Task 7) is what these tests wait out themselves.
    while held_epoch(s).is_none() || s.main_read_only().is_some() {
        assert!(waited <= 120, "not writable: {:?}", s.read_only());
        e.advance(2);
        waited += 2;
        if light {
            light_poll(e, s);
        } else {
            e.poll(s);
        }
        // Leases are acquired on demand (U2 stage 3 Task 6): try as a write would.
        s.acquire_for_test(fin_store::MAIN);
    }
}

/// fin-node's tick: backup and compaction only noted due.
pub const LIGHT: TickOptions = TickOptions {
    backup: false,
    compaction: false,
};

/// One light tick that polls, at the fake clock's now.
pub fn light_poll(e: &Env, s: &mut Store) -> TickReport {
    s.poll_now_for_test();
    s.tick_with(e.clock.now(), LIGHT).unwrap()
}

/// A store the caller has, as fin-node's engine lends it.
pub struct Owned<'a>(pub &'a mut Store);

impl StoreAccess for Owned<'_> {
    fn with<R>(&mut self, f: impl FnOnce(&mut Store) -> R) -> Option<R> {
        Some(f(self.0))
    }
}

/// fin-node's automatic compaction step (one unit), when a light tick found it due.
pub fn auto_step(s: &mut Store) -> Option<fin_store::CompactReport> {
    Store::run_due_compaction_step_phased(&mut Owned(s)).unwrap()
}

/// `n` commits by `a` (closed, so all exported), then a snapshot whose state is wrong at
/// `seed`; `lied` opens seeded from it, finds the difference, and its next open rebuilds from
/// the log alone. Returns that store, holding the lease and writable.
pub fn rebuilt_after_a_lie(e: &Env, n: usize, seed: u64) -> (Store, String) {
    rebuilt_after_a_lie_with(e, n, seed, false)
}

/// [`rebuilt_after_a_lie`]; `light`: the rebuilt store is polled by light ticks only.
pub fn rebuilt_after_a_lie_with(e: &Env, n: usize, seed: u64, light: bool) -> (Store, String) {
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
    poll_until_held_with(e, &mut s, light);
    (s, lie)
}
