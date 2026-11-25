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
//!
//! On a project with nothing above this model version that check reads no JSON: a basis of
//! plain rows only (`crate::db::PLAIN_SNAPSHOT`, each the full replay's state at its seq)
//! holds while the lineage is the same, no record of it up to the rev is newer, each row it
//! took is still there and no row among its levels is anything but plain, since any such
//! basis builds the same state. Each is a probe of an index (`snapshots_kind`, `txs_newer`,
//! the snapshots' key).

use rusqlite::{Connection, params};

use crate::StoreError;
use crate::branch::lineage::lineage;
use crate::db::{self, Looked, SnapRow, to_i64};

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
    /// Every row in `rows` is plain (module docs).
    plain: bool,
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
        looked: Looked,
    ) -> Basis {
        Basis {
            levels: vec![Level {
                index,
                branch: branch.to_string(),
                after,
                lo,
                hi,
                rows: looked.rows,
                plain: looked.plain,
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
        looked: Looked,
    ) -> Basis {
        self.levels.insert(
            0,
            Level {
                index,
                branch: branch.to_string(),
                after,
                lo: after,
                hi,
                rows: looked.rows,
                plain: looked.plain,
            },
        );
        self
    }

    /// The basis after a snapshot of this very state was written at `seq` (its JSON's hash
    /// `hash`) on the branch it is the head of: the state rests on that row now. Plain: this
    /// code writes no unmarked snapshot of a state it built in part.
    pub(crate) fn restarted(&self, seq: u64, hash: String) -> Basis {
        match self.levels.first() {
            Some(l) if l.index == 0 => Basis::on(
                0,
                (l.branch.as_str(), l.after),
                (seq, seq),
                Looked {
                    rows: vec![(seq, hash)],
                    plain: true,
                },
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
    /// between the one taken and `upto`. A plain basis holds on probes alone (module docs).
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
        let plain = self.levels.iter().all(|l| l.plain) && !newer_through(conn, &segs, upto)?;
        for (n, level) in self.levels.iter().enumerate() {
            let Some(seg) = segs.get(level.index) else {
                return Ok(false);
            };
            if seg.branch != level.branch || seg.after != level.after {
                return Ok(false);
            }
            let hi = if n == 0 { level.hi.max(upto) } else { level.hi };
            let same = if plain {
                // The row taken is still there: without it a cold read starts lower, perhaps
                // on a row that is not plain.
                let took = level.rows.first().is_some_and(|r| r.0 == level.lo);
                let kept = !took || row_at(conn, &level.branch, level.lo)?;
                kept && !unplain_in(conn, &level.branch, level.lo, hi)?
            } else {
                db::snapshot_rows(conn, &level.branch, level.lo, hi)? == level.rows
            };
            if !same {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// SQL: whether a branch (`?1`) has a snapshot with `?2 <= seq <= ?3` that is not plain at a
/// model version (`?4`, [`db::PLAIN_SNAPSHOT`]).
pub(crate) fn unplain_probe() -> String {
    format!(
        "SELECT EXISTS (SELECT 1 FROM snapshots WHERE branch = ?1 AND seq >= ?2 AND seq <= ?3
         AND NOT {})",
        db::PLAIN_SNAPSHOT
    )
}

fn unplain_in(conn: &Connection, branch: &str, lo: u64, hi: u64) -> Result<bool, StoreError> {
    let version = i64::from(fin_core::SCHEMA_VERSION);
    let hi = i64::try_from(hi).unwrap_or(i64::MAX);
    Ok(conn
        .prepare_cached(&unplain_probe())?
        .query_row(params![branch, to_i64(lo)?, hi, version], |r| r.get(0))?)
}

/// Whether `branch` has a snapshot row at `seq` (the primary key's index, no JSON read).
fn row_at(conn: &Connection, branch: &str, seq: u64) -> Result<bool, StoreError> {
    Ok(conn
        .prepare_cached("SELECT EXISTS (SELECT 1 FROM snapshots WHERE branch = ?1 AND seq = ?2)")?
        .query_row(params![branch, to_i64(seq)?], |r| r.get(0))?)
}

/// Whether the lineage `segs` holds a record above this model version at or below `upto`.
fn newer_through(
    conn: &Connection,
    segs: &[crate::branch::lineage::LineageSeg],
    upto: u64,
) -> Result<bool, StoreError> {
    let version = i64::from(fin_core::SCHEMA_VERSION);
    for seg in segs {
        let hi = seg.through.map_or(upto, |t| t.min(upto));
        if hi <= seg.after {
            continue;
        }
        let newer: bool = conn
            .prepare_cached(crate::partial::NEWER_PROBE)?
            .query_row(
                params![seg.branch, to_i64(seg.after)?, to_i64(hi)?, version],
                |r| r.get(0),
            )?;
        if newer {
            return Ok(true);
        }
    }
    Ok(false)
}
