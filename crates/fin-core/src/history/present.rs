//! What a merge left out as already present (#639, owner decision 2026-11-26): the `present`
//! marks on a target's lineage ([`crate::record::Link::Present`]).
//!
//! A merge leaves out a source record whose file facts the target's own records hold
//! (`same_file::held_by`, read at the target's head), and excludes the undos, redos and
//! reverts tied to one. The head is no record, so the merged state, which reads records only,
//! could not see that decision: the merge writes it as a mark, and the mark is what both read
//! later. A source record a mark on the target's lineage names (by txId, or by its origin
//! root: [`super::Roots::marked`]) is present there, as a copied one is: never a candidate
//! again, and an undo, redo or revert tied to it is excluded as `UNDOES_TARGET_RECORDS`. Read
//! along the lineage as `drop` marks are, so a branch forked after a mark inherits it; from
//! the records alone, so a writer, a follower and a rebuild agree.

use std::collections::{BTreeSet, HashSet};

use super::merge::TO_HEAD;
use super::origin::MAX_CHAIN;
use super::{Lineage, LogView};
use crate::error::CoreError;
use crate::record::{Link, RecordKind};

/// Every txId the `present` records on `lineage` name, in lineage order (as
/// [`super::drops::marks_from_records`] reads `drop` records): the default of
/// [`LogView::present_on`].
pub fn named_from_records<L: LogView + ?Sized>(
    log: &L,
    lineage: &Lineage,
) -> Result<Vec<String>, CoreError> {
    let mut out = Vec::new();
    for (branch, after, through) in lineage.segs.iter().rev() {
        let through = through.unwrap_or(TO_HEAD);
        if through <= *after {
            continue;
        }
        for rec in log.records(branch, *after, through)? {
            if rec.record.kind != RecordKind::Present {
                continue;
            }
            if let Link::Present { present, .. } = rec.record.link()? {
                out.extend(present);
            }
        }
    }
    Ok(out)
}

/// The origin roots of what the `present` records on `lineage` name ([`named_from_records`],
/// each id's `origin` chain followed while the log holds the record, as `origin::root` does;
/// a chain that loops or runs past `MAX_CHAIN` stops there): the default of
/// [`LogView::present_on`].
pub fn roots_from_records<L: LogView + ?Sized>(
    log: &L,
    lineage: &Lineage,
) -> Result<BTreeSet<String>, CoreError> {
    let mut out = BTreeSet::new();
    for mut id in named_from_records(log, lineage)? {
        let mut seen = HashSet::new();
        while seen.insert(id.clone()) && seen.len() <= MAX_CHAIN {
            match log.find(&id)?.and_then(|r| r.record.origin) {
                Some(o) => id = o,
                None => break,
            }
        }
        out.insert(id);
    }
    Ok(out)
}
