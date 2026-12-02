//! Rebuild from the project folder, salvage, verify and daily backups (plan Task 12, spec
//! §3.8).

use crate::integration_support;

use std::fs;
use std::path::{Path, PathBuf};

use fin_core::{CoreError, Project, SCHEMA_VERSION, Tx};
use fin_store::names::{SnapName, hash12};
use fin_store::snapfile::{self, SnapHeader};
use fin_store::{Generation, MAIN, Store, TxStatus, VerifyReport, db_path};
use integration_support::*;
use rusqlite::Connection;

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sp2")
}

type Dump = (
    Vec<Vec<String>>,
    Vec<(String, i64, String)>,
    Vec<(String, String, i64)>,
);

/// Every `txs` row (all columns), the snapshots and the id counters of the database at `db`.
/// A counter row at or below where its kind starts (1, or past the genesis ids: the `''`
/// row) allocates as a missing row does, so it is left out: commits save every kind's row,
/// a rebuild only the rows the log raises.
fn dump(db: &Path) -> Dump {
    let c = Connection::open(db).unwrap();
    let mut st = c
        .prepare(
            "SELECT seq, branch, tx_id, kind, hex(record_bytes), tx_hash, parent_hash, epoch,
                    exported, diff, schema_version, author, committed_at FROM txs ORDER BY seq",
        )
        .unwrap();
    let txs = st
        .query_map([], |r| {
            (0..13)
                .map(|i| {
                    let v: rusqlite::types::Value = r.get(i)?;
                    Ok(format!("{v:?}"))
                })
                .collect::<Result<Vec<_>, _>>()
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let mut st = c
        .prepare("SELECT branch, seq, json FROM snapshots ORDER BY branch, seq")
        .unwrap();
    let snaps = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let mut st = c
        .prepare("SELECT tag, kind, next FROM id_counters ORDER BY tag, kind")
        .unwrap();
    let ids: Vec<(String, String, i64)> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let start = |kind: &str| {
        ids.iter()
            .find(|(t, k, _)| t.is_empty() && k == kind)
            .map_or(1, |r| r.2)
    };
    let ids = ids
        .iter()
        .filter(|(t, k, n)| t.is_empty() || *n > start(k))
        .cloned()
        .collect();
    (txs, snaps, ids)
}

fn check<'a>(r: &'a VerifyReport, name: &str) -> &'a fin_store::Check {
    r.checks
        .iter()
        .find(|c| c.name == name)
        .unwrap_or_else(|| panic!("no check {name}: {r:?}"))
}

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

/// Writes a folder snapshot of `project` claiming to be the state after `seq` (`tx_hash`).
fn write_snapshot(dir: &Path, project_id: &str, seq: u64, tx_hash: &str, project: &Project) {
    write_snapshot_with(dir, project_id, seq, tx_hash, project, None);
}

/// [`write_snapshot`] naming the floor `min_model` in its header.
fn write_snapshot_with(
    dir: &Path,
    project_id: &str,
    seq: u64,
    tx_hash: &str,
    project: &Project,
    min_model: Option<u32>,
) {
    let header = SnapHeader {
        format_version: snapfile::FORMAT_VERSION,
        min_reader_version: snapfile::MIN_READER_VERSION,
        project_id: project_id.to_string(),
        branch: MAIN.to_string(),
        seq,
        tx_hash: tx_hash.to_string(),
        model_schema_version: project.schema_version,
        min_model_schema_version: min_model,
        writer_id: "test".to_string(),
        epoch: 1,
        genesis_hash: fin_store::project_file::genesis_hash(
            &fin_store::read_project_file(dir).unwrap().genesis.unwrap(),
        ),
    };
    let (bytes, hash) = snapfile::encode(&header, project);
    let name = SnapName::new(seq, hash12(&hash).unwrap()).unwrap();
    let d = dir.join(".finisher").join("snapshots").join(MAIN);
    fs::create_dir_all(&d).unwrap();
    fs::write(d.join(name.to_string()), bytes).unwrap();
}

fn tx_hash_at(db: &Path, seq: u64) -> String {
    let c = Connection::open(db).unwrap();
    c.query_row(
        "SELECT tx_hash FROM txs WHERE seq = ?1",
        [seq as i64],
        |r| r.get(0),
    )
    .unwrap()
}

fn files_starting(dir: &Path, prefix: &str) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|d| d.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with(prefix))
        .collect();
    v.sort();
    v
}

