//! The epoch floor across restarts (spec 4 §4.9.3 "Acquiring": `base` includes "the last epoch
//! this process held for it"; U2 stage 3 Task 13b). The in-process registry forgets at exit,
//! so the database keeps it: `lease_branches(branch, epoch)` (`m0016`), per branch the highest
//! epoch this server acquired. Every acquisition claims above it, so a new process on a folder
//! whose record, claims and segments above some epoch are gone (deleted by hand, or not synced
//! yet) never repeats an epoch it used. The row is read under the store when an attempt begins
//! (`Store::acquisition_floor`) and asked with the segments by its folder I/O, which may run
//! without the store (a write's folder phase): it cannot move in between, as only this store
//! raises it, only for a branch it holds, and one attempt of a branch runs at a time.
//!
//! **The rule:** the row is raised (never lowered) before anything durable carries the epoch.
//! Each acquisition notes its `(branch, epoch)` unraised ([`Store::note_floor`]):
//!
//! - a write's acquisitions (its folder phase's, `crate::write::phase`, and its rounds',
//!   `crate::write::leases`) wait for the write's transaction: the first write transaction at
//!   the epoch raises it beside its rows ([`raise_in`]), and only its commit clears the note. A
//!   write rolled back or refused after its acquisition (a `CATCHING_UP` refusal keeps the
//!   lease) leaves the note to the next write at that epoch;
//! - any other acquisition (the restart shortcut, a takeover, a poll's, a compaction run's, a
//!   sweep's) is raised at once in a small transaction of its own ([`Store::raise_floors`]),
//!   and so is an epoch the restart shortcut re-takes and releases at once (`taken`);
//! - a compaction run (snapshots and manifests carry its lease epoch, not a commit's) raises
//!   every note first, so a run that starts between a phased write's acquisition and its
//!   transaction cannot write under an epoch the row does not cover; a run whose raise fails is
//!   refused (it writes nothing). Export needs nothing: a
//!   segment carries its records' commit epochs, each raised with its commit.
//!
//! So a crash between an acquisition and its raise leaves nothing durable at that epoch: a new
//! process that finds the folder's files gone too may claim it again, and nothing of ours
//! carries it. A raise that fails (a busy database) keeps its note for the next chance.

use rusqlite::Connection;

use crate::lease::LeaseLost;
use crate::lease::branch::RestartFloor;
use crate::{Store, StoreError};

/// How long a raise in a transaction of its own waits for a busy database (it runs under the
/// store, so a tick's step would wait for it; the store's own wait is 5 s).
const RAISE_BUSY_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(250);

const RAISE: &str = "INSERT INTO lease_branches (branch, epoch) VALUES (?1, ?2)
     ON CONFLICT (branch) DO UPDATE SET epoch = MAX(epoch, excluded.epoch)";

/// `branch`'s row, 0 for none.
pub(crate) fn read(conn: &Connection, branch: &str) -> Result<u64, StoreError> {
    let e: Option<i64> = conn
        .query_row(
            "SELECT epoch FROM lease_branches WHERE branch = ?1",
            [branch],
            |r| r.get(0),
        )
        .or_else(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => Ok(None),
            e => Err(e),
        })?;
    Ok(e.and_then(|e| u64::try_from(e).ok()).unwrap_or(0))
}

/// Raises `branch`'s row to `epoch` (never lowers it), in whatever transaction `conn` is in.
pub(crate) fn raise(conn: &Connection, branch: &str, epoch: u64) -> Result<(), StoreError> {
    let epoch = i64::try_from(epoch).unwrap_or(i64::MAX);
    conn.execute(RAISE, rusqlite::params![branch, epoch])?;
    Ok(())
}

/// Inside a write's transaction: raises the noted epoch of each of `branches` (the write's
/// fenced set) that has one. The raises made, for [`Store::floors_committed`] once the
/// transaction commits.
pub(crate) fn raise_in<'a>(
    conn: &Connection,
    unraised: &std::collections::BTreeMap<String, u64>,
    branches: impl IntoIterator<Item = &'a String>,
) -> Result<Vec<(String, u64)>, StoreError> {
    let mut raised = Vec::new();
    for b in branches {
        if let Some(&e) = unraised.get(b) {
            raise(conn, b, e)?;
            raised.push((b.clone(), e));
        }
    }
    Ok(raised)
}

/// The rows as the restart shortcut's floors (`crate::lease::branch::RestartFloor`), and the
/// epochs it re-took, kept or released at once.
pub(super) struct DbFloors<'a> {
    conn: &'a Connection,
    pub(super) taken: Vec<(String, u64)>,
}

