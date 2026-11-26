//! Diffs a seeded rebuild did not compute (`crate::rebuild`).
//!
//! A rebuild seeded from a folder snapshot at seq `S` stores the records `1..=S` without
//! replaying them: the snapshot is the state after `S`. Their `txs.diff` (which only a
//! replay computes) is stored as [`NOT_STORED`] and `meta` `diffsPending.<branch>` = `S`,
//! and so are the database snapshots at multiples of [`SNAPSHOT_EVERY`] below `S`. The first
//! read that needs one of those diffs ([`crate::branch::lineage::records_since`] reaching
//! below `S` on that branch, also from a descendant branch; [`crate::db::find_tx`] of such a
//! row) runs [`fill`]: one replay from the branch's start (rev 0, or its fork) through `S`
//! that writes the diffs and those snapshots, and drops the seed's own snapshot row when it
//! is not at a multiple of [`SNAPSHOT_EVERY`] and holds the replayed state, which is not
//! partial (`crate::partial`). The database is then exactly what a full replay would have
//! built (tested). [`fill`] compares the seed with the replay at `S` whether or not `S` is a
//! multiple of [`SNAPSHOT_EVERY`]: a seed whose state differs keeps its row, and `meta`
//! `seedDiffers.<branch>` = `S` records it, shown as the status warning `SEED_DIFFERS` until a
//! rebuild (#384); `Store::verify` reports it too (`replay_matches_live`). A partial replay
//! (arch D39) is no basis for either: the seed keeps its row and is not compared.
//!
//! Option B (#384): ticks replay in the background ([`step`], one [`SNAPSHOT_EVERY`]
//! interval per tick), so the comparison never waits for a read, and a database whose seed
//! differed is rebuilt from the log alone ([`seed_rebuild_due`]; `crate::rebuild`,
//! `Why::SeedDiffers`): in session (`crate::rebuild::live`, #578) or at the next open. Until
//! then the branch and its descendants are read-only, `CATCHING_UP` ([`catching_up`]).

use rusqlite::{Connection, params};

use crate::StoreError;
use crate::db::{self, SNAPSHOT_EVERY, to_i64};
use crate::partial::{Mark, earliest};

/// The `txs.diff` of a row whose diff is not computed yet (JSON `null`, never a diff).
pub(crate) const NOT_STORED: &str = "null";

/// `meta` key: the highest seq of `branch` whose diff may not be stored yet.
pub(crate) fn pending_key(branch: &str) -> String {
    format!("diffsPending.{branch}")
}

/// The highest seq of `branch` whose diff may not be stored yet.
pub(crate) fn pending(conn: &Connection, branch: &str) -> Result<Option<u64>, StoreError> {
    Ok(db::meta(conn, &pending_key(branch))?.and_then(|v| v.parse().ok()))
}

/// Records that the diffs of `branch` through `seq` are not stored.
pub(crate) fn set_pending(conn: &Connection, branch: &str, seq: u64) -> Result<(), StoreError> {
    db::set_meta(conn, &pending_key(branch), &seq.to_string())
}

/// `meta` key: the seq of `branch`'s seed that differs from the log's replay (#384).
fn differs_key(branch: &str) -> String {
    format!("seedDiffers.{branch}")
}

/// Every `meta` row of `prefix` as `branch → seq`.
fn by_branch(
    conn: &Connection,
    prefix: &str,
) -> Result<std::collections::BTreeMap<String, u64>, StoreError> {
    let mut st = conn.prepare("SELECT key, value FROM meta WHERE substr(key, 1, ?2) = ?1")?;
    let rows = st.query_map(params![prefix, prefix.len() as i64], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })?;
    let mut out = std::collections::BTreeMap::new();
    for row in rows {
        let (k, v) = row?;
        if let (Some(b), Ok(seq)) = (k.strip_prefix(prefix), v.parse()) {
            out.insert(b.to_string(), seq);
        }
    }
    Ok(out)
}

/// The seeds [`fill`] found to differ from the replay, by branch.
pub(crate) fn seeds_differ(
    conn: &Connection,
) -> Result<std::collections::BTreeMap<String, u64>, StoreError> {
    by_branch(conn, "seedDiffers.")
}