#[test]
fn deleted_db_rebuilds_identically() {
    let e = env();
    let mut a = e.create("a");
    commits(&mut a, 205); // past a DB snapshot (every 200 revs)
    let before = a.snapshot(MAIN).unwrap();
    let db = a.db_path().to_path_buf();
    a.close().unwrap();
    let (txs, snaps, ids) = dump(&db);
    fs::remove_dir_all(db.parent().unwrap()).unwrap();

    let a = e.open("a");
    let report = a.last_rebuild().expect("rebuilt at open").clone();
    assert_eq!(report.reason, "missing");
    assert_eq!(report.records, 205);
    assert_eq!(report.salvaged, 0);
    assert_eq!(report.seeded_from_snapshot, None);
    assert!(report.verify.ok, "{:?}", report.verify);
    assert_eq!(a.snapshot(MAIN).unwrap(), before);
    drop(a);
    let (txs2, snaps2, ids2) = dump(&db);
    assert_eq!(
        txs2, txs,
        "every row, byte for byte (epoch, diff, exported)"
    );
    assert_eq!(snaps2, snaps);
    assert_eq!(ids2, ids);
}

#[test]
fn corrupt_db_rebuilds_and_salvages_unexported() {
    // Also: quick_check runs on every open and its failure rebuilds; the store opens.
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t1", vec![asset("/m/a.mov")]);
    let a1 = tg(&a, "a1");
    commit(&mut a, "t2", vec![insert(0, &a1)]);
    e.flush(&mut a);
    for id in ["u1", "u2", "u3"] {
        commit(&mut a, id, vec![asset(&format!("/m/{id}.mov"))]);
    }
    let db = a.db_path().to_path_buf();
    drop(a); // no flush: u1–u3 exist only in this database
    // An old quarantine row, to be salvaged too.
    let copy = e.root.join("copy.fdb");
    {
        let c = Connection::open(&db).unwrap();
        c.execute(
            "INSERT INTO quarantine (tx_hash, branch, origin, reason, detail, record_bytes,
                                     added_at, seen_at, current)
             VALUES ('blake3:00', 'main', 'folder', 'STALE_EPOCH', 'seg', X'7B7D', 1, 1, 0)",
            [],
        )
        .unwrap();
        c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
            .unwrap();
        c.execute("VACUUM INTO ?1", [copy.to_str().unwrap()])
            .unwrap();
    }
    // Corrupt one page of the copy (the `segments` table's root), then put it in place.
    let (root, page): (i64, i64) = {
        let c = Connection::open(&copy).unwrap();
        let root = c
            .query_row(
                "SELECT rootpage FROM sqlite_master WHERE name = 'segments'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        (
            root,
            c.query_row("PRAGMA page_size", [], |r| r.get(0)).unwrap(),
        )
    };
    let mut bytes = fs::read(&copy).unwrap();
    let at = ((root - 1) * page) as usize;
    bytes[at..at + page as usize].fill(0xAB);
    for ext in ["", "-wal", "-shm"] {
        let _ = fs::remove_file(format!("{}{ext}", db.display()));
    }
    fs::write(&db, bytes).unwrap();

    let mut a = e.open("a");
    let report = a.last_rebuild().expect("rebuilt at open").clone();
    assert_eq!(report.reason, "corrupt");
    assert_eq!(report.records, 2);
    assert_eq!(
        report.salvaged, 4,
        "3 unexported records and 1 quarantine row"
    );
    let kept = report.corrupt_copy.clone().expect("old database kept");
    assert!(kept.is_file());
    assert!(
        kept.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("project.fdb.corrupt-")
    );
    assert_eq!(a.head(MAIN), 2);
    let set_aside = a.quarantined_for_test();
    let salvaged: Vec<_> = set_aside
        .iter()
        .filter(|(_, reason, origin)| reason == "SALVAGED" && origin == "salvage")
        .collect();
    assert_eq!(salvaged.len(), 3, "{set_aside:?}");
    assert_eq!(
        a.tx_status("u2").unwrap(),
        TxStatus::SetAside {
            branch: MAIN.into(),
            reason: "SALVAGED".into(),
            origin: "salvage".into()
        }
    );
    {
        let c = Connection::open(a.db_path()).unwrap();
        let (origin, reason, bytes): (String, String, Vec<u8>) = c
            .query_row(
                "SELECT origin, reason, record_bytes FROM quarantine WHERE tx_hash = 'blake3:00'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(
            (origin.as_str(), reason.as_str(), bytes.as_slice()),
            ("salvage", "STALE_EPOCH", b"{}".as_slice())
        );
    }
    assert!(
        a.status().warnings.iter().any(|w| w.code == "DB_REBUILT"),
        "{:?}",
        a.status().warnings
    );
    // Writable, and the salvaged ids are not handed out again.
    assert_eq!(a.read_only(), None);
    let c = commit(&mut a, "t3", vec![asset("/m/t3.mov")]);
    assert_eq!(c.rev, 3);
    assert_eq!(
        c.bindings["$a"],
        tg(&a, "a5"),
        "a2–a4 belong to the salvaged records"
    );
    let ok: String = Connection::open(a.db_path())
        .unwrap()
        .query_row("PRAGMA quick_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(ok, "ok");
    // Reopening does not rebuild again.
    drop(a);
    assert!(e.open("a").last_rebuild().is_none());
}

