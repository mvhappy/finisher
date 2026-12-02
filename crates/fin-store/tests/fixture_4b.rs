//! The scrubbed 4B fixture opens read-only `OLD_LAYOUT` (spec §4.9.5) and holds the states
//! and stacks it was generated with (the states in model v2: `expected_v2.json`).

use crate::integration_support;

use std::path::{Path, PathBuf};

use fin_core::{Op, Project, apply_committed, upcast_snapshot};
use fin_store::{
    CherryPickReq, HistoryReq, MAIN, MergeReq, OpenOptions, ReadOnlyReason, Store,
    read_project_file,
};
use integration_support::{copy_dir, fixture_4a, fixture_4b};

#[test]
fn fixture_4b_opens_with_relocate() {
    let tmp = tempfile::tempdir().unwrap();
    let (data, folder) = fixture_4b(tmp.path());
    let opts = OpenOptions {
        relocate: true,
        ..OpenOptions::default()
    };
    let file = std::fs::read(folder.join("finisher.project.json")).unwrap();
    let store = Store::open_with(&data, &folder, opts).unwrap();
    assert_eq!(store.read_only(), Some(ReadOnlyReason::OldLayout));
    assert_eq!(
        std::fs::read(folder.join("finisher.project.json")).unwrap(),
        file,
        "never rewritten"
    );
    let expected: serde_json::Value = serde_json::from_slice(
        &std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/4b/expected.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let states = expected_v2("4b");
    let branches = states["branches"].as_object().unwrap();
    assert_eq!(
        branches.keys().collect::<Vec<_>>(),
        ["br1", "main"],
        "the fixture has main and one feature branch"
    );
    for (branch, want) in branches {
        let (rev, project) = store.snapshot(branch).unwrap();
        assert_eq!(rev, want["rev"].as_u64().unwrap(), "{branch} rev");
        assert_eq!(
            serde_json::to_value(&project).unwrap(),
            current(&want["project"]),
            "{branch} project"
        );
        let stacks = store
            .undo_stacks(branch, &fin_core::history::stack_key("fixture"))
            .unwrap();
        assert_eq!(
            serde_json::to_value(&stacks).unwrap(),
            expected["stacks"][branch],
            "{branch} stacks"
        );
    }
    // The hashes 4B's `fin` computed (pinned in `fin` by Task 6): well-formed, all distinct.
    let hashes = expected["argsHashes"].as_array().unwrap();
    assert_eq!(hashes.len(), 3);
    for h in hashes {
        let h = h["hash"].as_str().unwrap();
        assert!(h.len() == 71 && h.starts_with("blake3:"), "{h}");
    }
}

/// A fixture's `expected_v2.json`: its states (`{rev, project}`, per branch for 4B) in model
/// v2, generated once with `upcast_snapshot` from `expected.json`, reviewed by hand and frozen.
fn expected_v2(name: &str) -> serde_json::Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
        .join("expected_v2.json");
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// `(branch, {rev, project})` of a fixture's expected file, `main` alone for SP2 and 4A.
fn states(name: &str, v: &serde_json::Value) -> Vec<(String, serde_json::Value)> {
    match v.get("branches") {
        Some(b) => b
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, s)| (k.clone(), s.clone()))
            .collect(),
        None => {
            assert!(name != "4b");
            vec![("main".to_string(), v.clone())]
        }
    }
}

/// Plan 4C Task 6: every pre-4C fixture opens in model v2 with the states of its frozen
/// `expected_v2.json`, and those are the upcasts of the v1 states 4B (or earlier) recorded in
/// `expected.json`: same ids, times and assets, only shape and defaults differ.
#[test]
fn sp2_4a_4b_fixtures_open_equal_v2_goldens() {
    let tmp = tempfile::tempdir().unwrap();
    for (name, data, folder) in fixtures(tmp.path()) {
        let v1: serde_json::Value = serde_json::from_slice(
            &std::fs::read(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("tests/fixtures")
                    .join(name)
                    .join("expected.json"),
            )
            .unwrap(),
        )
        .unwrap();
        let v2 = expected_v2(name);
        let (v1, v2) = (states(name, &v1), states(name, &v2));
        assert_eq!(v1.len(), v2.len(), "{name}");
        let opts = OpenOptions {
            relocate: true,
            ..OpenOptions::default()
        };
        let store = Store::open_with(&data, &folder, opts).unwrap();
        for ((b1, old), (b2, new)) in v1.iter().zip(&v2) {
            assert_eq!(b1, b2, "{name}");
            assert_eq!(old["project"]["schemaVersion"], 1, "{name} {b1}");
            assert_eq!(new["project"]["schemaVersion"], 2, "{name} {b1}");
            assert_eq!(old["rev"], new["rev"], "{name} {b1}");
            let up = upcast_snapshot(old["project"].clone()).unwrap();
            assert_eq!(
                serde_json::to_value(&up).unwrap(),
                current(&new["project"]),
                "{name} {b1}"
            );
            let (rev, project) = store.snapshot(b1).unwrap();
            assert_eq!(rev, new["rev"].as_u64().unwrap(), "{name} {b1}");
            assert_eq!(project, up, "{name} {b1}");
            assert_eq!(
                serde_json::to_value(&project).unwrap(),
                current(&new["project"])
            );
        }
    }
}

