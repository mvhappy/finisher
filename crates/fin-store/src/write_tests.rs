//! `Store::write`: dedupe, dry runs on a follower, rollback on failure, several records in one
//! transaction.

use std::collections::BTreeMap;

use fin_core::{Diff, Link, Op, Rational, SCHEMA_VERSION, Tx, VideoInfo, apply_tx};
use rusqlite::params;

use crate::db::Counters;
use crate::write::{Draft, WriteCtx};
use crate::{MAIN, ReadOnlyReason, Store, StoreError, TxStatus};

fn secs(n: i64) -> Rational {
    Rational::from_int(n)
}

fn tx(id: &str, base_rev: u64, ops: Vec<Op>) -> Tx {
    Tx {
        tx_id: id.into(),
        author: "test".into(),
        branch: MAIN.into(),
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

fn asset() -> Op {
    fin_core::AssetAdd::media(
        "$a",
        fin_core::AssetLocation::project("media/a.mov"),
        secs(60),
        Some(VideoInfo {
            width: 1920,
            height: 1080,
            rate: secs(30),
            display: None,
            rotation: None,
            pixel_aspect: None,
        }),
        None,
        "fp2:5aef96240bca5582e6fd0468879a26863d81d1c1fb602def55926ef33ec8bb1f",
    )
    .into()
}

fn insert(asset: &str, id: &str, at: i64, duration: i64) -> Op {
    fin_core::ItemInsert {
        id: id.into(),
        track: "t1".into(),
        at: secs(at),
        duration: secs(duration),
        mode: fin_core::InsertMode::Ripple,
        body: fin_core::ItemBody::Clip {
            asset: asset.into(),
            source_in: secs(0),
            speed: fin_core::Rational::from_int(1),
        },
    }
    .into()
}

/// A fresh edit at the head of main, as a draft (ids from the counters in the transaction).
fn edit(ctx: &mut WriteCtx<'_>, id: &str, ops: Vec<Op>) -> Result<Draft, StoreError> {
    let txn = ctx.txn;
    let head = ctx.head(MAIN)?;
    let intent = tx(id, head.rev, ops);
    let mut ids = Counters::load(txn)?;
    let applied = apply_tx(&head.project, &intent, &mut ids)?;
    ids.save(txn)?;
    Ok(Draft {
        branch: MAIN.into(),
        link: Link::Edit,
        intent,
        inverse: applied.inverse,
        bindings: applied.bindings,
        diff: applied.diff,
        project: applied.project,
    })
}

/// A checkpoint record at the head of main (no ops).
fn checkpoint(ctx: &mut WriteCtx<'_>, id: &str, name: &str) -> Result<Draft, StoreError> {
    let head = ctx.head(MAIN)?;
    Ok(Draft {
        branch: MAIN.into(),
        link: Link::Checkpoint {
            name: name.into(),
            recovers: None,
        },
        intent: tx(id, head.rev, vec![]),
        inverse: vec![],
        bindings: BTreeMap::new(),
        diff: Diff::default(),
        project: head.project.clone(),
    })
}

/// `(txs, record_links, id counters of the store's tag, snapshots)` row dumps.
fn rows(s: &Store) -> (i64, i64, Vec<(String, i64)>, i64) {
    let count = |sql: &str| s.conn.query_row(sql, [], |r| r.get(0)).unwrap();
    let mut stmt = s
        .conn
        .prepare("SELECT kind, next FROM id_counters WHERE tag = ?1 ORDER BY kind")
        .unwrap();
    let ids = stmt
        .query_map([tag(s)], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    (
        count("SELECT COUNT(*) FROM txs"),
        count("SELECT COUNT(*) FROM record_links"),
        ids,
        count("SELECT COUNT(*) FROM snapshots"),
    )
}

/// `id` as `s` mints it (`a1` → `a1_<tag>`, spec 4 §4.9.1): the tag is random per project and
/// server. Genesis ids (`t1`, `t2`, `tl1`) stay bare, so pass only ids the store allocates.
fn tg(s: &Store, id: &str) -> String {
    format!("{id}_{}", tag(s))
}

/// The tag `s` mints under: its namespace, or the one its first claim takes.
fn tag(s: &Store) -> String {
    s.namespace().map_or_else(
        || fin_core::ids::device_tag(s.project_id(), s.server_id(), 0),
        |(_, t)| t,
    )
}

fn store() -> (tempfile::TempDir, Store) {
    let tmp = tempfile::tempdir().unwrap();
    let (data, dir) = (tmp.path().join("data"), tmp.path().join("p"));
    let mut s = Store::create(&data, &dir, "Demo", secs(30), None).unwrap();
    s.commit(tx("m1", 0, vec![asset()])).unwrap();
    let a1 = tg(&s, "a1");
    s.commit(tx("m2", 1, vec![insert(&a1, "$c", 0, 5)]))
        .unwrap();
    (tmp, s)
}

#[test]
fn write_dry_run_on_follower_plans_and_rolls_back() {
    let (tmp, mut a) = store();
    let mut b = Store::open(&tmp.path().join("data"), &tmp.path().join("p")).unwrap();
    // Leases are acquired on demand (U2 stage 3 Task 6): an attempt finds `main` held.
    assert!(!b.acquire_for_test(MAIN));
    assert_eq!(b.read_only_for(MAIN), Some(ReadOnlyReason::LeaseHeld));
    let before = rows(&b);
    let (a1, c2) = (tg(&b, "a1"), tg(&b, "c2"));
    let stale = tx("dry", 1, vec![insert(&a1, "$y", 0, 2)]);
    assert_eq!(
        b.commit(stale.clone()).unwrap_err().code(),
        "PROJECT_READ_ONLY"
    );

    // A dry run plans the commit on the follower (rebased over rev 2) and writes nothing.
    let planned = b.commit_in(stale, None, true).unwrap();
    assert_eq!((planned.rev, planned.tx.base_rev), (3, 2));
    assert_eq!(planned.bindings["$y"], c2);
    assert_eq!(rows(&b), before);
    assert_eq!(b.tx_status("dry").unwrap(), TxStatus::Unknown);
    assert_eq!(
        b.heads.borrow()[MAIN].rev,
        2,
        "the cached head is untouched"
    );
    assert_eq!(b.snapshot(MAIN).unwrap(), a.snapshot(MAIN).unwrap());

    // `write` itself: no epoch, the link comes back, several records stage on one head.
    let out = b
        .write("dry-cp", true, &[], |ctx| {
            assert!(ctx.dry_run);
            assert!(!ctx.leased);
            let d = edit(ctx, "dry-cp", vec![insert(&a1, "$z", 0, 1)])?;
            let first = ctx.append(d)?;
            let d = checkpoint(ctx, "dry-cp-2", "before")?;
            Ok((first, ctx.append(d)?))
        })
        .unwrap()
        .unwrap();
    assert_eq!((out.0.rev, out.1.rev), (3, 4));
    assert_eq!(out.0.link, None);
    assert_eq!(
        out.1.link.as_deref(),
        Some(&Link::Checkpoint {
            name: "before".into(),
            recovers: None,
        })
    );
    assert_eq!(rows(&b), before);
    assert_eq!(b.head(MAIN), 2);

    // Nothing was consumed: the leader's next commit binds the ids the dry runs did.
    let real = a
        .commit(tx("real", 2, vec![insert(&a1, "$z", 5, 1)]))
        .unwrap();
    assert_eq!(real.bindings["$z"], c2);
    // A dry run of a committed tx id is deduped without running.
    assert!(
        b.write("real", true, &[], |_| -> Result<(), StoreError> {
            panic!("deduped")
        })
        .unwrap()
        .is_none()
    );
}

#[test]
fn write_failure_after_apply_rolls_back() {
    let (_tmp, mut s) = store();
    let a1 = tg(&s, "a1");
    let before = (s.snapshot(MAIN).unwrap(), rows(&s));
    s.fail_next_commit_after_apply();
    // A dry run leaves the hook for the next real write.
    s.commit_in(tx("dry", 2, vec![insert(&a1, "$x", 5, 1)]), None, true)
        .unwrap();
    let err = s
        .write("pair-1", false, &[MAIN], |ctx| {
            let d = edit(ctx, "pair-1", vec![insert(&a1, "$x", 5, 1)])?;
            ctx.append(d)?;
            let d = checkpoint(ctx, "pair-2", "cp")?;
            ctx.append(d)
        })
        .unwrap_err();
    assert_eq!(err.code(), "TEST_FAULT");
    assert_eq!((s.snapshot(MAIN).unwrap(), rows(&s)), before);
    assert_eq!(s.heads.borrow()[MAIN].rev, 2);

    // Without the fault both land, chained, and the staged head is adopted.
    let epoch = s.lease().unwrap().epoch();
    let (first, second) = s
        .write("pair-1", false, &[MAIN], |ctx| {
            assert_eq!(ctx.epoch_of(MAIN)?, epoch);
            let d = edit(ctx, "pair-1", vec![insert(&a1, "$x", 5, 1)])?;
            let first = ctx.append(d)?;
            assert_eq!(ctx.head(MAIN)?.rev, 3);
            let d = checkpoint(ctx, "pair-2", "cp")?;
            Ok((first, ctx.append(d)?))
        })
        .unwrap()
        .unwrap();
    assert_eq!((first.rev, second.rev), (3, 4));
    let hash_of = |seq: i64, col: &str| -> Option<String> {
        s.conn
            .query_row(
                &format!("SELECT {col} FROM txs WHERE branch = 'main' AND seq = ?1"),
                params![seq],
                |r| r.get(0),
            )
            .unwrap()
    };
    assert_eq!(hash_of(4, "parent_hash"), hash_of(3, "tx_hash"));
    let cached = s.heads.borrow()[MAIN].clone();
    assert_eq!((cached.rev, cached.tip.clone()), (4, hash_of(4, "tx_hash")));
    let mut fresh = std::collections::HashMap::new();
    crate::refresh(&s.conn, &mut fresh, MAIN).unwrap();
    assert_eq!(fresh[MAIN].project, cached.project);
    // The checkpoint keeps its link when read back (Task 12 relies on it).
    let read = s.ops_since(MAIN, 3).unwrap();
    assert_eq!(read, vec![second]);
    // A retry of the first tx id is deduped.
    assert!(
        s.write("pair-1", false, &[], |_| -> Result<(), StoreError> {
            panic!("deduped")
        })
        .unwrap()
        .is_none()
    );
}

/// A dry run takes the write lock up front (IMMEDIATE), so a leader committing beside a
/// follower's dry run waits for it instead of failing the dry run's first write.
#[test]
fn dry_run_holds_the_write_lock_from_the_start() {
    let (_tmp, mut s) = store();
    let a1 = tg(&s, "a1");
    let path = s.db_path().to_path_buf();
    let other = rusqlite::Connection::open(&path).unwrap();
    other.busy_timeout(std::time::Duration::ZERO).unwrap();
    let planned = s
        .write("dry", true, &[], |ctx| {
            let _ = ctx.head(MAIN)?;
            // Another connection cannot start a write while the dry run plans.
            let err = other.execute_batch("BEGIN IMMEDIATE").unwrap_err();
            assert!(err.to_string().contains("locked"), "{err}");
            let d = edit(ctx, "dry", vec![insert(&a1, "$x", 5, 1)])?;
            ctx.append(d)
        })
        .unwrap()
        .unwrap();
    assert_eq!(planned.rev, 3);
    // Released after the rollback.
    other.execute_batch("BEGIN IMMEDIATE; ROLLBACK").unwrap();
}

/// Rows written through the transaction before any append (ids, Task 8's index row and fork
/// snapshot) are uncommitted: heads read after them never reach the shared cache.
#[test]
fn heads_after_uncommitted_rows_stay_out_of_the_cache() {
    let (_tmp, mut s) = store();
    let main_before = s.heads.borrow()[MAIN].clone();
    let (_, at_head) = s.snapshot(MAIN).unwrap();
    let head = s
        .write("dry-branch", true, &[], |ctx| {
            ctx.txn.execute(
                "INSERT INTO branches VALUES ('br1', 'br1', 'main', 2, NULL, NULL, 't', 0, NULL, 0, 0, 0)",
                [],
            )?;
            db_snapshot(ctx, "br1", 2, &at_head)?;
            // Main's cached head is still current in the transaction: used as it is.
            assert_eq!(ctx.head(MAIN)?.rev, 2);
            Ok(ctx.head("br1")?.clone())
        })
        .unwrap()
        .unwrap();
    assert_eq!((head.rev, head.project), (2, at_head));
    let cache = s.heads.borrow();
    assert!(!cache.contains_key("br1"), "uncommitted branch head cached");
    assert_eq!(cache[MAIN].tip, main_before.tip);
}

fn db_snapshot(
    ctx: &mut WriteCtx<'_>,
    branch: &str,
    seq: u64,
    p: &fin_core::Project,
) -> Result<(), StoreError> {
    crate::db::insert_snapshot(ctx.txn, branch, seq, p).map(drop)
}

/// The note is the last write's: a retry loop that is deduped, then writes again (its record
/// gone, rewound by an import between the two reads) reports `Written`.
#[test]
fn retry_loop_reports_last_write() {
    use crate::WriteOutcome;
    let (_tmp, mut s) = store();
    let deduped = s.write("m2", false, &[], |_| -> Result<(), StoreError> {
        panic!("deduped")
    });
    assert!(deduped.unwrap().is_none());
    assert_eq!(s.write_outcome, Some(WriteOutcome::Deduped));
    s.conn
        .execute("DELETE FROM txs WHERE tx_id = 'm2'", [])
        .unwrap();
    s.write("m2", false, &[], |_| Ok(())).unwrap().unwrap();
    assert_eq!(s.take_write_outcome(), Some(WriteOutcome::Written));
    let err = s.write("t9", false, &[], |_| -> Result<(), StoreError> {
        Err(fin_core::CoreError::new("TEST_FAULT", "x").into())
    });
    assert!(err.is_err());
    assert_eq!(s.take_write_outcome(), None);
}

#[test]
fn a_dry_run_edit_under_a_checkpoints_key_is_idem_key_reused() {
    // D3's kind (#340) on the dry-run path too: the plan of an edit never answers another
    // kind's record as its commit.
    let (_tmp, mut s) = store();
    let a1 = tg(&s, "a1");
    s.write("cp-key", false, &[], |ctx| {
        let d = checkpoint(ctx, "cp-key", "cp")?;
        ctx.append(d)
    })
    .unwrap();
    let e: fin_core::CoreError = s
        .commit_in(tx("cp-key", 2, vec![insert(&a1, "$x", 5, 1)]), None, true)
        .unwrap_err()
        .into();
    assert_eq!(e.code, "IDEM_KEY_REUSED", "{e:?}");
    assert_eq!(e.details["kind"], "checkpoint", "{e:?}");
}

/// Second review of batch 1, blocker 2: once a write has changed rows, a warm branch it reads
/// next still has its partial mark derived again when another connection wrote since (a
/// newer snapshot as its head's basis: the fork snapshot at 2, below its own `branch` record
/// at 3), so the write is refused there.
#[test]
fn a_write_past_its_first_append_sees_another_connections_mark() {
    let (_tmp, mut s) = store();
    let br = s
        .create_branch(crate::BranchCreate {
            tx_id: "mk".into(),
            author: "test".into(),
            name: Some("try".into()),
            from: MAIN.into(),
            at: None,
            dry_run: false,
            args_hash: None,
        })
        .unwrap()
        .branch
        .id;
    let (rev, state) = s.snapshot(&br).unwrap();
    assert_eq!(rev, 3);
    let mut v = serde_json::to_value(&state).unwrap();
    v["schemaVersion"] = (SCHEMA_VERSION + 1).into();
    v["minModelSchemaVersion"] = SCHEMA_VERSION.into();
    v["novel"] = serde_json::json!({ "x": 1 });
    let other = rusqlite::Connection::open(s.db_path()).unwrap();
    other
        .execute(
            "UPDATE snapshots SET json = ?1 WHERE branch = ?2 AND seq = 2",
            params![v.to_string(), br],
        )
        .unwrap();
    let a1 = tg(&s, "a1");
    let head = s.head(MAIN);
    let err = s
        .write("w1", false, &[], |ctx| {
            let d = edit(ctx, "w1", vec![insert(&a1, "$x", 5, 1)])?;
            ctx.append(d)?;
            ctx.refuse_partial(&br)
        })
        .unwrap_err();
    assert_eq!(err.code(), "NEWER_FORMAT");
    // Third review of batch 1: the append before the refusal is rolled back with it.
    assert_eq!(s.head(MAIN), head);
    assert_eq!(s.tx_status("w1").unwrap(), TxStatus::Unknown);
}

/// Second review of batch 1, blocker 5: a write's own append keeps the head's partial
/// watermark, so the next edit on the same connection runs no lineage scan.
#[test]
fn an_own_append_runs_no_lineage_scan() {
    let (_tmp, mut s) = store();
    let a1 = tg(&s, "a1");
    s.commit(tx("m3", 2, vec![insert(&a1, "$x", 5, 1)]))
        .unwrap();
    let before = crate::partial::scans();
    s.commit(tx("m4", 3, vec![insert(&a1, "$y", 6, 1)]))
        .unwrap();
    s.commit(tx("m5", 4, vec![insert(&a1, "$z", 7, 1)]))
        .unwrap();
    assert_eq!(s.head(MAIN), 5);
    assert_eq!(crate::partial::scans(), before);
}

/// Fourth review of batch 1 (finding 8): on a project with nothing above this model version,
/// the partial mark (compaction's `.fsnap` check, a diffs fill, a fork during an import) is
/// two index probes and one snapshot row's JSON: no head is built, no row of `txs` is read.
#[test]
fn the_mark_of_an_ordinary_branch_builds_nothing() {
    let (_tmp, mut s) = store();
    let a1 = tg(&s, "a1");
    s.commit(tx("m3", 2, vec![insert(&a1, "$x", 5, 1)]))
        .unwrap();
    let (before, replays) = (crate::partial::scans(), crate::db::replays_for_test());
    for seq in [1, 3] {
        assert_eq!(crate::partial::mark_at(&s.conn, MAIN, seq).unwrap(), None);
    }
    assert_eq!(crate::partial::scans(), before, "no head built");
    assert_eq!(crate::db::replays_for_test(), replays, "no state built");
    let plan: Vec<String> = s
        .conn
        .prepare(&format!(
            "EXPLAIN QUERY PLAN {}",
            crate::partial::NEWER_PROBE
        ))
        .unwrap()
        .query_map(rusqlite::params![MAIN, 0, i64::MAX, 9], |r| {
            r.get::<_, String>(3)
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert!(
        plan.iter()
            .any(|p| p.contains("USING COVERING INDEX txs_newer")),
        "{plan:?}"
    );
}

/// Fifth review of batch 1 (O1, O2): whether a snapshot row is plain is read from its kind
/// columns through `snapshots_kind`, never its JSON: every row the store writes has them, a
/// row whose JSON is updated in place has them cleared (and is read from its JSON again).
#[test]
fn a_snapshot_rows_kind_is_read_from_the_index() {
    let (_tmp, s) = store();
    let kind = |seq: i64| -> (Option<i64>, Option<i64>) {
        s.conn
            .query_row(
                "SELECT model_version, partial FROM snapshots WHERE branch = ?1 AND seq = ?2",
                rusqlite::params![MAIN, seq],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap()
    };
    assert_eq!(
        kind(0),
        (Some(i64::from(fin_core::SCHEMA_VERSION)), Some(0))
    );
    for sql in [
        crate::basis::unplain_probe(),
        format!(
            "SELECT seq, {} FROM snapshots WHERE branch = ?1 AND seq >= ?2 AND seq <= ?3",
            crate::db::PLAIN_SNAPSHOT
        ),
    ] {
        let plan: Vec<String> = s
            .conn
            .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
            .unwrap()
            .query_map(rusqlite::params![MAIN, 0, i64::MAX, 9], |r| {
                r.get::<_, String>(3)
            })
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert!(
            plan.iter().any(|p| p.contains("INDEX snapshots_kind")),
            "{plan:?}"
        );
    }
    s.conn
        .execute(
            "UPDATE snapshots SET json = json WHERE branch = ?1 AND seq = 0",
            [MAIN],
        )
        .unwrap();
    assert_eq!(kind(0), (None, None));
}

/// A write whose `f` met its branch's lease refusal (spec 4 §4.9.3) and caught it is still
/// refused, never a silent success.
#[test]
fn a_caught_held_back_refusal_still_refuses() {
    let (tmp, _a) = store();
    let mut b = Store::open(&tmp.path().join("data"), &tmp.path().join("p")).unwrap();
    // Leases are acquired on demand (U2 stage 3 Task 6): an attempt finds `main` held.
    assert!(!b.acquire_for_test(MAIN));
    assert_eq!(b.read_only_for(MAIN), Some(ReadOnlyReason::LeaseHeld));
    let err = b
        .write("caught", false, &[MAIN], |ctx| {
            assert!(ctx.refuse_lease(MAIN).is_err(), "the lease's refusal");
            Ok(())
        })
        .unwrap_err();
    assert_eq!(err.code(), "PROJECT_READ_ONLY");
    assert_eq!(b.take_write_outcome(), None);
}
