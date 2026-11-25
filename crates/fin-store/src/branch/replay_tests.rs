//! The background replay of a seeded rebuild (`crate::diffs::step`, #384) where #578 found it
//! untested: a forked child, a gap in seqs at an interval's end, the tick's retry after a
//! failed step.

use rusqlite::{Connection, params};

use super::state_at;
use super::tests::{fork, insert, main_with, store, tg, tx};
use crate::{MAIN, Store, db};

/// `(seq, value)` rows of `sql`.
fn pairs(c: &Connection, sql: &str) -> Vec<(i64, String)> {
    let mut st = c.prepare(sql).unwrap();
    st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

/// As a rebuild seeded from a folder snapshot of `branch` at `seed` leaves it: the diffs
/// through `seed` unstored, no snapshot above the branch's start through `seed` but the seed's.
fn seed_at(s: &Store, branch: &str, start: u64, seed: u64) {
    let at_seed = state_at(&s.conn, branch, seed).unwrap();
    s.conn
        .execute(
            "UPDATE txs SET diff = 'null' WHERE branch = ?1 AND seq <= ?2",
            params![branch, seed as i64],
        )
        .unwrap();
    s.conn
        .execute(
            "DELETE FROM snapshots WHERE branch = ?1 AND seq > ?2 AND seq <= ?3",
            params![branch, start as i64, seed as i64],
        )
        .unwrap();
    db::insert_snapshot(&s.conn, branch, seed, &at_seed).unwrap();
    crate::diffs::set_pending(&s.conn, branch, seed).unwrap();
}

/// Steps `branch`'s background replay to its end; how many steps it took.
fn steps_to_done(s: &Store, branch: &str) -> usize {
    let mut taken = 0;
    loop {
        taken += 1;
        assert!(taken < 100, "the replay never ends");
        if crate::diffs::step(&s.conn, branch).unwrap() == crate::diffs::Step::Done {
            return taken;
        }
        assert!(crate::diffs::pending(&s.conn, branch).unwrap().is_some());
    }
}

/// #578: the background replay of a forked child starts from its fork snapshot (the parent's
/// state there), goes one `SNAPSHOT_EVERY` interval of the child's own rows per step and ends
/// with exactly what the child's commits wrote; the parent is untouched.
#[test]
fn steps_replay_a_forked_child_from_its_fork() {
    let (_tmp, mut s) = store();
    main_with(&mut s, 5);
    let a1 = tg(&s, "a1");
    fork(&s.conn, "br1", MAIN, 3);
    for i in 4..=430 {
        s.commit(tx(
            &format!("b{i}"),
            "br1",
            i - 1,
            vec![insert(&a1, "$c", 0, 1)],
        ))
        .unwrap();
    }
    let diffs = "SELECT seq, diff FROM txs WHERE branch = 'br1' ORDER BY seq";
    let snaps = "SELECT seq, json FROM snapshots WHERE branch = 'br1' ORDER BY seq";
    let main = "SELECT seq, diff FROM txs WHERE branch = 'main' ORDER BY seq";
    let want = (pairs(&s.conn, diffs), pairs(&s.conn, snaps));
    let main_before = pairs(&s.conn, main);
    assert!(want.1.iter().any(|(q, _)| *q == 400), "{:?}", want.1.len());
    seed_at(&s, "br1", 3, 417);
    // Interval ends 200 and 400, then the seed at 417.
    assert_eq!(steps_to_done(&s, "br1"), 3);
    assert_eq!(crate::diffs::pending(&s.conn, "br1").unwrap(), None);
    assert_eq!((pairs(&s.conn, diffs), pairs(&s.conn, snaps)), want);
    assert_eq!(pairs(&s.conn, main), main_before);
    assert!(crate::diffs::seeds_differ(&s.conn).unwrap().is_empty());
}

/// #578: a gap in seqs at an interval's end (no row there, so no snapshot to resume from)
/// runs the step on into the next interval, and the stepped replay ends with what one `fill`
/// gives.
#[test]
fn a_step_runs_on_past_a_gap_at_an_interval_end() {
    let diffs = "SELECT seq, diff FROM txs WHERE branch = 'main' ORDER BY seq";
    let snaps = "SELECT seq, json FROM snapshots WHERE branch = 'main' ORDER BY seq";
    // One store: ids carry its device tag.
    let (_tmp, mut s) = store();
    main_with(&mut s, 430);
    s.conn
        .execute(
            "DELETE FROM txs WHERE branch = 'main' AND seq BETWEEN 195 AND 205",
            [],
        )
        .unwrap();
    seed_at(&s, MAIN, 0, 417);
    crate::diffs::fill(&s.conn, MAIN).unwrap();
    let want = (pairs(&s.conn, diffs), pairs(&s.conn, snaps));
    assert!(
        want.0.iter().all(|(_, d)| d != "null"),
        "{:?}",
        want.0.len()
    );
    seed_at(&s, MAIN, 0, 417);
    // 0..400 in one step (no row at 200), then 400..417.
    assert_eq!(steps_to_done(&s, MAIN), 2);
    assert_eq!((pairs(&s.conn, diffs), pairs(&s.conn, snaps)), want);
    assert!(db::snapshot_at(&s.conn, MAIN, 200).unwrap().is_none());
    assert!(db::snapshot_at(&s.conn, MAIN, 400).unwrap().is_some());
}

/// #578: a tick whose replay step failed retries it only on a poll; once a step succeeds,
/// every tick steps again.
#[test]
fn a_failed_replay_step_is_retried_only_on_a_poll() {
    let (_tmp, mut s) = store();
    main_with(&mut s, 430);
    seed_at(&s, MAIN, 0, 417);
    let rev0 = db::snapshot_at(&s.conn, MAIN, 0).unwrap().unwrap();
    let pending = |s: &Store| crate::diffs::pending(&s.conn, MAIN).unwrap();
    let resumes = |s: &Store| -> Option<i64> {
        s.conn
            .query_row(
                "SELECT max(seq) FROM snapshots WHERE branch = 'main' AND seq > 0 AND seq < 417",
                [],
                |r| r.get(0),
            )
            .unwrap()
    };
    // Without the branch's start the step cannot replay: it fails, and nothing is written.
    s.conn
        .execute(
            "DELETE FROM snapshots WHERE branch = 'main' AND seq = 0",
            [],
        )
        .unwrap();
    let t0 = std::time::Instant::now();
    s.poll_now_for_test();
    s.tick(t0).unwrap();
    assert_eq!((pending(&s), resumes(&s)), (Some(417), None));
    db::insert_snapshot(&s.conn, MAIN, 0, &rev0).unwrap();
    // Not a poll: no retry.
    s.tick(t0 + std::time::Duration::from_millis(10)).unwrap();
    assert_eq!((pending(&s), resumes(&s)), (Some(417), None));
    // The next poll retries: one interval.
    s.tick(t0 + std::time::Duration::from_secs(3)).unwrap();
    assert_eq!((pending(&s), resumes(&s)), (Some(417), Some(200)));
    // Stepping again on every tick, poll or not.
    s.tick(t0 + std::time::Duration::from_millis(3010)).unwrap();
    assert_eq!((pending(&s), resumes(&s)), (Some(417), Some(400)));
    s.tick(t0 + std::time::Duration::from_millis(3020)).unwrap();
    assert_eq!(pending(&s), None);
    assert!(crate::diffs::seeds_differ(&s.conn).unwrap().is_empty());
}