/// The three pre-4C fixtures (`(name, server_data, folder)`), laid out in `tmp`.
fn fixtures(tmp: &Path) -> Vec<(&'static str, PathBuf, PathBuf)> {
    let sp2 = tmp.join("sp2");
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sp2"),
        &sp2,
    );
    let (d4a, f4a) = fixture_4a(&tmp.join("4a"));
    let (d4b, f4b) = fixture_4b(&tmp.join("4b"));
    vec![
        ("sp2", sp2.join("server-data"), sp2.join("folder")),
        ("4a", d4a, f4a),
        ("4b", d4b, f4b),
    ]
}

/// Every `txs` row as `(branch, seq, raw diff)` (`rev` in the sub-project 2 layout).
fn raw_diffs(db: &Path) -> Vec<(String, i64, String)> {
    let conn =
        rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    let sql = |seq: &str| format!("SELECT branch, {seq}, diff FROM txs ORDER BY branch, {seq}");
    let mut stmt = conn
        .prepare(&sql("seq"))
        .or_else(|_| conn.prepare(&sql("rev")))
        .unwrap();
    stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

/// Plan 4C Decision 5: on the SP2, 4A and 4B fixtures every row's stored diff, still v1-shaped
/// on disk, reads (upcast) as exactly what a fresh replay of its record records, and `verify`
/// agrees (`diffs_match` included). The stored diffs are not rewritten.
#[test]
fn diff_upcast_equals_replay_on_fixtures() {
    let tmp = tempfile::tempdir().unwrap();
    for (name, data, folder) in fixtures(tmp.path()) {
        let id: String = read_project_file(&folder).unwrap().id;
        let db = fin_store::db_path(&data, &id);
        let before = raw_diffs(&db);
        let shifted = before
            .iter()
            .filter(|(_, _, d)| d.contains("\"shifts\":[{"))
            .count();
        assert!(shifted > 0, "{name}: the fixture has clip edits");
        assert!(
            before.iter().all(|(_, _, d)| !d.contains("\"op\":")),
            "{name}: every stored diff is v1-shaped"
        );
        let opts = OpenOptions {
            relocate: true,
            ..OpenOptions::default()
        };
        let store = Store::open_with(&data, &folder, opts).unwrap();

        let report = store.verify();
        let check = |n: &str| report.checks.iter().find(|c| c.name == n).unwrap();
        let diffs = check("diffs_match");
        assert!(diffs.ok, "{name}: {:?}", diffs.details);
        assert_eq!(diffs.details["mismatchCount"], 0, "{name}");
        assert_eq!(diffs.details["notStored"], 0, "{name}");
        assert_eq!(diffs.details["checked"], before.len(), "{name}");
        assert!(check("replay_matches_live").ok, "{name}: {:?}", report);
        // The genesis check and every other check pass too (review of Task 6).
        assert!(report.ok, "{name}: {report:?}");

        // Through the read path too: each record of each branch's lineage, replayed in order
        // from rev 0, records the diff its row reads as.
        let rev0 = rev0(&db);
        let branches: Vec<String> = before.iter().map(|(b, _, _)| b.clone()).collect();
        let mut branches = branches;
        branches.dedup();
        for branch in branches {
            let mut project = rev0.clone();
            for c in store.ops_since(&branch, 0).unwrap() {
                let applied = apply_committed(&project, &c.tx, &c.bindings).unwrap();
                assert_eq!(applied.diff, c.diff, "{name} {branch} rev {}", c.rev);
                project = applied.project;
            }
            assert_eq!(
                project,
                store.snapshot(&branch).unwrap().1,
                "{name} {branch}"
            );
        }
        drop(store);
        assert_eq!(
            raw_diffs(&db),
            before,
            "{name}: stored diffs are never rewritten"
        );
    }
}

/// A 4B start trim (main seq 7, `c3` by 1) reads with its track, edge and content offset.
#[test]
fn fixture_4b_trim_reads_edge_and_content_offset() {
    let tmp = tempfile::tempdir().unwrap();
    let (data, folder) = fixture_4b(tmp.path());
    let opts = OpenOptions {
        relocate: true,
        ..OpenOptions::default()
    };
    let store = Store::open_with(&data, &folder, opts).unwrap();
    let rows = store.ops_since("main", 6).unwrap();
    let trim = rows.iter().find(|c| c.rev == 7).unwrap();
    assert_eq!(
        serde_json::to_value(&trim.diff).unwrap(),
        serde_json::json!({
            "changes": [{ "kind": "item", "id": "c3", "change": "updated", "op": 0,
                          "track": "t2", "edge": "start", "by": "-1" }],
            "shifts": [{ "track": "t2", "from": "12", "by": "-1", "op": 0 }]
        })
    );
    let undo = rows.iter().find(|c| c.rev == 14).unwrap();
    let ops: Vec<u32> = undo.diff.shifts.iter().map(|s| s.op).collect();
    assert_eq!(ops, [0, 1], "the undo's two removes, in op order");
}

/// The rev-0 project a database holds (upcast).
fn rev0(db: &Path) -> Project {
    let conn =
        rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    let json: String = conn
        .query_row(
            "SELECT json FROM snapshots WHERE branch = 'main' AND seq = 0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    upcast_snapshot(serde_json::from_str(&json).unwrap()).unwrap()
}

/// `branch` replayed from rev 0 through its records up to `rev`, each upcast as read.
fn replay_to(store: &Store, db: &Path, branch: &str, rev: u64) -> Project {
    let mut project = rev0(db);
    for c in store.ops_since(branch, 0).unwrap() {
        if c.rev > rev {
            break;
        }
        project = apply_committed(&project, &c.tx, &c.bindings)
            .unwrap()
            .project;
    }
    project
}

/// The 4B fixture, open read-only `OLD_LAYOUT` (spec §4.9.5), and its DB. Its records still
/// plan: undo, merge and cherry-pick dry runs read them (upcast) without the read-only check,
/// while the same writes are refused.
fn old_4b(tmp: &Path) -> (Store, PathBuf) {
    let (data, folder) = fixture_4b(tmp);
    let opts = OpenOptions {
        relocate: true,
        ..OpenOptions::default()
    };
    let store = Store::open_with(&data, &folder, opts).unwrap();
    assert_eq!(store.read_only(), Some(ReadOnlyReason::OldLayout));
    let db = fin_store::db_path(&data, &read_project_file(&folder).unwrap().id);
    (store, db)
}

fn refused_old_layout<T: std::fmt::Debug>(r: Result<T, fin_store::StoreError>) {
    let e = fin_core::CoreError::from(r.unwrap_err());
    assert_eq!(e.code, "PROJECT_READ_ONLY", "{e:?}");
    assert_eq!(e.details["reason"], "OLD_LAYOUT");
}

/// `project` with `records` applied in order.
fn apply_all(mut project: Project, records: &[fin_core::CommittedTx]) -> Project {
    for c in records {
        project = apply_committed(&project, &c.tx, &c.bindings)
            .unwrap()
            .project;
    }
    project
}

fn no_alias(ops: &[Op]) {
    assert!(ops.iter().all(|o| !o.is_alias()), "{ops:?}");
}

/// Plan 4C Task 7, re-blessed for U2 stage 1 (an old folder is read-only `OLD_LAYOUT`, so
/// its records are never undone for real): 4B's last two `main` units (its cherry-pick, then
/// the redo of its undone merge) plan as `item.*` inverses back to the state of `main` before
/// them; the real undo is refused.
#[test]
fn undo_of_4b_record_after_upgrade() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut s, db) = old_4b(tmp.path());
    let head = s.snapshot(MAIN).unwrap().1;
    let req = |id: &str, dry_run: bool, after_seq: Option<u64>| HistoryReq {
        tx_id: id.into(),
        author: "fixture".into(),
        stack: None,
        branch: MAIN.into(),
        dry_run,
        args_hash: None,
        to: None,
        after_seq,
    };
    let u1 = s.undo(req("u-4c-1", true, None)).unwrap();
    assert_eq!(u1.undone, ["01JC0000000000000000000018"], "the cherry-pick");
    no_alias(&u1.committed[0].tx.ops);
    assert_eq!(
        apply_all(head.clone(), &u1.committed),
        replay_to(&s, &db, MAIN, 15)
    );
    // Both units at once (the original undid them one by one, which needs the first undo
    // written): every unit after seq 11, in one record.
    let u2 = s.undo(req("u-4c-2", true, Some(11))).unwrap();
    assert_eq!(
        u2.undone,
        ["01JC0000000000000000000018", "01JC0000000000000000000016"],
        "the cherry-pick, then 4B's redo"
    );
    for c in &u2.committed {
        no_alias(&c.tx.ops);
    }
    assert_eq!(
        apply_all(head.clone(), &u2.committed),
        replay_to(&s, &db, MAIN, 11)
    );
    refused_old_layout(s.undo(req("u-4c-3", false, None)));
    assert_eq!(s.snapshot(MAIN).unwrap().1, head, "nothing written");
    assert!(s.verify().ok);
}