#[test]
fn rebuild_ignores_offchain_snapshot() {
    let e = env();
    let mut a = e.create("a");
    commits(&mut a, 4);
    let before = a.snapshot(MAIN).unwrap();
    let (_, mut bogus) = a.snapshot(MAIN).unwrap();
    bogus.name = "Bogus".into();
    let id = a.project_id().to_string();
    let db = a.db_path().to_path_buf();
    let real2 = tx_hash_at(&db, 2);
    a.close().unwrap();
    // Not on the chain: a hash no record has, and the right seq with another record's hash.
    let nowhere = format!("blake3:{}", "ab".repeat(32));
    write_snapshot(&e.dir, &id, 3, &nowhere, &bogus);
    write_snapshot(&e.dir, &id, 2, &tx_hash_at(&db, 1), &bogus);
    assert_ne!(real2, tx_hash_at(&db, 1));

    let b = e.open("b");
    let r = b.last_rebuild().unwrap();
    assert_eq!(r.seeded_from_snapshot, None);
    assert_eq!(b.snapshot(MAIN).unwrap(), before);
    assert!(b.verify().ok, "{:?}", b.verify());
}

/// Arch D39 (plan arch-schema9 Task 2): an on-chain folder snapshot one model version up
/// whose floor is above this reader is passed over as a seed (it is derived data, never
/// damage): the rebuild replays the records, which it can read, and nothing is set aside.
#[test]
fn rebuild_passes_over_a_newer_snapshot() {
    passes_over_a_newer_snapshot(SCHEMA_VERSION + 1);
}

/// Arch D39 (plan arch-schema9 Task 3): one whose floor this reader meets is passed over too.
/// A seed becomes a DB snapshot, and none is written from a state this reader may have read
/// only in part; the records replay instead, and their tolerant read marks what it left out.
#[test]
fn rebuild_passes_over_a_newer_snapshot_with_a_readable_floor() {
    passes_over_a_newer_snapshot(SCHEMA_VERSION);
}

fn passes_over_a_newer_snapshot(floor: u32) {
    let e = env();
    let mut a = e.create("a");
    commits(&mut a, 4);
    let before = a.snapshot(MAIN).unwrap();
    let (_, mut newer) = a.snapshot(MAIN).unwrap();
    newer.schema_version = SCHEMA_VERSION + 1;
    let id = a.project_id().to_string();
    let hash4 = tx_hash_at(a.db_path(), 4);
    a.close().unwrap();
    write_snapshot_with(&e.dir, &id, 4, &hash4, &newer, Some(floor));

    let b = e.open("b");
    assert_eq!(b.last_rebuild().unwrap().seeded_from_snapshot, None);
    assert_eq!(b.snapshot(MAIN).unwrap(), before);
    let quarantined: i64 = Connection::open(b.db_path())
        .unwrap()
        .query_row("SELECT COUNT(*) FROM quarantine", [], |r| r.get(0))
        .unwrap();
    assert_eq!(quarantined, 0);
    assert!(b.verify().ok, "{:?}", b.verify());
}

#[test]
fn seeded_rebuild_equals_full_replay() {
    let e = env();
    let mut a = e.create("a");
    commits(&mut a, 4);
    let (rev, at4) = a.snapshot(MAIN).unwrap();
    assert_eq!(rev, 4);
    commits_from(&mut a, 4, 3);
    let id = a.project_id().to_string();
    let hash4 = tx_hash_at(a.db_path(), 4);
    a.close().unwrap();

    // Full replay (no snapshot in the folder).
    let full = e.open("full");
    assert_eq!(full.last_rebuild().unwrap().seeded_from_snapshot, None);
    let _ = full.ops_since(MAIN, 0).unwrap();
    let full_db = full.db_path().to_path_buf();
    drop(full);

    // Seeded from the snapshot at seq 4.
    write_snapshot(&e.dir, &id, 4, &hash4, &at4);
    let seeded = e.open("seeded");
    assert_eq!(seeded.last_rebuild().unwrap().seeded_from_snapshot, Some(4));
    assert_eq!(seeded.head(MAIN), 7);
    let v = seeded.verify();
    assert!(
        v.ok,
        "a seeded database verifies before its diffs are filled: {v:?}"
    );
    assert_eq!(check(&v, "diffs_match").details["notStored"], 4);
    // Reading history fills the diffs the seed skipped; then both databases are the same.
    let all = seeded.ops_since(MAIN, 0).unwrap();
    assert_eq!(all.len(), 7);
    let seeded_db = seeded.db_path().to_path_buf();
    drop(seeded);
    assert_eq!(dump(&seeded_db), dump(&full_db));

    // A snapshot on the chain whose state is wrong seeds (it is trusted), and verify finds it.
    let mut wrong = at4.clone();
    wrong.name = "Wrong".into();
    let snaps = e.dir.join(".finisher").join("snapshots").join(MAIN);
    fs::remove_dir_all(&snaps).unwrap();
    write_snapshot(&e.dir, &id, 4, &hash4, &wrong);
    let lied = e.open("lied");
    assert_eq!(lied.last_rebuild().unwrap().seeded_from_snapshot, Some(4));
    let v = lied.verify();
    assert!(!v.ok);
    assert!(!check(&v, "replay_matches_live").ok, "{v:?}");
}