impl<'a> DbFloors<'a> {
    pub(super) fn new(conn: &'a Connection) -> DbFloors<'a> {
        DbFloors {
            conn,
            taken: Vec::new(),
        }
    }
}

impl RestartFloor for DbFloors<'_> {
    fn floor(&mut self, branch: &str) -> Result<u64, LeaseLost> {
        read(self.conn, branch).map_err(|e| unsure(branch, &e))
    }

    fn taken(&mut self, branch: &str, epoch: u64) {
        self.taken.push((branch.to_string(), epoch));
    }
}

fn unsure(branch: &str, e: &StoreError) -> LeaseLost {
    LeaseLost::unsure(format!("cannot read the lease floor of {branch}: {e}"))
}

impl Store {
    /// The row of `branch` as an acquisition's floor: a database that cannot say refuses the
    /// claim (as a cut-short segment listing does), never claims from 0.
    pub(super) fn db_floor(&self, branch: &str) -> Result<u64, LeaseLost> {
        read(&self.conn, branch).map_err(|e| unsure(branch, &e))
    }

    /// Epochs acquired outside `Store::acquired` (the restart shortcut's re-takes it released
    /// at once): noted, and raised at once in a transaction of their own.
    pub(super) fn note_floors(&mut self, taken: Vec<(String, u64)>) {
        for (b, e) in taken {
            let noted = self.ctl.unraised.entry(b).or_insert(e);
            *noted = (*noted).max(e);
        }
        let _ = self.raise_floors();
    }

    /// A lease of `branch` at `epoch` is in force: noted unraised, and raised at once unless a
    /// write made it (module docs).
    pub(super) fn note_floor(&mut self, branch: &str, epoch: u64) {
        self.ctl.unraised.insert(branch.to_string(), epoch);
        if !self.ctl.defer_floor {
            // A failure keeps the note: the next raise, or the write or run that needs it.
            let _ = self.raise_floors();
        }
    }

    /// Runs `f` (a write's acquisitions) with their raises left to the write's transaction.
    pub(crate) fn deferring_floor<R>(&mut self, f: impl FnOnce(&mut Store) -> R) -> R {
        let was = std::mem::replace(&mut self.ctl.defer_floor, true);
        let out = f(self);
        self.ctl.defer_floor = was;
        out
    }

    /// Raises every noted epoch in one small transaction of its own; a failure keeps the notes
    /// and is the answer (a compaction run is refused on it, `crate::compact::phased`).
    pub(crate) fn raise_floors(&mut self) -> Result<(), StoreError> {
        if self.ctl.unraised.is_empty() {
            return Ok(());
        }
        #[cfg(any(test, feature = "test-hooks"))]
        if self.ctl.fail_raises {
            let e = fin_core::CoreError::new("TEST_FAULT", "injected failure of a floor raise");
            return Err(e.into());
        }
        // Under the store (a tick's step): a busy database fails it fast, the note kept.
        self.conn.busy_timeout(RAISE_BUSY_TIMEOUT)?;
        let raised = (|| -> Result<(), StoreError> {
            let txn = self.conn.transaction()?;
            for (b, e) in &self.ctl.unraised {
                raise(&txn, b, *e)?;
            }
            txn.commit()?;
            Ok(())
        })();
        self.conn.busy_timeout(crate::db::BUSY_TIMEOUT)?;
        raised?;
        self.ctl.unraised.clear();
        Ok(())
    }

    /// A write's transaction committed `raised` ([`raise_in`]): those notes are done (one
    /// replaced by a newer acquisition meanwhile stays).
    pub(crate) fn floors_committed(&mut self, raised: &[(String, u64)]) {
        for (b, e) in raised {
            if self.ctl.unraised.get(b) == Some(e) {
                self.ctl.unraised.remove(b);
            }
        }
    }
}

impl Store {
    /// Test hook: while `fail`, every raise of the floor fails as a busy or full database's
    /// would (the notes are kept).
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn fail_floor_raises_for_test(&mut self, fail: bool) {
        self.ctl.fail_raises = fail;
    }
}

#[cfg(test)]
mod tests {
    use rusqlite::Connection;

    use super::{raise, read};

    /// The row is only raised: a lower epoch leaves it as it is.
    #[test]
    fn the_row_is_never_lowered() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(crate::migrations::m0016_branch_leases::LEASE_BRANCHES)
            .unwrap();
        assert_eq!(read(&conn, "b").unwrap(), 0);
        raise(&conn, "b", 5).unwrap();
        raise(&conn, "b", 3).unwrap();
        assert_eq!(read(&conn, "b").unwrap(), 5);
        raise(&conn, "b", 6).unwrap();
        assert_eq!(
            (read(&conn, "b").unwrap(), read(&conn, "c").unwrap()),
            (6, 0)
        );
    }
}