/// Plan 4C Task 7, re-blessed for U2 stage 1: the 4B branch's merge into `main` plans over
/// its 4B records (no aliases), to `main` holding the branch's items; the real merge is
/// refused. (The 4C edit the original test committed on `br1` first cannot be written into
/// an old layout; merges of current records are `merge.rs`'s.)
#[test]
fn merge_of_4b_branch_after_upgrade() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut s, _) = old_4b(tmp.path());
    let req = |id: &str, dry_run: bool| MergeReq {
        tx_id: id.into(),
        author: "fixture".into(),
        from: "br1".into(),
        into: MAIN.into(),
        skip_conflicting: false,
        dry_run,
        args_hash: None,
        include: None,
        source_up_to: None,
        source_generation: None,
    };
    let m = s.merge(req("m-4c", true)).unwrap();
    assert!(m.skipped.is_empty(), "{m:?}");
    for c in &m.committed {
        no_alias(&c.tx.ops);
    }
    refused_old_layout(s.merge(req("m-4c-2", false)));
    assert!(s.verify().ok);
}

/// Plan 4C Task 7, re-blessed for U2 stage 1: a 4B record (`main`'s insert after the fork)
/// plans as a cherry-pick onto `br1`; the real pick is refused.
#[test]
fn cherry_pick_of_4b_record_after_upgrade() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut s, _) = old_4b(tmp.path());
    let count =
        |p: &Project| -> usize { p.timelines[0].tracks.iter().map(|t| t.items.len()).sum() };
    let br1 = s.snapshot("br1").unwrap().1;
    let req = |id: &str, dry_run: bool| CherryPickReq {
        tx_id: id.into(),
        author: "fixture".into(),
        origin: "01JC0000000000000000000013".into(),
        into: "br1".into(),
        dry_run,
        args_hash: None,
    };
    let r = s.cherry_pick(req("p-4c", true)).unwrap();
    assert_eq!(r.committed.len(), 1);
    let names: Vec<&str> = r.committed[0].tx.ops.iter().map(Op::name).collect();
    assert_eq!(names, ["item.insert"]);
    assert_eq!(
        count(&apply_all(br1.clone(), &r.committed)),
        count(&br1) + 1
    );
    refused_old_layout(s.cherry_pick(req("p-4c-2", false)));
    assert_eq!(s.snapshot("br1").unwrap().1, br1, "nothing written");
    assert!(s.verify().ok);
}

