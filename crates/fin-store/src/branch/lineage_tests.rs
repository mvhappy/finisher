//! Lineage reads over hand-made index rows (Task 8 writes them from `branch` records).

use std::collections::HashMap;

use fin_core::{Edge, Op, Rational, SCHEMA_VERSION, Tx, VideoInfo};
use rusqlite::{Connection, params};

use super::*;
use crate::{MAIN, Store};

fn secs(n: i64) -> Rational {
    Rational::from_int(n)
}

pub(super) fn tx(id: &str, branch: &str, base_rev: u64, ops: Vec<Op>) -> Tx {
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

pub(super) fn asset() -> Op {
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

pub(super) fn insert(asset: &str, id: &str, at: i64, duration: i64) -> Op {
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

/// `id` as `s` mints it (`a1` → `a1_<tag>`, spec 4 §4.9.1): the tag is random per project and
/// server. Genesis ids (`t1`, `t2`, `tl1`) stay bare, so pass only ids the store allocates.
pub(super) fn tg(s: &Store, id: &str) -> String {
    let tag = s.namespace().map_or_else(
        || fin_core::ids::device_tag(s.project_id(), s.server_id(), 0),
        |(_, t)| t,
    );
    format!("{id}_{tag}")
}

pub(super) fn store() -> (tempfile::TempDir, Store) {
    let tmp = tempfile::tempdir().unwrap();
    let (data, dir) = (tmp.path().join("data"), tmp.path().join("p"));
    let s = Store::create(&data, &dir, "Demo", secs(30), None).unwrap();
    (tmp, s)
}

/// Main with the asset (rev 1) and `n - 1` one-second inserts at the start (revs 2..=n).
pub(super) fn main_with(s: &mut Store, n: u64) {
    s.commit(tx("m1", MAIN, 0, vec![asset()])).unwrap();
    let a1 = tg(s, "a1");
    for i in 2..=n {
        let id = format!("m{i}");
        s.commit(tx(&id, MAIN, i - 1, vec![insert(&a1, "$c", 0, 1)]))
            .unwrap();
    }
}

/// An index row for `id` forking from `parent` at `fork_seq`, and the parent's state there as
/// its snapshot (Decision 14). Returns the fork hash.
pub(super) fn fork(conn: &Connection, id: &str, parent: &str, fork_seq: u64) -> Option<String> {
    let fork_hash = hash_at(conn, parent, fork_seq).unwrap();
    conn.execute(
        "INSERT INTO branches VALUES (?1, ?1, ?2, ?3, ?4, NULL, 'test', 0, NULL, 0, 0, 0)",
        params![id, parent, fork_seq as i64, fork_hash],
    )
    .unwrap();
    let state = state_at(conn, parent, fork_seq).unwrap();
    db::insert_snapshot(conn, id, fork_seq, &state).unwrap();
    fork_hash
}

fn seg(branch: &str, after: u64, through: Option<u64>, fork_hash: Option<String>) -> LineageSeg {
    LineageSeg {
        branch: branch.into(),
        after,
        through,
        fork_hash,
    }
}

/// Rewinding from the head and replaying from a snapshot give the same state at every rev.
#[test]
fn rewind_from_head_equals_replay() {
    let (_tmp, mut s) = store();
    let (a1, c1, c2, c3) = (tg(&s, "a1"), tg(&s, "c1"), tg(&s, "c2"), tg(&s, "c3"));
    let edits = vec![
        vec![asset()],
        vec![insert(&a1, "$c", 0, 5), insert(&a1, "$d", 5, 3)],
        vec![
            fin_core::ItemTrim {
                item: c1.clone(),
                edge: Edge::Start,
                delta: secs(1),
                mode: fin_core::TrimMode::Ripple,
                alone: false,
            }
            .into(),
        ],
        vec![
            fin_core::ItemDelete {
                item: c2.clone(),
                mode: fin_core::DeleteMode::Ripple,
            }
            .into(),
        ],
        vec![insert(&a1, "$e", 0, 2)],
        vec![
            fin_core::ItemTrim {
                item: c3.clone(),
                edge: Edge::End,
                delta: secs(4),
                mode: fin_core::TrimMode::Ripple,
                alone: false,
            }
            .into(),
        ],
    ];
    for (i, ops) in edits.into_iter().enumerate() {
        s.commit(tx(&format!("tx-{i}"), MAIN, i as u64, ops))
            .unwrap();
    }
    let (head_rev, head) = s.snapshot(MAIN).unwrap();
    let segs = lineage(&s.conn, MAIN).unwrap();
    for seq in 0..=head_rev {
        let replayed = state_at(&s.conn, MAIN, seq).unwrap();
        let rewound = rewind_to(&s.conn, &segs, seq, head_rev, &head).unwrap();
        assert_eq!(rewound.as_ref(), Some(&replayed), "seq {seq}");
        let near = state_near_head(&s.conn, MAIN, seq, head_rev, &head).unwrap();
        assert_eq!(near, replayed, "seq {seq}");
    }
    // Rows that do not reach the given head are not rewound.
    assert_eq!(
        rewind_to(&s.conn, &segs, 2, head_rev + 1, &head).unwrap(),
        None
    );
}

/// At its fork a branch's tip is the fork hash (it has no row there), so `refresh` keeps its
/// cache and the first record links to it.
#[test]
fn refresh_tip_falls_back_to_fork_hash() {
    let (_tmp, mut s) = store();
    main_with(&mut s, 3);
    let fork_hash = fork(&s.conn, "br1", MAIN, 2);
    assert!(fork_hash.is_some());
    let mut heads = HashMap::new();
    crate::refresh(&s.conn, &mut heads, "br1").unwrap();
    let head = heads["br1"].clone();
    assert_eq!((head.rev, head.tip.clone()), (2, fork_hash.clone()));
    assert_eq!(head.project, state_at(&s.conn, MAIN, 2).unwrap());
    assert_eq!(tip_hash(&s.conn, "br1").unwrap(), fork_hash);
    // The cached head is still valid: refresh keeps it (same tip, no reload).
    heads.get_mut("br1").unwrap().project.timelines[0]
        .tracks
        .clear();
    crate::refresh(&s.conn, &mut heads, "br1").unwrap();
    assert!(heads["br1"].project.timelines[0].tracks.is_empty());
    // Main itself is unchanged by the fallback.
    assert_eq!(
        tip_hash(&s.conn, MAIN).unwrap(),
        hash_at(&s.conn, MAIN, 3).unwrap()
    );
    // A branch forked at 0 has no fork hash.
    assert_eq!(fork(&s.conn, "br2", MAIN, 0), None);
    assert_eq!(tip_hash(&s.conn, "br2").unwrap(), None);
}

#[test]
fn lineage_walks_parents_and_clamps_to_the_lowest_fork() {
    let (_tmp, mut s) = store();
    main_with(&mut s, 5);
    assert_eq!(
        lineage(&s.conn, MAIN).unwrap(),
        vec![seg(MAIN, 0, None, None)]
    );
    let h4 = fork(&s.conn, "br1", MAIN, 4);
    // br2 forks from br1 below br1's own fork: main's records through 2 only.
    let h2 = fork(&s.conn, "br2", "br1", 2);
    assert_eq!(h2, hash_at(&s.conn, MAIN, 2).unwrap());
    assert_eq!(
        lineage(&s.conn, "br2").unwrap(),
        vec![
            seg("br2", 2, None, h2.clone()),
            seg("br1", 4, Some(2), h4.clone()),
            seg(MAIN, 0, Some(2), None),
        ]
    );
    assert_eq!(hash_at(&s.conn, "br2", 2).unwrap(), h2);
    assert_eq!(hash_at(&s.conn, "br2", 3).unwrap(), None);
    assert_eq!(
        state_at(&s.conn, "br2", 1).unwrap(),
        state_at(&s.conn, MAIN, 1).unwrap()
    );
    // An unknown branch is a root of its own; a cycle is damage.
    assert_eq!(
        lineage(&s.conn, "x").unwrap(),
        vec![seg("x", 0, None, None)]
    );
    for (id, parent) in [("br8", "br9"), ("br9", "br8")] {
        s.conn
            .execute(
                "INSERT INTO branches VALUES (?1, ?1, ?2, 1, 'h', NULL, 't', 0, NULL, 0, 0, 0)",
                params![id, parent],
            )
            .unwrap();
    }
    assert_eq!(lineage(&s.conn, "br8").unwrap_err().code(), "DB_ERROR");
}

/// Below the fork: the parent's states and hashes; at it: the fork hash; above it: only the
/// branch's own rows (never the parent's later ones).
#[test]
fn reads_below_fork_read_the_parent() {
    let (_tmp, mut s) = store();
    main_with(&mut s, 4);
    let a1 = tg(&s, "a1");
    let fork_hash = fork(&s.conn, "br1", MAIN, 2);
    for seq in 0..=2 {
        assert_eq!(
            state_at(&s.conn, "br1", seq).unwrap(),
            state_at(&s.conn, MAIN, seq).unwrap(),
            "seq {seq}"
        );
    }
    assert_eq!(hash_at(&s.conn, "br1", 0).unwrap(), None);
    assert_eq!(
        hash_at(&s.conn, "br1", 1).unwrap(),
        hash_at(&s.conn, MAIN, 1).unwrap()
    );
    assert_eq!(hash_at(&s.conn, "br1", 2).unwrap(), fork_hash);
    assert_eq!(hash_at(&s.conn, "br1", 3).unwrap(), None);
    assert!(records_since(&s.conn, "br1", 2).unwrap().is_empty());

    s.commit(tx("b3", "br1", 2, vec![insert(&a1, "$e", 0, 3)]))
        .unwrap();
    s.commit(tx("b4", "br1", 3, vec![insert(&a1, "$f", 0, 4)]))
        .unwrap();
    let since = records_since(&s.conn, "br1", 0).unwrap();
    let ids: Vec<(&str, &str)> = since
        .iter()
        .map(|c| (c.tx.branch.as_str(), c.tx.tx_id.as_str()))
        .collect();
    assert_eq!(
        ids,
        [(MAIN, "m1"), (MAIN, "m2"), ("br1", "b3"), ("br1", "b4")]
    );
    assert_ne!(
        state_at(&s.conn, "br1", 3).unwrap(),
        state_at(&s.conn, MAIN, 3).unwrap()
    );
    // Rewinding from br1's head through its own records and then main's agrees with replay.
    let (head_rev, head) = s.snapshot("br1").unwrap();
    let segs = lineage(&s.conn, "br1").unwrap();
    for seq in 0..=head_rev {
        let rewound = rewind_to(&s.conn, &segs, seq, head_rev, &head).unwrap();
        assert_eq!(
            rewound,
            Some(state_at(&s.conn, "br1", seq).unwrap()),
            "seq {seq}"
        );
    }
}

/// `records_since` fills pending diffs per branch of the lineage, only where it reads.
#[test]
fn records_since_fills_pending_ancestor_diffs() {
    let (_tmp, mut s) = store();
    main_with(&mut s, 3);
    let a1 = tg(&s, "a1");
    fork(&s.conn, "br1", MAIN, 2);
    s.commit(tx("b3", "br1", 2, vec![insert(&a1, "$e", 0, 3)]))
        .unwrap();
    let full = records_since(&s.conn, "br1", 0).unwrap();
    for (branch, through) in [(MAIN, 3), ("br1", 3)] {
        s.conn
            .execute(
                "UPDATE txs SET diff = 'null' WHERE branch = ?1 AND seq <= ?2",
                params![branch, through],
            )
            .unwrap();
        crate::diffs::set_pending(&s.conn, branch, through).unwrap();
    }
    // From the fork up: br1's own diffs are filled (from its fork snapshot), main's are not.
    assert_eq!(
        records_since(&s.conn, "br1", 2).unwrap(),
        full[2..].to_vec()
    );
    assert_eq!(crate::diffs::pending(&s.conn, "br1").unwrap(), None);
    assert_eq!(crate::diffs::pending(&s.conn, MAIN).unwrap(), Some(3));
    assert_eq!(records_since(&s.conn, "br1", 0).unwrap(), full);
    assert_eq!(crate::diffs::pending(&s.conn, MAIN).unwrap(), None);
    let nulls: i64 = s
        .conn
        .query_row("SELECT COUNT(*) FROM txs WHERE diff = 'null'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(nulls, 0);
}

/// A child seeded at its fork seq (a rebuild from a folder snapshot there) has no rows to
/// replay: the fill keeps its fork snapshot, its start.
#[test]
fn fill_at_the_fork_keeps_the_fork_snapshot() {
    let (_tmp, mut s) = store();
    main_with(&mut s, 3);
    fork(&s.conn, "br1", MAIN, 2);
    crate::diffs::set_pending(&s.conn, "br1", 2).unwrap();
    crate::diffs::fill(&s.conn, "br1").unwrap();
    assert_eq!(crate::diffs::pending(&s.conn, "br1").unwrap(), None);
    assert!(db::snapshot_at(&s.conn, "br1", 2).unwrap().is_some());
    let mut heads = HashMap::new();
    crate::refresh(&s.conn, &mut heads, "br1").unwrap();
    assert_eq!(heads["br1"].rev, 2);
}

/// A parent that does not reach the fork is damage, not a shorter history.
#[test]
fn parent_short_of_the_fork_is_db_error() {
    let (_tmp, mut s) = store();
    main_with(&mut s, 3);
    let (_, head) = s.snapshot(MAIN).unwrap();
    s.conn
        .execute(
            "INSERT INTO branches VALUES ('br1', 'br1', 'main', 5, 'h5', NULL, 't', 0, NULL, 0, 0, 0)",
            [],
        )
        .unwrap();
    db::insert_snapshot(&s.conn, "br1", 5, &head).unwrap();
    for err in [
        state_at(&s.conn, "br1", 4).unwrap_err(),
        records_since(&s.conn, "br1", 0).unwrap_err(),
    ] {
        let e = fin_core::CoreError::from(err);
        assert_eq!(
            (e.code.as_str(), &e.details["seq"]),
            ("DB_ERROR", &serde_json::json!(4))
        );
    }
    // At and above the fork the branch's own rows are read.
    assert!(records_since(&s.conn, "br1", 5).unwrap().is_empty());
    assert_eq!(state_at(&s.conn, "br1", 5).unwrap(), head);
}

/// `(rev, tx.branch)` of `records`.
fn revs<T: std::borrow::Borrow<CommittedTx>>(records: &[T]) -> Vec<(u64, String)> {
    records
        .iter()
        .map(|c| (c.borrow().rev, c.borrow().tx.branch.clone()))
        .collect()
}

/// main m1..m5, br1 forked at 3 with b4, b5.
fn forked() -> (tempfile::TempDir, Store) {
    let (tmp, mut s) = store();
    main_with(&mut s, 5);
    let a1 = tg(&s, "a1");
    fork(&s.conn, "br1", MAIN, 3);
    s.commit(tx("b4", "br1", 3, vec![insert(&a1, "$e", 0, 3)]))
        .unwrap();
    s.commit(tx("b5", "br1", 4, vec![insert(&a1, "$f", 0, 3)]))
        .unwrap();
    (tmp, s)
}

/// Review batch L: `records_between` reads a window that crosses the fork into the ancestor's
/// rows, and stops at `through`.
#[test]
fn records_between_crosses_the_fork_and_stops_at_through() {
    let (_tmp, s) = forked();
    let main = |n: u64| (n, MAIN.to_string());
    let br = |n: u64| (n, "br1".to_string());
    assert_eq!(
        revs(&records_between(&s.conn, "br1", 2, 4).unwrap()),
        vec![main(3), br(4)]
    );
    assert_eq!(
        revs(&records_between(&s.conn, "br1", 0, 3).unwrap()),
        vec![main(1), main(2), main(3)]
    );
    assert_eq!(
        revs(&records_between(&s.conn, "br1", 3, 5).unwrap()),
        vec![br(4), br(5)]
    );
    assert_eq!(
        records_between(&s.conn, "br1", 0, 5).unwrap(),
        records_since(&s.conn, "br1", 0).unwrap()
    );
    assert!(records_between(&s.conn, "br1", 4, 4).unwrap().is_empty());
    // On main, the window ignores the child's rows.
    assert_eq!(
        revs(&records_between(&s.conn, MAIN, 3, 5).unwrap()),
        vec![main(4), main(5)]
    );
}

/// Review batch L: `Store::log` windows: the last `limit` through the head, below `before`
/// (clamped to the head), nothing below rev 1, an unknown branch refused. The head comes with
/// the branch's generation, read together (#688: a log page marks the read cursor at it).
#[test]
fn store_log_windows() {
    let (_tmp, s) = forked();
    let log = s.log("br1", None, 2).unwrap();
    assert_eq!(log.head, 5);
    assert_eq!(log.generation, s.generation_token("br1"));
    assert!(!log.generation.incarnation.is_empty());
    assert_eq!(
        revs(&log.records),
        vec![(4, "br1".into()), (5, "br1".into())]
    );
    let below = s.log("br1", Some(4), 10).unwrap();
    assert_eq!(
        revs(&below.records).iter().map(|r| r.0).collect::<Vec<_>>(),
        vec![1, 2, 3]
    );
    assert!(
        below.records.iter().all(|c| c.tx.branch == MAIN),
        "below the fork: main's"
    );
    let past = s.log("br1", Some(99), 3).unwrap();
    assert_eq!(
        revs(&past.records).iter().map(|r| r.0).collect::<Vec<_>>(),
        vec![3, 4, 5]
    );
    assert!(s.log("br1", Some(1), 5).unwrap().records.is_empty());
    assert!(s.log("br1", None, 0).unwrap().records.is_empty());
    assert_eq!(s.log(MAIN, None, 100).unwrap().records.len(), 5);
    assert!(s.log("nope", None, 1).is_err());
}

/// Gitea #47: `diffs::fill` reads a page of rows at a time, never the whole branch, and gives
/// exactly what a full replay gave: every diff and every snapshot at a multiple of
/// `SNAPSHOT_EVERY` below the seed, the seed's own row dropped, rows above it untouched.
#[test]
fn a_paged_fill_matches_the_full_replay() {
    let (_tmp, mut s) = store();
    let (n, seed) = (430, 417);
    main_with(&mut s, n);
    let rows = |c: &Connection, sql: &str| -> Vec<(i64, String)> {
        let mut st = c.prepare(sql).unwrap();
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    let diffs = "SELECT seq, diff FROM txs WHERE branch = 'main' ORDER BY seq";
    let snaps = "SELECT seq, json FROM snapshots WHERE branch = 'main' ORDER BY seq";
    let (want_diffs, want_snaps) = (rows(&s.conn, diffs), rows(&s.conn, snaps));
    assert_eq!(want_diffs.len(), n as usize);
    assert!(
        want_snaps.iter().any(|(q, _)| *q == 400),
        "{:?}",
        want_snaps.len()
    );
    // As a rebuild seeded from a folder snapshot at `seed` leaves it.
    let at_seed = state_at(&s.conn, MAIN, seed).unwrap();
    s.conn
        .execute_batch(&format!(
            "UPDATE txs SET diff = 'null' WHERE branch = 'main' AND seq <= {seed};
             DELETE FROM snapshots WHERE branch = 'main' AND seq > 0 AND seq <= {seed};"
        ))
        .unwrap();
    db::insert_snapshot(&s.conn, MAIN, seed, &at_seed).unwrap();
    crate::diffs::set_pending(&s.conn, MAIN, seed).unwrap();
    crate::diffs::fill_paged(&s.conn, MAIN, 7).unwrap();
    assert_eq!(crate::diffs::pending(&s.conn, MAIN).unwrap(), None);
    assert_eq!(rows(&s.conn, diffs), want_diffs);
    assert_eq!(rows(&s.conn, snaps), want_snaps);
}

/// Review of #47: a gap in seqs wider than a page leaves a page empty; `fill_paged` reads on
/// past it and gives what one unpaged read gives.
#[test]
fn a_paged_fill_reads_past_a_gap() {
    let (_tmp, mut s) = store();
    main_with(&mut s, 40);
    s.conn
        .execute(
            "DELETE FROM txs WHERE branch = 'main' AND seq BETWEEN 10 AND 20",
            [],
        )
        .unwrap();
    let diffs = |c: &Connection| -> Vec<(i64, String)> {
        let mut st = c
            .prepare("SELECT seq, diff FROM txs WHERE branch = 'main' ORDER BY seq")
            .unwrap();
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    let fill = |page: u64| {
        s.conn
            .execute(
                "UPDATE txs SET diff = 'null' WHERE branch = 'main' AND seq <= 37",
                [],
            )
            .unwrap();
        crate::diffs::set_pending(&s.conn, MAIN, 37).unwrap();
        crate::diffs::fill_paged(&s.conn, MAIN, page).unwrap();
        assert_eq!(crate::diffs::pending(&s.conn, MAIN).unwrap(), None);
        diffs(&s.conn)
    };
    let whole = fill(u64::MAX);
    assert!(whole.iter().all(|(_, d)| d != "null"), "{whole:?}");
    assert_eq!(fill(3), whole);
}

/// #384: the background replay ([`crate::diffs::step`]) goes one `SNAPSHOT_EVERY` interval
/// at a time, resuming from the last snapshot it wrote, and ends exactly where one `fill`
/// does; a read below the seed (`fill`) finishes a half-stepped replay.
#[test]
fn steps_resume_from_the_last_replayed_snapshot_and_equal_one_fill() {
    use crate::diffs::Step;
    let rows = |c: &Connection, sql: &str| -> Vec<(i64, String)> {
        let mut st = c.prepare(sql).unwrap();
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    let diffs = "SELECT seq, diff FROM txs WHERE branch = 'main' ORDER BY seq";
    let snaps = "SELECT seq, json FROM snapshots WHERE branch = 'main' ORDER BY seq";
    for (n, seed, steps) in [(430, 417, 3), (430, 400, 2), (30, 17, 1)] {
        let (_tmp, mut s) = store();
        main_with(&mut s, n);
        let want = (rows(&s.conn, diffs), rows(&s.conn, snaps));
        let seeded = |s: &Store| {
            let at_seed = state_at(&s.conn, MAIN, seed).unwrap();
            s.conn
                .execute_batch(&format!(
                    "UPDATE txs SET diff = 'null' WHERE branch = 'main' AND seq <= {seed};
                     DELETE FROM snapshots WHERE branch = 'main' AND seq > 0 AND seq <= {seed};"
                ))
                .unwrap();
            db::insert_snapshot(&s.conn, MAIN, seed, &at_seed).unwrap();
            crate::diffs::set_pending(&s.conn, MAIN, seed).unwrap();
        };
        seeded(&s);
        let mut taken = 0;
        loop {
            taken += 1;
            match crate::diffs::step(&s.conn, MAIN).unwrap() {
                Step::More => assert!(crate::diffs::pending(&s.conn, MAIN).unwrap().is_some()),
                Step::Done => break,
            }
        }
        assert_eq!(taken, steps, "seed {seed}");
        assert_eq!(crate::diffs::pending(&s.conn, MAIN).unwrap(), None);
        assert_eq!(
            (rows(&s.conn, diffs), rows(&s.conn, snaps)),
            want,
            "seed {seed}"
        );
        if steps > 1 {
            seeded(&s);
            assert_eq!(crate::diffs::step(&s.conn, MAIN).unwrap(), Step::More);
            crate::diffs::fill(&s.conn, MAIN).unwrap();
            assert_eq!(crate::diffs::pending(&s.conn, MAIN).unwrap(), None);
            assert_eq!(
                (rows(&s.conn, diffs), rows(&s.conn, snaps)),
                want,
                "seed {seed}"
            );
        }
    }
}