/// `meta` key: why the automatic rebuild of a differing seed failed (an error code); later
/// opens do not try again (each would pay a full build), a manual rebuild still does.
pub(crate) const SEED_REBUILD_FAILED: &str = "seedRebuildFailed";

/// Whether an open rebuilds this database from the log alone (#384, option B): a seed
/// differed, no such rebuild failed before, and every record is exported (an unexported one
/// would go to quarantine; it waits for the export instead).
pub(crate) fn seed_rebuild_due(conn: &Connection) -> Result<bool, StoreError> {
    if seeds_differ(conn)?.is_empty() || db::meta(conn, SEED_REBUILD_FAILED)?.is_some() {
        return Ok(false);
    }
    let unexported: i64 =
        conn.query_row("SELECT count(*) FROM txs WHERE exported = 0", [], |r| {
            r.get(0)
        })?;
    Ok(unexported == 0)
}

/// Whether the database at `path` recorded a differing seed, or one not yet compared with
/// the log (`diffsPending`): its rebuild takes no seeds and replays the log (a seed that
/// could not be compared would be taken again and fail the same way, #577).
pub(crate) fn seeds_unsettled_at(path: &std::path::Path) -> bool {
    db::connect(path, false)
        .ok()
        .and_then(|c| Some(!seeds_differ(&c).ok()?.is_empty() || !pending_all(&c).ok()?.is_empty()))
        .unwrap_or(false)
}

/// Why compaction waits for a branch that rests on a seed (#577, spec §3.9).
pub(crate) const SEED_WAIT: &str = "seed";

/// Whether the state of `branch`, or of an ancestor it forks from, rests on a seed not yet
/// compared with the log (`diffsPending`) or found to differ (`seedDiffers`): no snapshot is
/// written from it and compaction waits (#577, spec §3.4, §3.9).
pub(crate) fn rests_on_seed(conn: &Connection, branch: &str) -> Result<bool, StoreError> {
    let mut seeds = pending_all(conn)?;
    seeds.extend(seeds_differ(conn)?);
    on_lineage(conn, branch, &seeds)
}

/// Whether `branch` or an ancestor it forks from is a key of `seeds`.
fn on_lineage(
    conn: &Connection,
    branch: &str,
    seeds: &std::collections::BTreeMap<String, u64>,
) -> Result<bool, StoreError> {
    Ok(lineage_hit(conn, branch, seeds)?.is_some())
}

/// The nearest of `branch` and the ancestors it forks from that is a key of `seeds` (a
/// corrupt index with a cycle answers `branch` itself).
fn lineage_hit(
    conn: &Connection,
    branch: &str,
    seeds: &std::collections::BTreeMap<String, u64>,
) -> Result<Option<String>, StoreError> {
    if seeds.is_empty() {
        return Ok(None);
    }
    let mut at = branch.to_string();
    // Bounded: a corrupt index with a cycle must not loop.
    for _ in 0..1024 {
        if seeds.contains_key(&at) {
            return Ok(Some(at));
        }
        match crate::branch::index::get(conn, &at)?.and_then(|i| i.parent) {
            Some(p) => at = p,
            None => return Ok(None),
        }
    }
    Ok(Some(branch.to_string()))
}

/// The branch whose differing seed `branch` rests on (itself or an ancestor it forks from):
/// from detection to the swap of the rebuilt database, `branch` is read-only, `CATCHING_UP`
/// (#578, spec §3.8), and so stays after a failed seed rebuild until `fin project rebuild`.
pub(crate) fn catching_up(conn: &Connection, branch: &str) -> Result<Option<String>, StoreError> {
    lineage_hit(conn, branch, &seeds_differ(conn)?)
}

/// `meta` prefix: a branch's seed that a partial replay settled without comparing (arch D39):
/// `seedPartial.<branch>` = its seq. It lasts until the branch is rewound below it
/// (`import::rewind::take_rows`) or the database is rebuilt.
pub(crate) const PARTIAL_PREFIX: &str = "seedPartial.";

/// The seeds a partial replay settled without comparing, by branch.
pub(crate) fn seeds_partial(
    conn: &Connection,
) -> Result<std::collections::BTreeMap<String, u64>, StoreError> {
    by_branch(conn, PARTIAL_PREFIX)
}

