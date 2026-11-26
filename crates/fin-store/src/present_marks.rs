//! The `present` marks along a lineage (#639, `fin_core::history::present`): what a merge left
//! out as already present, read by the merge planner and the merged state
//! ([`fin_core::history::LogView::present_on`]).
//!
//! From the link rows (`record_links`, kind `present`, their `targets` the txIds named; the
//! partial index `record_links_present` finds them by branch and seq) on writes and import
//! passes, whose link rows are current; else from the records themselves, as `drop` marks are
//! read ([`crate::drops_index::marks_parsed`]). Each named id is mapped to its origin root
//! the same way: an id without an `origin` is its own root, so a mark of the source's own
//! records reads one row per id and parses nothing.

use std::collections::{BTreeSet, HashSet};

use fin_core::Link;
use fin_core::branch::BranchIndex;
use fin_core::history::Lineage;
use rusqlite::{Connection, OptionalExtension, params};

use crate::StoreError;
use crate::db;
use crate::drops_index::bounds;

/// The origin roots of the txIds the `present` records on `lineage` name: from the link rows
/// when `links`, else from the records (module docs).
pub(crate) fn roots(
    conn: &Connection,
    lineage: &Lineage,
    links: bool,
) -> Result<BTreeSet<String>, StoreError> {
    let sql = if links {
        "SELECT origin FROM record_links WHERE tx_id = ?1"
    } else {
        "SELECT record_bytes FROM txs WHERE tx_id = ?1"
    };
    let mut stmt = conn.prepare_cached(sql)?;
    let mut origin_of = |id: &str| -> Result<Option<String>, StoreError> {
        if links {
            let row: Option<Option<String>> =
                stmt.query_row(params![id], |r| r.get(0)).optional()?;
            return Ok(row.flatten());
        }
        let row: Option<Vec<u8>> = stmt.query_row(params![id], |r| r.get(0)).optional()?;
        Ok(match row {
            Some(bytes) => db::parse_record(None, &bytes)?.origin,
            None => None,
        })
    };
    let mut out = BTreeSet::new();
    for mut id in named(conn, lineage, links)? {
        let mut seen = HashSet::new();
        while seen.insert(id.clone()) && seen.len() <= fin_core::history::origin::MAX_CHAIN {
            match origin_of(&id)? {
                Some(o) => id = o,
                None => break,
            }
        }
        out.insert(id);
    }
    Ok(out)
}

/// The txIds the `present` records on `lineage` name, in lineage order; from the link rows when
/// `links`, else from the records.
fn named(conn: &Connection, lineage: &Lineage, links: bool) -> Result<Vec<String>, StoreError> {
    let sql = if links {
        "SELECT targets FROM record_links
         WHERE kind = 'present' AND branch = ?1 AND seq > ?2 AND seq <= ?3 ORDER BY seq"
    } else {
        "SELECT record_bytes FROM txs
         WHERE kind = 'present' AND branch = ?1 AND seq > ?2 AND seq <= ?3 ORDER BY seq"
    };
    let mut stmt = conn.prepare_cached(sql)?;
    let mut out = Vec::new();
    for (branch, after, through) in bounds(lineage)? {
        if links {
            let rows = stmt.query_map(params![branch, after, through], |r| {
                r.get::<_, Option<String>>(0)
            })?;
            for targets in rows {
                if let Some(t) = targets? {
                    out.extend(serde_json::from_str::<Vec<String>>(&t)?);
                }
            }
            continue;
        }
        let rows = stmt.query_map(params![branch, after, through], |r| r.get::<_, Vec<u8>>(0))?;
        for bytes in rows {
            if let Link::Present { present, .. } = db::parse_record(None, &bytes?)?.link()? {
                out.extend(present);
            }
        }
    }
    Ok(out)
}

/// The txIds the `present` marks with `from = branch` name on a branch that is not `branch`'s
/// descendant (`ix`): what they merged away, as `merge` copies' origins are (Decision 22). Ids
/// of other branches' records among them never match a unit of `branch`'s own.
pub(crate) fn merged_away(
    conn: &Connection,
    ix: &BranchIndex,
    branch: &str,
) -> Result<HashSet<String>, StoreError> {
    let mut stmt = conn.prepare_cached(
        "SELECT branch, targets FROM record_links WHERE kind = 'present' AND from_branch = ?1",
    )?;
    let rows = stmt.query_map(params![branch], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
    })?;
    let mut out = HashSet::new();
    for row in rows {
        let (target, targets) = row?;
        if target == branch || ix.is_descendant(&target, branch) {
            continue;
        }
        if let Some(t) = targets {
            out.extend(serde_json::from_str::<Vec<String>>(&t)?);
        }
    }
    Ok(out)
}