/// A rebuild never reads snapshots through a linked branch directory (spec §3.6.1).
#[cfg(unix)]
#[test]
fn rebuild_never_seeds_through_a_linked_snapshot_dir() {
    let e = env();
    let mut a = e.create("a");
    commits(&mut a, 4);
    let (_, at4) = a.snapshot(MAIN).unwrap();
    commits_from(&mut a, 4, 3);
    let id = a.project_id().to_string();
    let hash4 = tx_hash_at(a.db_path(), 4);
    a.close().unwrap();
    write_snapshot(&e.dir, &id, 4, &hash4, &at4);
    let snaps = e.dir.join(".finisher").join("snapshots").join(MAIN);
    let outside = tempfile::tempdir().unwrap();
    let moved = outside.path().join("main");
    fs::rename(&snaps, &moved).unwrap();
    std::os::unix::fs::symlink(&moved, &snaps).unwrap();
    let s = e.open("seeded");
    assert_eq!(s.last_rebuild().unwrap().seeded_from_snapshot, None);
    assert_eq!(s.head(MAIN), 7);
}

fn commits_from(s: &mut Store, from: usize, n: usize) {
    for i in from..from + n {
        commit(s, &format!("t{i}"), vec![asset(&format!("/m/{i}.mov"))]);
    }
}

#[test]
fn verify_reports_each_check() {
    let e = env();
    let mut a = e.create("a");
    commits(&mut a, 3);
    e.flush(&mut a);
    let v = a.verify();
    let names: Vec<&str> = v.checks.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "integrity_check",
            "segment_checksums",
            "chain_continuity",
            "epoch_order",
            "replay_matches_live",
            "diffs_match",
            "genesis",
            "record_size",
            "branch_index",
        ]
    );
    assert!(v.ok, "{v:?}");
    assert!(v.checks.iter().all(|c| c.ok));

    // A stored diff that replay does not produce.
    {
        let c = Connection::open(a.db_path()).unwrap();
        c.execute(
            "UPDATE txs SET diff = '{\"changes\":[],\"shifts\":[]}' WHERE seq = 2",
            [],
        )
        .unwrap();
    }
    let v = a.verify();
    assert!(!v.ok);
    let d = check(&v, "diffs_match");
    assert!(!d.ok);
    assert_eq!(d.details["mismatches"][0]["seq"], 2, "{d:?}");
    for c in &v.checks {
        if c.name != "diffs_match" {
            assert!(c.ok, "{c:?}");
        }
    }

    // A damaged segment on local storage (written atomically there): corrupt at once (the
    // sync-folder rule is in rebuild_safety.rs).
    let bad = seg_dir(&e.dir).join(format!(
        "{:08}-{:012}-{:012}-{}.fseg",
        1, 4, 4, "0123456789ab"
    ));
    fs::write(&bad, b"{\"magic\":\"finisher-segment\"}\nnot a segment\n").unwrap();
    let v = a.verify();
    let s = check(&v, "segment_checksums");
    assert!(!s.ok);
    assert_eq!(s.details["corrupt"][0]["code"], "SEGMENT_CORRUPT", "{s:?}");
    fs::remove_file(&bad).unwrap();

    // A segment that is momentarily unreadable (a Windows sharing violation, or deleted by
    // compaction while another client holds it open: spec §3.13 item 15) is not corrupt: it is
    // listed as unsettled, and the check passes.
    let held = seg_dir(&e.dir)
        .read_dir()
        .unwrap()
        .map(|d| d.unwrap().path())
        .min()
        .unwrap();
    fin_store::scan::lock_for_test(&held, true);
    let v = a.verify();
    fin_store::scan::lock_for_test(&held, false);
    let s = check(&v, "segment_checksums");
    assert!(s.ok, "{s:?}");
    assert_eq!(s.details["corrupt"], serde_json::json!([]), "{s:?}");
    assert_eq!(s.details["unsettled"][0]["reason"], "locked", "{s:?}");
    for c in &v.checks {
        assert!(c.ok || c.name == "diffs_match", "{c:?}");
    }

    // Never fatal: the store still opens.
    drop(a);
    let a = e.open("a");
    assert_eq!(a.head(MAIN), 3);
}

#[test]
fn verify_reports_a_genesis_that_does_not_match_rev_0() {
    let e = env();
    let mut a = e.create("a");
    commits(&mut a, 2);
    assert!(check(&a.verify(), "genesis").ok);
    edit_project_file(&e.dir, |f| {
        f.get_mut("genesis").unwrap()["rate"] = "25".into();
    });
    let v = a.verify();
    let g = check(&v, "genesis");
    assert!(!g.ok, "{g:?}");
    assert!(!v.ok);
}