/// Whether `branch`'s state, or an ancestor's, rests on a seed only a partial replay settled:
/// the supersede writes nothing for it (#577).
pub(crate) fn rests_on_partial(conn: &Connection, branch: &str) -> Result<bool, StoreError> {
    on_lineage(conn, branch, &seeds_partial(conn)?)
}

/// Whether no branch of the database rests on a seed not yet compared or found to differ:
/// its state is the log's (#577; a seed only a partial replay settled is judged per branch,
/// [`rests_on_partial`]).
pub(crate) fn log_built(conn: &Connection) -> Result<bool, StoreError> {
    Ok(pending_all(conn)?.is_empty() && seeds_differ(conn)?.is_empty())
}

/// The branches whose diffs a seeded rebuild has not computed yet, with the seed's seq.
pub(crate) fn pending_all(
    conn: &Connection,
) -> Result<std::collections::BTreeMap<String, u64>, StoreError> {
    by_branch(conn, "diffsPending.")
}

/// How many rows [`fill`] reads at a time: the replay holds one page of records (and the
/// state), never the whole branch.
const FILL_PAGE: u64 = 256;

/// One [`step`] of the background replay: whether more is left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    More,
    Done,
}

/// Computes and stores the missing diffs of `branch` (module docs), inside a savepoint, so it
/// works within the caller's transaction or alone. It finishes a replay [`step`] began.
pub(crate) fn fill(conn: &Connection, branch: &str) -> Result<(), StoreError> {
    fill_paged(conn, branch, FILL_PAGE)
}

/// [`fill`], reading the rows `page` seqs at a time (seqs are dense per branch, so a page is
/// at most `page` rows; a gap only makes a page short or empty).
pub(crate) fn fill_paged(conn: &Connection, branch: &str, page: u64) -> Result<(), StoreError> {
    savepoint(conn, "fill_diffs", || {
        while one_step(conn, branch, page.max(1))? == Step::More {}
        Ok(())
    })
}

/// The background replay of a seeded rebuild (#384, option B; `Store::replay_step`): one
/// [`SNAPSHOT_EVERY`] interval of `branch`'s missing diffs, from the last snapshot written
/// below the seed (a seeded database has none there but the branch's start, so that is
/// always a replayed state with every diff below it stored), writing the diffs and the
/// interval's snapshot; the last step compares the seed with the replay as [`fill`] does.
/// One savepoint per step: the store is held for at most one interval of rows.
pub(crate) fn step(conn: &Connection, branch: &str) -> Result<Step, StoreError> {
    savepoint(conn, "fill_step", || one_step(conn, branch, FILL_PAGE))
}

/// Runs `run` inside savepoint `name`: released on success, rolled back on failure. The rows
/// a rollback undid are taken out of the store's change count again
/// (`crate::rebuild::rows_pending`), so a failed step inside a transaction that commits does
/// not make the in-session seed rebuild discard its build (#762).
pub(crate) fn savepoint<T>(
    conn: &Connection,
    name: &str,
    run: impl FnOnce() -> Result<T, StoreError>,
) -> Result<T, StoreError> {
    let pending = crate::rebuild::rows_pending(conn);
    conn.execute_batch(&format!("SAVEPOINT {name}"))?;
    match run() {
        Ok(v) => {
            conn.execute_batch(&format!("RELEASE {name}"))?;
            Ok(v)
        }
        Err(e) => {
            if conn.execute_batch(&format!("ROLLBACK TO {name}")).is_ok() {
                if let Some(at) = pending {
                    crate::rebuild::restore_rows_pending(conn, at);
                }
                let _ = conn.execute_batch(&format!("RELEASE {name}"));
            }
            Err(e)
        }
    }
}

