//! [`compute`]: the branch index and the inert marks from the log alone.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use fin_core::branch::{Absorbed, BranchIndex, MAIN};
use fin_core::{Link, RecordKind};
use rusqlite::{Connection, params};

use super::{Derived, merged_branches, with_merged};
use crate::StoreError;
use crate::branch::index;
use crate::db::{self, to_u64};

/// The last fold of one record ([`compute`]).
enum Outcome {
    /// The index refuses it (why).
    Unfit(String),
    /// A `branch` record that made, or took, id `0` when folded.
    Branch(String),
    /// A `branch` record that lost id `0` to the record `1` when folded.
    Lost(String, String),
    /// A `branchSet` record applied to id `0` while record `1` held it.
    Set(String, String),
}

/// Rebuilds the branch index from the `branch` and `branchSet` records reachable from
/// `main`, parents before children, and finds the records that take no effect. A format-4
/// branch's `branch` record is the first record of its own log (U2 stage 2, spec 4 §4.9.2):
/// its log is folded after its parent's ([`first_records`]); an older folder's is on the
/// parent's log, which makes the child as it is folded. The records that take no effect:
/// - one the index refuses, or a `branch` record whose `forkHash` is not its parent's
///   record (`INVALID_FORMAT: …`);
/// - a `branch` record that does not hold its id in the final index: it lost an id
///   collision (Decision 33: the higher `epoch`, then the lower `txHash`, holds the id, in
///   any fold order), to whichever record holds the id at the end, also when it lost to an
///   earlier holder first (`ID_COLLISION: …`, naming the final holder);
/// - a `branchSet` record applied to a holder that lost its id later (its effect went with
///   it; named the same way).
///
/// A branch that holds an id after another is folded again, as its rows are the holder's.
/// Each branch's `merged` flag follows from the `merge` records ([`merged_branches`]). Reads
/// only, and a function of the log alone, so every follower and a rebuild derive
/// the same: [`recompute`] writes the result (import after every pass that folded a `branch`
/// or `branchSet` record, and after every orphaning), verify compares it.
pub(crate) fn compute(conn: &Connection) -> Result<Derived, StoreError> {
    let kinds = [
        db::kind_text(RecordKind::Branch)?,
        db::kind_text(RecordKind::BranchSet)?,
    ];
    let kids = first_records(conn)?;
    let mut followed: HashSet<String> = HashSet::new();
    let mut ix = BranchIndex::with_main();
    let mut last: BTreeMap<String, Outcome> = BTreeMap::new();
    let mut work = VecDeque::from([MAIN.to_string()]);
    let mut stmt = conn.prepare(
        "SELECT seq, record_bytes, tx_hash FROM txs WHERE branch = ?1 AND kind IN (?2, ?3)
         ORDER BY seq",
    )?;
    let mut folds = 0usize;
    while let Some(branch) = work.pop_front() {
        // A branch is folded again only when another record took its id; each record wins
        // at most once per order, so this ends. The bound only guards the loop.
        folds += 1;
        if folds > 1_000_000 {
            break;
        }
        let rows: Vec<(i64, Vec<u8>, String)> = stmt
            .query_map(params![branch, kinds[0], kinds[1]], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?
            .collect::<Result<_, _>>()?;
        for (seq, bytes, hash) in rows {
            let seq = to_u64(seq)?;
            let rec = db::parse_record(Some(seq), &bytes)?;
            let mut next = ix.clone();
            let outcome = match next.absorb(&branch, seq, &rec, &hash) {
                Err(e) => Outcome::Unfit(e.message),
                Ok(Absorbed::Nothing) => continue,
                Ok(Absorbed::Set(id)) => {
                    let holder = next
                        .get(&id)
                        .and_then(|i| i.record.clone())
                        .unwrap_or_default();
                    ix = next;
                    Outcome::Set(id, holder)
                }
                Ok(Absorbed::Lost { id, winner }) => Outcome::Lost(id, winner),
                Ok(Absorbed::Made(id) | Absorbed::Replaced { id, .. }) => {
                    let info = next.get(&id).cloned().ok_or_else(|| index::missing(&id))?;
                    match index::bad_fork(conn, &ix, &info)? {
                        Some(why) => Outcome::Unfit(why),
                        None => {
                            ix = next;
                            // Folded once more only if not queued already: a fold of a
                            // queued branch would meet its children's records twice. A
                            // format-4 record is its own branch's first: its later records
                            // are the rest of this fold.
                            if id != branch && !work.contains(&id) {
                                work.push_back(id.clone());
                            }
                            Outcome::Branch(id)
                        }
                    }
                }
            };
            last.insert(hash, outcome);
        }
        // Format-4 children start on their own logs: folded once, after their parent.
        for kid in kids.get(&branch).into_iter().flatten() {
            if followed.insert(kid.clone()) && !work.contains(kid) {
                work.push_back(kid.clone());
            }
        }
    }
    let holder = |id: &str| ix.get(id).and_then(|i| i.record.clone());
    let mut ignored = BTreeMap::new();
    for (hash, outcome) in last {
        let why = match outcome {
            Outcome::Unfit(why) => Some(index::unfit(&why)),
            Outcome::Branch(id) => match holder(&id) {
                Some(h) if h != hash => Some(index::collision(&id, &h)),
                _ => None,
            },
            Outcome::Lost(id, winner) => match holder(&id) {
                Some(h) if h == hash => None,
                Some(h) => Some(index::collision(&id, &h)),
                None => Some(index::collision(&id, &winner)),
            },
            Outcome::Set(id, at) => match holder(&id) {
                Some(h) if h == at => None,
                Some(h) => Some(index::collision(&id, &h)),
                None => Some(index::collision(&id, &at)),
            },
        };
        if let Some(why) = why {
            ignored.insert(hash, why);
        }
    }
    let merged = merged_branches(conn, &ix, None, false)?;
    let index = with_merged(&ix, &merged);
    Ok(Derived { index, ignored })
}

/// The format-4 branches by parent: each log whose `branch` record names its own branch and
/// a `parent` (its first record), children in seq, then id, order.
fn first_records(conn: &Connection) -> Result<HashMap<String, Vec<String>>, StoreError> {
    let mut stmt = conn.prepare(
        "SELECT branch, seq, record_bytes FROM txs WHERE kind = ?1 ORDER BY seq, branch",
    )?;
    let rows: Vec<(String, i64, Vec<u8>)> = stmt
        .query_map(params![db::kind_text(RecordKind::Branch)?], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    for (branch, seq, bytes) in rows {
        let Ok(rec) = db::parse_record(Some(to_u64(seq)?), &bytes) else {
            continue;
        };
        if let Ok(Link::Branch {
            branch_id,
            parent: Some(parent),
            ..
        }) = rec.link()
            && branch_id == branch
        {
            let v = out.entry(parent).or_default();
            if !v.contains(&branch) {
                v.push(branch);
            }
        }
    }
    Ok(out)
}