#[test]
fn verify_reports_records_too_large_for_a_segment() {
    // Only a migrated sub-project 2 record can be this large; planted here.
    let e = env();
    let mut a = e.create("a");
    commits(&mut a, 2);
    {
        let c = Connection::open(a.db_path()).unwrap();
        let bytes: Vec<u8> = c
            .query_row("SELECT record_bytes FROM txs WHERE seq = 2", [], |r| {
                r.get(0)
            })
            .unwrap();
        let mut big = bytes.clone();
        big.extend(std::iter::repeat_n(
            b' ',
            fin_store::segment::MAX_RECORD_BYTES,
        ));
        c.execute("UPDATE txs SET record_bytes = ?1 WHERE seq = 2", [big])
            .unwrap();
    }
    let v = a.verify();
    let r = check(&v, "record_size");
    assert!(!r.ok);
    assert_eq!(r.details["tooLarge"][0]["seq"], 2, "{r:?}");
}

#[test]
fn a_rebuilt_database_refuses_callers_of_the_old_one() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t1", vec![asset("/m/a.mov")]);
    let old: Generation = a.generation_token(MAIN);
    assert_eq!(old.n, 0);
    e.flush(&mut a);
    let report = a.rebuild().unwrap();
    assert_eq!(report.reason, "manual");
    assert_eq!(report.records, 1);
    let new = a.generation_token(MAIN);
    assert_eq!(new.n, 0, "generations restart in a new database");
    assert_ne!(new.incarnation, old.incarnation);
    let tx = |id: &str| Tx {
        tx_id: id.into(),
        author: "test".into(),
        branch: MAIN.into(),
        base_rev: 1,
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops: vec![asset(&format!("/m/{id}.mov"))],
    };
    let err: CoreError = a
        .commit_at_generation(tx("x1"), Some(&old))
        .unwrap_err()
        .into();
    assert_eq!(err.code, "HISTORY_REWOUND", "{err:?}");
    assert_eq!(err.details["reason"], "REBUILT");
    assert_eq!(err.details["rev"], 0);
    let ok = a.commit_at_generation(tx("x2"), Some(&new)).unwrap();
    assert_eq!(ok.rev, 2);
    let (g, _) = a.ops_since_at(MAIN, 0).unwrap();
    assert_eq!(g, new);
}

#[test]
fn manual_rebuild_flushes_first_and_keeps_the_old_database() {
    let e = env();
    let mut a = e.create("a");
    commits(&mut a, 3);
    let before = a.snapshot(MAIN).unwrap();
    let report = a.rebuild().unwrap();
    assert_eq!(report.salvaged, 0, "pending records were exported first");
    assert_eq!(report.records, 3);
    assert_eq!(a.snapshot(MAIN).unwrap(), before);
    let dir = a.db_path().parent().unwrap().to_path_buf();
    let kept: Vec<String> = files_starting(&dir, "project.fdb.replaced-")
        .into_iter()
        .filter(|n| !n.ends_with("-wal") && !n.ends_with("-shm"))
        .collect();
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert!(files_starting(&dir, "project.fdb.rebuild-").is_empty());
    commit(&mut a, "t9", vec![asset("/m/t9.mov")]);
    assert_eq!(a.head(MAIN), 4);
    assert!(a.verify().ok);
}

#[test]
fn sp2_fixture_verifies_old_layout() {
    let e = env();
    copy_dir(&fixture().join("folder"), &e.dir);
    copy_dir(&fixture().join("server-data"), &e.data("a"));
    let expected: serde_json::Value =
        serde_json::from_slice(&fs::read(fixture().join("expected_v2.json")).unwrap()).unwrap();
    let mut a = e.open("a");
    // U2 stage 1 re-bless: a sub-project 2 folder is an old layout (spec §4.9.5), so its
    // history is never exported and the folder holds none of it. Verify still passes; the
    // rebuild from the folder (which would hold no records) is refused.
    assert_eq!(a.read_only(), Some(fin_store::ReadOnlyReason::OldLayout));
    let v = a.verify();
    assert!(v.ok, "{v:?}");
    let err = fin_core::CoreError::from(a.rebuild().unwrap_err());
    assert_eq!(
        (err.code.as_str(), err.details["reason"].as_str()),
        ("PROJECT_READ_ONLY", Some("OLD_LAYOUT"))
    );
    assert_eq!(e.flush(&mut a), 0, "nothing exported");
    let (rev, project) = a.snapshot(MAIN).unwrap();
    assert_eq!(
        serde_json::json!({ "rev": rev, "project": project }),
        current_state(&expected)
    );
}