/// Plan 4C Task 7: every pre-4C fixture's records, upcast and replayed from rev 0, give the
/// frozen v2 goldens; the 4A and 4B folders (which hold segments) rebuild from the folder
/// alone to the same states. (The SP2 fixture has no folder segments: its database is the
/// only copy of its history.)
#[test]
fn replay_of_upcast_records_equals_v2_golden() {
    let tmp = tempfile::tempdir().unwrap();
    for (name, data, folder) in fixtures(tmp.path()) {
        let golden = expected_v2(name);
        let opts = || OpenOptions {
            relocate: true,
            ..OpenOptions::default()
        };
        let store = Store::open_with(&data, &folder, opts()).unwrap();
        let db = fin_store::db_path(&data, &read_project_file(&folder).unwrap().id);
        for (branch, want) in states(name, &golden) {
            let rev = want["rev"].as_u64().unwrap();
            let replayed = replay_to(&store, &db, &branch, rev);
            assert_eq!(
                serde_json::to_value(&replayed).unwrap(),
                current(&want["project"]),
                "{name} {branch}"
            );
        }
        drop(store);
        if name == "sp2" {
            continue;
        }
        std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
        let store = Store::open_with(&data, &folder, opts()).unwrap();
        let report = store.last_rebuild().expect("rebuilt at open").clone();
        assert!(report.verify.ok, "{name}: {:?}", report.verify);
        for (branch, want) in states(name, &golden) {
            let (rev, project) = store.snapshot(&branch).unwrap();
            assert_eq!(rev, want["rev"].as_u64().unwrap(), "{name} {branch}");
            assert_eq!(
                serde_json::to_value(&project).unwrap(),
                current(&want["project"]),
                "{name} {branch}"
            );
        }
    }
}

/// A v2 golden project as this Finisher reads it: upcast to the current model (the fixtures
/// stay as written; spec §5.12.2).
fn current(v: &serde_json::Value) -> serde_json::Value {
    serde_json::to_value(fin_core::upcast_snapshot(v.clone()).unwrap()).unwrap()
}
