//! `txs` rows as committed txs: what [`find_tx`] and the lineage reads
//! (`crate::branch::lineage`) return, and what the read surfaces serve ([`ServedTx`]).

use fin_core::{CommittedTx, Op, SCHEMA_VERSION};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde_json::Value;

use super::records::{committed_link, parse_record_full};
use super::{to_i64, to_u64};
use crate::{ServedTx, StoreError};

const TX_COLUMNS: &str = "seq, record_bytes, diff";

fn committed_from_row(row: &Row<'_>) -> rusqlite::Result<(i64, Vec<u8>, String)> {
    Ok((row.get(0)?, row.get(1)?, row.get(2)?))
}

/// A `txs` row as a committed tx; `serve`: with a newer record's stored `intent` and diff
/// ([`ServedTx`], arch D39 plan point 6), for a read surface.
fn decode(row: (i64, Vec<u8>, String), serve: bool) -> Result<ServedTx, StoreError> {
    decode_keeping(row, serve, None)
}

/// [`decode`]; `inverse`, when given, takes the record's inverse from the same read of its
/// bytes.
fn decode_keeping(
    (seq, bytes, diff): (i64, Vec<u8>, String),
    serve: bool,
    inverse: Option<&mut Vec<Op>>,
) -> Result<ServedTx, StoreError> {
    let seq = to_u64(seq)?;
    let (mut record, read, decoded) = parse_record_full(Some(seq), &bytes, Some(&diff))?;
    if let Some(inverse) = inverse {
        *inverse = std::mem::take(&mut record.inverse);
    }
    let decoded = decoded.unwrap_or_default();
    let stored = if serve && record.schema_version > SCHEMA_VERSION {
        let mut v: Value = serde_json::from_slice(&bytes)?;
        // Not stored as JSON: the decoded diff, back in the stored intent's op indices.
        let diff = match serde_json::from_str::<Value>(&diff) {
            Ok(Value::Null) | Err(_) => {
                let dropped = read.as_ref().map_or(&[][..], |p| &p.dropped);
                let back = fin_core::upgrade::stored_diff_of(decoded.clone(), dropped);
                serde_json::to_value(&back)?
            }
            Ok(d) => d,
        };
        v.get_mut("intent").map(|tx| (tx.take(), diff))
    } else {
        None
    };
    let committed = CommittedTx {
        rev: seq,
        link: committed_link(&record)?,
        tx: record.intent,
        diff: decoded,
        bindings: record.bindings,
        min_schema_version: fin_core::upgrade::served_floor(
            record.schema_version,
            record.min_schema_version,
        ),
    };
    Ok(ServedTx::new(committed, stored))
}

pub(crate) fn find_tx(conn: &Connection, tx_id: &str) -> Result<Option<CommittedTx>, StoreError> {
    Ok(find(conn, tx_id, false)?.map(ServedTx::into_committed))
}

/// [`find_tx`] as `tx.get` serves it ([`ServedTx`]).
pub(crate) fn find_served(conn: &Connection, tx_id: &str) -> Result<Option<ServedTx>, StoreError> {
    find(conn, tx_id, true)
}

fn find(conn: &Connection, tx_id: &str, serve: bool) -> Result<Option<ServedTx>, StoreError> {
    let sql = format!("SELECT {TX_COLUMNS}, branch FROM txs WHERE tx_id = ?1");
    let read = || -> Result<Option<_>, StoreError> {
        Ok(conn
            .query_row(&sql, params![tx_id], |r| {
                Ok((committed_from_row(r)?, r.get::<_, String>(3)?))
            })
            .optional()?)
    };
    let mut row = read()?;
    if let Some(((_, _, diff), branch)) = &row
        && diff == crate::diffs::NOT_STORED
    {
        crate::diffs::fill(conn, branch)?;
        row = read()?;
    }
    row.map(|(r, _)| decode(r, serve)).transpose()
}
/// Committed txs of `branch`'s own rows with `after < rev <= through` (`None`: no upper
/// bound), in rev order, as stored: the caller fills pending diffs first
/// ([`crate::branch::lineage::records_since`], which reads a branch's whole lineage).
/// `serve`: as a read surface serves them ([`ServedTx`]).
pub(crate) fn txs_in(
    conn: &Connection,
    branch: &str,
    after: u64,
    through: Option<u64>,
    serve: bool,
) -> Result<Vec<ServedTx>, StoreError> {
    let sql = format!(
        "SELECT {TX_COLUMNS} FROM txs WHERE branch = ?1 AND seq > ?2 AND seq <= ?3 ORDER BY seq"
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let through = through.map_or(Ok(i64::MAX), to_i64)?;
    let rows = stmt.query_map(params![branch, to_i64(after)?, through], committed_from_row)?;
    rows.map(|r| decode(r?, serve)).collect()
}

/// [`txs_in`] (not served), each record with its inverse, both from one read of its bytes
/// (the seen-rev window, `crate::branch::seen_window`).
pub(crate) fn txs_with_inverses_in(
    conn: &Connection,
    branch: &str,
    after: u64,
    through: Option<u64>,
) -> Result<Vec<(CommittedTx, Vec<Op>)>, StoreError> {
    let sql = format!(
        "SELECT {TX_COLUMNS} FROM txs WHERE branch = ?1 AND seq > ?2 AND seq <= ?3 ORDER BY seq"
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let through = through.map_or(Ok(i64::MAX), to_i64)?;
    let rows = stmt.query_map(params![branch, to_i64(after)?, through], committed_from_row)?;
    rows.map(|r| {
        let mut inverse = Vec::new();
        let c = decode_keeping(r?, false, Some(&mut inverse))?;
        Ok((c.into_committed(), inverse))
    })
    .collect()
}

/// The served rows of `branch` with `after < seq <= through` whose record or diff holds
/// `needle` (a JSON string, quoted: an id as the record names it), newest first, at most
/// `limit`, and none past the first that `stop` holds for (it is the last): rows are stepped
/// one at a time, so none below it is read (`crate::branch::asset_log`).
pub(crate) fn txs_naming_in(
    conn: &Connection,
    branch: &str,
    after: u64,
    through: u64,
    needle: &str,
    limit: u64,
    stop: impl Fn(&ServedTx) -> bool,
) -> Result<(Vec<ServedTx>, bool), StoreError> {
    let sql = format!(
        "SELECT {TX_COLUMNS} FROM txs WHERE branch = ?1 AND seq > ?2 AND seq <= ?3 \
         AND (instr(record_bytes, ?4) > 0 OR instr(diff, ?5) > 0) ORDER BY seq DESC LIMIT ?6"
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map(
        params![
            branch,
            to_i64(after)?,
            to_i64(through)?,
            needle.as_bytes(),
            needle,
            to_i64(limit)?
        ],
        committed_from_row,
    )?;
    let mut out = vec![];
    for r in rows {
        let tx = decode(r?, true)?;
        let last = stop(&tx);
        out.push(tx);
        if last {
            return Ok((out, true));
        }
    }
    Ok((out, false))
}

/// How many rows `branch` holds with `after < seq <= through` (a contiguity check that reads
/// only the key).
pub(crate) fn count_in(
    conn: &Connection,
    branch: &str,
    after: u64,
    through: u64,
) -> Result<u64, StoreError> {
    let n: i64 = conn
        .prepare_cached("SELECT COUNT(*) FROM txs WHERE branch = ?1 AND seq > ?2 AND seq <= ?3")?
        .query_row(params![branch, to_i64(after)?, to_i64(through)?], |r| {
            r.get(0)
        })?;
    to_u64(n)
}