#[test]
fn daily_backup_once_per_day_keeps_seven() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t1", vec![asset("/m/a.mov")]);
    let dir = a.db_path().parent().unwrap().join("backups");
    // Every poll checks; today's is taken once.
    e.poll(&mut a);
    e.poll(&mut a);
    assert_eq!(
        files_starting(&dir, "daily-").len(),
        1,
        "tick takes today's"
    );
    for f in files_starting(&dir, "daily-") {
        fs::remove_file(dir.join(f)).unwrap();
    }
    // Midday UTC on consecutive days: one local calendar day each, in any time zone
    // within ±11 h.
    let day0: i64 = 1_793_793_600_000; // 2026-11-04T12:00:00Z
    let mut made = vec![];
    for d in 0..10 {
        let now = day0 + d * 86_400_000;
        let first = a.daily_backup(now).unwrap();
        let path = first.expect("first backup of the day");
        assert!(path.is_file());
        made.push(path.file_name().unwrap().to_string_lossy().into_owned());
        assert_eq!(a.daily_backup(now + 3_600_000).unwrap(), None, "once a day");
    }
    fs::write(dir.join("daily-notes.txt"), b"keep me").unwrap();
    fs::write(dir.join("daily-2020-01-01.fdb.tmp"), b"not a backup name").unwrap();
    a.daily_backup(day0 + 10 * 86_400_000).unwrap().unwrap();
    let left = files_starting(&dir, "daily-");
    let backups: Vec<&String> = left.iter().filter(|n| n.ends_with(".fdb")).collect();
    assert_eq!(backups.len(), 7, "{left:?}");
    assert!(left.contains(&"daily-notes.txt".to_string()));
    assert!(left.contains(&"daily-2020-01-01.fdb.tmp".to_string()));
    assert!(!backups.contains(&&made[0]), "oldest pruned");
    // Each backup is a complete project database.
    let c = Connection::open(dir.join(backups[6])).unwrap();
    let n: i64 = c
        .query_row("SELECT COUNT(*) FROM txs", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 1);
    assert!(db_path(&e.data("a"), a.project_id()).is_file());
}

/// A v2 golden project as this Finisher reads it: upcast to the current model (the fixtures
/// stay as written; spec §5.12.2).
fn current(v: &serde_json::Value) -> serde_json::Value {
    serde_json::to_value(fin_core::upcast_snapshot(v.clone()).unwrap()).unwrap()
}

/// A v2 golden `{rev, project}` with its project upcast to the current model.
fn current_state(v: &serde_json::Value) -> serde_json::Value {
    serde_json::json!({ "rev": v["rev"], "project": current(&v["project"]) })
}

/// A seeded rebuild of `n` commits from a folder snapshot at seq `seed` whose state is wrong
/// (on the chain, so it seeds): the store at once, and the snapshot's state.
fn lied_at(n: usize, seed: u64) -> (Env, Store) {
    let e = env();
    let mut a = e.create("a");
    commits(&mut a, n);
    let id = a.project_id().to_string();
    let hash = tx_hash_at(a.db_path(), seed);
    let at = {
        let mut p = a.project_at(MAIN, seed).unwrap();
        p.name = "Wrong".into();
        p
    };
    a.close().unwrap();
    write_snapshot(&e.dir, &id, seed, &hash, &at);
    let s = e.open("lied");
    assert_eq!(s.last_rebuild().unwrap().seeded_from_snapshot, Some(seed));
    (e, s)
}

/// Whether the database holds a snapshot row of `main` at `seq`.
fn snapshot_row(s: &Store, seq: u64) -> bool {
    Connection::open(s.db_path())
        .unwrap()
        .query_row(
            "SELECT count(*) FROM snapshots WHERE branch = ?1 AND seq = ?2",
            rusqlite::params![MAIN, seq as i64],
            |r| r.get::<_, i64>(0),
        )
        .unwrap()
        > 0
}

fn seed_differs(s: &Store) -> Option<fin_store::Warning> {
    s.status()
        .warnings
        .into_iter()
        .find(|w| w.code == "SEED_DIFFERS")
}

/// #384: filling the diffs a seed skipped compares the seed with the replay, on a multiple
/// of SNAPSHOT_EVERY or not, and a difference shows as `SEED_DIFFERS` (the row is kept).
#[test]
fn a_seed_that_differs_from_the_replay_is_reported_when_its_diffs_are_filled() {
    for (n, seed) in [
        (6, 4),
        (
            fin_store::SNAPSHOT_EVERY as usize + 2,
            fin_store::SNAPSHOT_EVERY,
        ),
    ] {
        let (_e, s) = lied_at(n, seed);
        assert!(seed_differs(&s).is_none(), "nothing compared yet");
        let _ = s.ops_since(MAIN, 0).unwrap();
        let w =
            seed_differs(&s).unwrap_or_else(|| panic!("seed {seed}: {:?}", s.status().warnings));
        assert_eq!(w.details.unwrap()["seqs"][MAIN], seed, "seed {seed}");
        assert!(
            snapshot_row(&s, seed),
            "a differing seed keeps its row (seed {seed})"
        );
    }
}

