//! The snapshot basis of a built state (arch D39, plan arch-schema9 Task 3; fourth review of
//! batch 1).
//!
//! A read builds a state from the newest snapshot it reads at or below the rev (on the
//! lineage branch holding that rev, else its fork state from the parent, recursively), then
//! replays the rows after it. While every value is one this code understands in full, any
//! snapshot gives the same state. A newer snapshot read in part, a fork snapshot marked
//! `partialSince`, or a newer record whose op did not apply on it, do not: the state, and
//! the partial mark it carries, depend on the snapshot it started from (its **basis**).
//!
//! So a cached state (a branch head, a patch page's end) names its basis: on each lineage
//! branch its build read, the snapshot rows it looked at, from the one it took up to the rev
//! it read there (the ones passed over too), each by the hash of its JSON. The cache is kept
//! exactly while those rows are the same and no row was added among them ([`Basis::holds`]),
//! checked before any row appended since is replayed onto it; any change builds the state
//! again as a cold read does. A write to another branch, or rows appended on top, leave it
//! unchanged.

use rusqlite::Connection;

use crate::StoreError;
use crate::branch::lineage::lineage;
use crate::db::{self, SnapRow};

/// The snapshot rows of one lineage branch a build looked at: `rows` are its snapshots with
/// `lo <= seq <= hi` (`lo`: the one it took, or the branch's fork seq when it took none and
/// read the parent's state there).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Level {
    /// The branch's place in the lineage of the branch read (0: its own).
    index: usize,
    branch: String,
    after: u64,
    lo: u64,
    hi: u64,
    rows: Vec<SnapRow>,
}

/// What a built state rests on (module docs): its levels, the branch holding its rev first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Basis {
    levels: Vec<Level>,
}

impl Basis {
    /// A basis never [`Basis::holds`]: a head made with its database is built again at its
    /// first refresh after another connection's write.
    pub(crate) fn unknown() -> Basis {
        Basis { levels: Vec::new() }
    }

    /// The basis of a state built on lineage branch `index` (`branch`, forked at `after`) from
    /// its snapshot at `lo` up to `hi`, having looked at `rows`.
    pub(crate) fn on(
        index: usize,
        (branch, after): (&str, u64),
        (lo, hi): (u64, u64),
        rows: Vec<SnapRow>,
    ) -> Basis {
        Basis {
            levels: vec![Level {
                index,
                branch: branch.to_string(),
                after,
                lo,
                hi,
                rows,
            }],
        }
    }

    /// This basis (of the fork state of lineage branch `index`) under that branch: the build
    /// took no snapshot of it up to `hi`, having looked at `rows`.
    pub(crate) fn beneath(
        mut self,
        index: usize,
        (branch, after): (&str, u64),
        hi: u64,
        rows: Vec<SnapRow>,
    ) -> Basis {
        self.levels.insert(
            0,
            Level {
                index,
                branch: branch.to_string(),
                after,
                lo: after,
                hi,
                rows,
            },
        );
        self
    }

    /// The basis after a snapshot of this very state was written at `seq` (its JSON's hash
    /// `hash`) on the branch it is the head of: the state rests on that row now.
    pub(crate) fn restarted(&self, seq: u64, hash: String) -> Basis {
        match self.levels.first() {
            Some(l) if l.index == 0 => Basis::on(
                0,
                (l.branch.as_str(), l.after),
                (seq, seq),
                vec![(seq, hash)],
            ),
            _ => Basis::unknown(),
        }
    }

    /// The basis of a state this one was carried forward to `end` by replaying rows (a patch
    /// page's end): the snapshot rows on its first branch it passed count as looked at, so
    /// a later change to them is seen. `None` when it passed one this code does not build in
    /// full (newer, or marked `partialSince`), where a read of `end` would start from that
    /// row instead: such a state is not kept.
    pub(crate) fn carried(
        mut self,
        conn: &Connection,
        end: u64,
    ) -> Result<Option<Basis>, StoreError> {
        let Some(first) = self.levels.first_mut() else {
            return Ok(None);
        };
        if end <= first.hi {
            return Ok(Some(self));
        }
        let passed = db::snapshot_rows_plain(conn, &first.branch, first.hi + 1, end)?;
        if passed.iter().any(|(_, plain)| !plain) {
            return Ok(None);
        }
        first.rows.extend(passed.into_iter().map(|(row, _)| row));
        first.hi = end;
        Ok(Some(self))
    }

    /// Whether a build of `branch` at `upto` (at or above the rev this basis was built at)
    /// still rests on it: the same lineage, the same rows looked at, and no snapshot row added
    /// between the one taken and `upto`.
    pub(crate) fn holds(
        &self,
        conn: &Connection,
        branch: &str,
        upto: u64,
    ) -> Result<bool, StoreError> {
        let Some(first) = self.levels.first() else {
            return Ok(false);
        };
        let segs = lineage(conn, branch)?;
        if segs.iter().position(|s| s.covers(upto)) != Some(first.index) {
            return Ok(false);
        }
        for (n, level) in self.levels.iter().enumerate() {
            let Some(seg) = segs.get(level.index) else {
                return Ok(false);
            };
            if seg.branch != level.branch || seg.after != level.after {
                return Ok(false);
            }
            let hi = if n == 0 { level.hi.max(upto) } else { level.hi };
            if db::snapshot_rows(conn, &level.branch, level.lo, hi)? != level.rows {
                return Ok(false);
            }
        }
        Ok(true)
    }
}