/// [`step`] without its savepoint. A gap in seqs at an interval's end (no row there, so no
/// snapshot) runs on into the next interval: every step that returns [`Step::More`] has
/// written a snapshot to resume from.
fn one_step(conn: &Connection, branch: &str, page: u64) -> Result<Step, StoreError> {
    let Some(through) = pending(conn, branch)? else {
        return Ok(Step::Done);
    };
    // A branch's own rows start after its fork, from the parent's state there.
    let segs = crate::branch::lineage::lineage(conn, branch)?;
    let start = segs.first().map_or(0, |s| s.after);
    let resume: Option<i64> = conn.query_row(
        "SELECT max(seq) FROM snapshots WHERE branch = ?1 AND seq > ?2 AND seq < ?3",
        params![branch, to_i64(start)?, to_i64(through)?],
        |r| r.get(0),
    )?;
    let mut after = match resume {
        Some(q) => u64::try_from(q).unwrap_or(start),
        None => start,
    };
    // No snapshot of a partial state (arch D39, `crate::partial`): the mark of the state this
    // replay builds, from where it resumes (the snapshot's, or the parent's state's at the
    // fork, and the records below it whose read left something out) and each row replayed on
    // it. Not the head's: the head may rest on another snapshot.
    let (mut project, mut partial) = match db::pick_snapshot(conn, branch, after, after)?.0 {
        Some(p) => (p.project, p.mark),
        None if after > 0 => {
            let built = crate::branch::lineage::build(conn, &segs, after, true)?;
            (built.project, built.mark)
        }
        None => return Err(crate::branch_not_found(branch).into()),
    };
    partial = earliest(
        partial,
        crate::branch::lineage::read_mark(conn, &segs, 0, after)?,
    );
    let mut update =
        conn.prepare("UPDATE txs SET diff = ?3 WHERE branch = ?1 AND seq = ?2 AND diff = 'null'")?;
    while after < through {
        let end = (after / SNAPSHOT_EVERY + 1)
            .saturating_mul(SNAPSHOT_EVERY)
            .min(through);
        while after < end {
            let last = after.saturating_add(page).min(end);
            // A page may be empty (a gap in seqs): the next one is read all the same.
            let rows = db::record_rows_in(conn, branch, after, Some(last))?;
            for row in &rows {
                let r = db::replay_row_parts(&project, branch, row)?;
                partial = earliest(partial, r.left().map(Mark::from));
                let applied = r.applied;
                update.execute(params![
                    branch,
                    to_i64(row.0)?,
                    serde_json::to_string(&applied.diff)?
                ])?;
                project = applied.project;
                if row.0.is_multiple_of(SNAPSHOT_EVERY)
                    && !partial.is_some_and(|m| m.covers(row.0))
                    && db::snapshot_at(conn, branch, row.0)?.is_none()
                {
                    db::insert_snapshot(conn, branch, row.0, &project)?;
                }
            }
            after = last;
        }
        if end < through && db::snapshot_at(conn, branch, end)?.is_some() {
            return Ok(Step::More);
        }
    }
    finish(conn, branch, start, through, &project, partial.is_some())?;
    Ok(Step::Done)
}

/// The last step: the seed is compared with the replay, on a multiple of SNAPSHOT_EVERY too
/// (#384). A matching seed's own snapshot goes off a multiple, never a branch's fork
/// snapshot (Decision 14): a child seeded at its fork seq has no rows to replay, and that row
/// is its start. A differing seed keeps its row and is recorded. A `partial` replay is no
/// basis for either: the seed keeps its row, since a cold read would otherwise start from a
/// marked basis where the seed's row gives an unmarked one (arch D39), and is recorded as not
/// compared (`seedPartial.<branch>`, [`PARTIAL_PREFIX`]): the supersede writes nothing on it
/// (#577).
fn finish(
    conn: &Connection,
    branch: &str,
    start: u64,
    through: u64,
    project: &fin_core::Project,
    partial: bool,
) -> Result<(), StoreError> {
    // Settled by a partial replay, not compared: the supersede writes nothing on it (#577).
    if through > start && partial {
        db::set_meta(
            conn,
            &format!("{PARTIAL_PREFIX}{branch}"),
            &through.to_string(),
        )?;
    }
    if through > start && !partial {
        match db::snapshot_at(conn, branch, through)? {
            Some(seed) if seed != *project => {
                db::set_meta(conn, &differs_key(branch), &through.to_string())?;
            }
            Some(_) if !through.is_multiple_of(SNAPSHOT_EVERY) => {
                conn.execute(
                    "DELETE FROM snapshots WHERE branch = ?1 AND seq = ?2",
                    params![branch, to_i64(through)?],
                )?;
            }
            _ => {}
        }
    }
    conn.execute(
        "DELETE FROM meta WHERE key = ?1",
        params![pending_key(branch)],
    )?;
    Ok(())
}