/// A seed that matches the replay reports nothing; its row goes off a multiple of
/// SNAPSHOT_EVERY and stays on one (a periodic snapshot).
#[test]
fn a_matching_seed_reports_nothing() {
    let every = fin_store::SNAPSHOT_EVERY;
    for (n, seed, kept) in [(6, 4, false), (every as usize + 2, every, true)] {
        let e = env();
        let mut a = e.create("a");
        commits(&mut a, n);
        let id = a.project_id().to_string();
        let hash = tx_hash_at(a.db_path(), seed);
        let at = a.project_at(MAIN, seed).unwrap();
        a.close().unwrap();
        write_snapshot(&e.dir, &id, seed, &hash, &at);
        let s = e.open("b");
        let _ = s.ops_since(MAIN, 0).unwrap();
        assert!(seed_differs(&s).is_none(), "{:?}", s.status().warnings);
        assert_eq!(snapshot_row(&s, seed), kept, "seed {seed}");
    }
}

/// A seeded rebuild's own verify does not claim a replay it did not run: the replay checks
/// name the span it took from the seed.
#[test]
fn a_seeded_rebuilds_verify_names_the_unreplayed_span() {
    let (_e, s) = lied_at(6, 4);
    let v = &s.last_rebuild().unwrap().verify;
    for name in ["replay_matches_live", "diffs_match"] {
        let c = check(v, name);
        assert_eq!(c.details["unreplayed"][MAIN], 4, "{name}: {c:?}");
    }
}

/// #384 (option B): a seeded rebuild is replayed in the background, by ticks, with no read
/// below the seed; a difference shows as `SEED_DIFFERS`, a match as nothing.
#[test]
fn ticks_replay_a_seeded_rebuild_without_a_read() {
    let (e, mut s) = lied_at(6, 4);
    assert!(seed_differs(&s).is_none(), "nothing compared yet");
    e.poll(&mut s);
    let w = seed_differs(&s).unwrap_or_else(|| panic!("{:?}", s.status().warnings));
    assert_eq!(w.details.unwrap()["seqs"][MAIN], 4);
}

#[test]
fn a_matching_seed_is_verified_by_ticks() {
    let e = env();
    let mut a = e.create("a");
    commits(&mut a, 6);
    let id = a.project_id().to_string();
    let hash = tx_hash_at(a.db_path(), 4);
    let at = a.project_at(MAIN, 4).unwrap();
    a.close().unwrap();
    write_snapshot(&e.dir, &id, 4, &hash, &at);
    let mut s = e.open("b");
    assert_eq!(s.last_rebuild().unwrap().seeded_from_snapshot, Some(4));
    assert!(snapshot_row(&s, 4), "the seed's row, before the replay");
    e.poll(&mut s);
    assert!(
        !snapshot_row(&s, 4),
        "a matching seed's row goes once it is replayed"
    );
    assert!(seed_differs(&s).is_none(), "{:?}", s.status().warnings);
    assert!(s.verify().ok);
}

/// Until the rebuild, a differing seed is served: its row stays (the history above it was
/// built on it), so a rev keeps one state until the rebuild's new incarnation.
#[test]
fn a_differing_seed_is_served_until_the_rebuild() {
    let (e, mut s) = lied_at(6, 4);
    e.poll(&mut s);
    assert!(seed_differs(&s).is_some());
    assert!(snapshot_row(&s, 4));
    assert_eq!(s.project_at(MAIN, 4).unwrap().name, "Wrong");
    assert_eq!(s.project_at(MAIN, 6).unwrap().name, "Wrong");
}

/// A database found to differ from its seed is rebuilt from the log alone at the next open,
/// once: the old one is kept as `replaced-*`, and the open after it rebuilds nothing.
#[test]
fn the_next_open_rebuilds_a_differing_seed_without_seeds() {
    let (e, mut s) = lied_at(6, 4);
    e.poll(&mut s);
    assert!(seed_differs(&s).is_some());
    s.close().unwrap();
    let s = e.open("lied");
    let r = s.last_rebuild().expect("rebuilt at open");
    assert_eq!(r.reason, "seedDiffers");
    assert_eq!(r.seeded_from_snapshot, None);
    let kept = r.corrupt_copy.as_ref().expect("old database kept");
    assert!(
        kept.to_string_lossy().contains(".fdb.replaced-"),
        "{kept:?}"
    );
    assert_eq!(s.head(MAIN), 6);
    assert_eq!(
        s.project_at(MAIN, 4).unwrap().name,
        "Demo",
        "the log's state"
    );
    assert_eq!(s.project_at(MAIN, 6).unwrap().name, "Demo");
    assert!(seed_differs(&s).is_none(), "{:?}", s.status().warnings);
    s.close().unwrap();
    let s = e.open("lied");
    assert!(s.last_rebuild().is_none(), "rebuilt once");
}

/// Another store holding the database: the open uses it as it is and keeps the warning; the
/// next open rebuilds.
#[test]
fn a_busy_database_opens_as_it_is_and_keeps_the_warning() {
    let (e, mut s) = lied_at(6, 4);
    e.poll(&mut s);
    let other = e.open("lied");
    assert!(other.last_rebuild().is_none(), "in use: not rebuilt");
    assert!(seed_differs(&other).is_some());
    drop(other);
    s.close().unwrap();
    let s = e.open("lied");
    assert_eq!(s.last_rebuild().unwrap().reason, "seedDiffers");
}

/// Unexported commits wait: the rebuild runs at an open once the folder holds them, so they
/// are rebuilt from the log instead of going to quarantine.
#[test]
fn unexported_commits_delay_the_rebuild_until_they_are_exported() {
    let (e, mut s) = lied_at(6, 4);
    e.advance(11);
    e.poll(&mut s);
    assert!(seed_differs(&s).is_some());
    // A record committed in the window before detection (#578's residual: from detection on
    // the branch is read-only), not exported yet.
    let c = Connection::open(s.db_path()).unwrap();
    let key = "seedDiffers.main";
    let seq: String = c
        .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
        .unwrap();
    c.execute("DELETE FROM meta WHERE key = ?1", [key]).unwrap();
    commit(&mut s, "late", vec![asset("/m/late.mov")]);
    c.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)",
        rusqlite::params![key, seq],
    )
    .unwrap();
    // Closed before the opens: on Windows SQLite's handle (no `FILE_SHARE_DELETE`) would make
    // the swap's rename of `project.fdb` fail, and a failed seed rebuild is not retried (#776).
    drop(c);
    drop(s);
    let s = e.open("lied");
    assert!(s.last_rebuild().is_none(), "an unexported record waits");
    assert!(seed_differs(&s).is_some());
    s.close().unwrap();
    let s = e.open("lied");
    let r = s.last_rebuild().unwrap_or_else(|| {
        panic!(
            "rebuilt once exported; SEED_DIFFERS: {:?}",
            seed_differs(&s).map(|w| w.details)
        )
    });
    assert_eq!(r.reason, "seedDiffers");
    assert_eq!(r.salvaged, 0, "{r:?}");
    assert_eq!(s.head(MAIN), 7);
}

/// A manual rebuild of a database whose seed differed skips the folder's snapshots too.
#[test]
fn a_manual_rebuild_of_a_differing_seed_skips_seeds() {
    let (e, mut s) = lied_at(6, 4);
    e.poll(&mut s);
    let r = s.rebuild().unwrap();
    assert_eq!(r.seeded_from_snapshot, None);
    assert_eq!(s.project_at(MAIN, 4).unwrap().name, "Demo");
    assert!(seed_differs(&s).is_none());
}

/// A seed rebuild that fails is not retried at every open (each would pay a full build):
/// the store opens on the old database, which says so; a manual rebuild is still possible.
#[test]
fn a_seed_rebuild_that_fails_is_not_retried_at_every_open() {
    let (e, mut s) = lied_at(6, 4);
    e.poll(&mut s);
    s.close().unwrap();
    fin_store::fail_next_rebuild_swap_for_test();
    let s = e.open("lied");
    assert!(s.last_rebuild().is_none());
    let w = seed_differs(&s).expect("still warned");
    assert_eq!(w.details.unwrap()["rebuildFailed"], "TEST_FAULT");
    s.close().unwrap();
    fin_store::fail_next_rebuild_swap_for_test();
    let mut s = e.open("lied");
    assert!(s.last_rebuild().is_none(), "not retried");
    // No open used the armed fault: a manual rebuild meets it, then rebuilds unseeded.
    assert!(s.rebuild().is_err());
    let r = s.rebuild().unwrap();
    assert_eq!(r.seeded_from_snapshot, None);
}

/// A folder still arriving (a segment the database exported is missing) only defers the seed
/// rebuild: nothing is recorded, and the open after it arrives rebuilds.
#[test]
fn a_seed_rebuild_waiting_for_the_folder_is_tried_again() {
    let (e, mut s) = lied_at(6, 4);
    e.poll(&mut s);
    s.close().unwrap();
    let mut segs: Vec<PathBuf> = vec![];
    let mut dirs = vec![e.dir.join(".finisher").join("segments")];
    while let Some(d) = dirs.pop() {
        for f in fs::read_dir(&d).unwrap().map(|f| f.unwrap().path()) {
            if f.is_dir() {
                dirs.push(f)
            } else {
                segs.push(f)
            }
        }
    }
    segs.sort();
    let last = segs.pop().expect("a segment");
    let aside = e.dir.join("aside.seg");
    fs::rename(&last, &aside).unwrap();
    let s = e.open("lied");
    assert!(s.last_rebuild().is_none());
    let w = seed_differs(&s).expect("still warned");
    assert_eq!(
        w.details.unwrap()["rebuild"],
        "due",
        "not recorded as failed"
    );
    s.close().unwrap();
    fs::rename(&aside, &last).unwrap();
    let s = e.open("lied");
    assert_eq!(s.last_rebuild().expect("tried again").reason, "seedDiffers");
}
