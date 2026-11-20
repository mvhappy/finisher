//! `Store::drop_many` (#375; sub-project 5 spec §8.3): a rejection of more origins than one
//! `drop` record may name, in one store transaction. The store sorts and dedupes the lists,
//! cuts drops-then-undrops into chunks of at most `fin_core::MAX_DROP_IDS` ids and appends one
//! plain `drop` record `<groupId>-<n>` per chunk through the one write path: all of them or
//! none. The group is a pure function of the request, so a retry finds the same records.
//!
//! Like a merge group (Decision 26), the store dedupes on `<groupId>-1` and a retry answers the
//! stored group; the group id and its record ids share the merge ids' namespace. Every record
//! carries the request's argsHash (required), so a retry tells the group's records from an
//! ordinary drop that took a record id `<groupId>-<n>` after them. The records
//! carry no group field: older readers and followers read plain `drop` records, and a follower
//! with a prefix of the group applies that prefix, as a merge's. Internal to finisherd's review
//! workflow: no RPC and no `fin` command name it (`history.drop` keeps its one record).

use std::collections::BTreeSet;

use fin_core::history::check_drop;
use fin_core::{CommittedTx, CoreError, Link, MAX_DROP_IDS};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{SqlLog, merge_id_taken};
use crate::branch::create::{check_key, key_reused, metadata_draft};
use crate::branch::index;
use crate::commit::{check_args_hash, same_author, same_scope};
use crate::db;
use crate::history;
use crate::write::WriteCtx;
use crate::{Generation, Store, StoreError};

/// The most origins one [`Store::drop_many`] names, drops and undrops together: four records
/// (at least `REVIEW_PLAN_MAX`, what one review lists).
pub const MAX_DROP_GROUP_IDS: usize = 4 * MAX_DROP_IDS;

/// [`Store::drop_many`]'s request (finisherd's `dropMany`, internal).
///
/// - `tx_id`: the idempotency key, the group id; the records are `<groupId>-<n>` and the
///   store dedupes on `<groupId>-1`;
/// - `author`: the records' author;
/// - `from`, `into`: branch references, as [`crate::DropReq`]'s;
/// - `drops`, `undrops`: origin roots, as [`crate::DropReq`]'s, at most
///   [`MAX_DROP_GROUP_IDS`] together; sorted and deduplicated, drops first, then cut into
///   records of at most `MAX_DROP_IDS` ids;
/// - `dry_run`: plan against the local database and keep nothing, on a follower too;
/// - `args_hash`: the command input's hash over the whole request, required, stored on every
///   record's intent (a retry tells the group's records by it);
/// - `source_generation`: as [`crate::DropReq`]'s, checked once for the whole group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DropManyReq {
    pub tx_id: String,
    pub author: String,
    pub from: String,
    pub into: String,
    #[serde(default)]
    pub drops: Vec<String>,
    #[serde(default)]
    pub undrops: Vec<String>,
    #[serde(default)]
    pub dry_run: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_generation: Option<Generation>,
}

/// [`Store::drop_many`]'s answer: the group's `drop` records on the target, in order (planned
/// and rolled back for a dry run); a retry answers the stored ones.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DropManyReport {
    pub group_id: String,
    pub committed: Vec<CommittedTx>,
}

/// One record's lists: `(drops, undrops)`.
type Chunk = (Vec<String>, Vec<String>);

impl Store {
    /// Appends the `drop` records `<groupId>-<n>` dropping (and undropping) origins of `from`
    /// on `into`, in one transaction, and returns them.
    ///
    /// Errors, in order: `INVALID_OP` (empty txId, no or a bad `argsHash`, no id, more than
    /// [`MAX_DROP_GROUP_IDS`] ids `{count, max}`, an id in both lists `{txId}`); a retried group
    /// id answers with its records (`IDEM_KEY_REUSED` when `<groupId>-1` is another author's,
    /// holds another kind of record, another `argsHash` or another target, and `{reason:
    /// partialGroup}` when the records found are not the request's count: an import rewind cut
    /// the group); `PROJECT_READ_ONLY`; `IDEM_KEY_REUSED` when the group id or a record's id is
    /// a merge's id, or a record's id another record's txId; then as [`Store::drop`], checked
    /// once for the whole group. Nothing is written on any error.
    pub fn drop_many(&mut self, r: DropManyReq) -> Result<DropManyReport, StoreError> {
        self.drop_group(r, MAX_DROP_IDS)
    }

    /// [`Store::drop_many`] with records of at most `chunk` ids (1 to `MAX_DROP_IDS`), so a
    /// test cuts a group of a few origins.
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn drop_many_in_chunks_for_test(
        &mut self,
        r: DropManyReq,
        chunk: usize,
    ) -> Result<DropManyReport, StoreError> {
        self.drop_group(r, chunk.clamp(1, MAX_DROP_IDS))
    }

    fn drop_group(&mut self, r: DropManyReq, chunk: usize) -> Result<DropManyReport, StoreError> {
        check_key(&r.tx_id)?;
        let Some(args_hash) = r.args_hash.as_deref() else {
            return Err(
                CoreError::new("INVALID_OP", "a drop group carries an argsHash")
                    .with_details(json!({ "field": "argsHash", "txId": r.tx_id }))
                    .with_fix("send the blake3 hash of the whole request as blake3:<hex>")
                    .into(),
            );
        };
        check_args_hash(Some(args_hash), &r.tx_id)?;
        let chunks = cut(&r, chunk)?;
        let first = record_id(&r.tx_id, 1);
        loop {
            if let Some(committed) = self.write(&first, r.dry_run, |ctx| plan(ctx, &r, &chunks))? {
                return Ok(DropManyReport {
                    group_id: r.tx_id.clone(),
                    committed,
                });
            }
            // Deduped; gone again (an import rewound it since): the group runs again.
            if let Some(existing) = db::find_tx(&self.conn, &first)? {
                return self.dropped_before(&r, chunks.len(), existing);
            }
        }
    }

    /// The answer to a retried group: its records as committed, `count` of them. A record of
    /// the group is a `drop` on the first's branch at the next rev, by the same author, with
    /// the request's argsHash (every record carries it): an ordinary drop that took a record
    /// id `<g>-<n>` is never one.
    fn dropped_before(
        &self,
        r: &DropManyReq,
        count: usize,
        existing: CommittedTx,
    ) -> Result<DropManyReport, StoreError> {
        // The author first (D3, #305): another principal's record is never described further.
        let existing = same_author(&r.author, existing)?;
        if !matches!(existing.link.as_deref(), Some(Link::Drop { .. })) {
            return Err(key_reused(&existing));
        }
        let into = existing.tx.branch.clone();
        let first = same_scope(
            &self.conn,
            &r.author,
            r.args_hash.as_deref(),
            &r.into,
            &into,
            existing,
        )?;
        let ours = |c: &CommittedTx| {
            matches!(c.link.as_deref(), Some(Link::Drop { .. }))
                && c.tx.branch == into
                && c.tx.author == first.tx.author
                && c.tx.args_hash == r.args_hash
        };
        if !ours(&first) {
            // A `drop` under `<g>-1` that is not a group's (no or another argsHash).
            return Err(key_reused(&first));
        }
        let rev = first.rev;
        let mut committed = vec![first.clone()];
        // One more is read than the request writes, to tell a longer stored group.
        while committed.len() <= count {
            let n = committed.len() + 1;
            let Some(next) = db::find_tx(&self.conn, &record_id(&r.tx_id, n))? else {
                break;
            };
            if next.rev != rev + n as u64 - 1 || !ours(&next) {
                break;
            }
            committed.push(next);
        }
        if committed.len() != count {
            return Err(partial_group(&r.tx_id, committed.len(), count));
        }
        Ok(DropManyReport {
            group_id: r.tx_id.clone(),
            committed,
        })
    }
}

/// Record `n` (from 1) of group `group_id`.
fn record_id(group_id: &str, n: usize) -> String {
    format!("{group_id}-{n}")
}

/// The request's records: the lists sorted and deduplicated, drops then undrops cut into
/// chunks of at most `chunk` ids. `INVALID_OP` for no id, too many, or an id in both lists.
fn cut(r: &DropManyReq, chunk: usize) -> Result<Vec<Chunk>, StoreError> {
    let drops: BTreeSet<&String> = r.drops.iter().collect();
    let undrops: BTreeSet<&String> = r.undrops.iter().collect();
    if drops.is_empty() && undrops.is_empty() {
        return Err(CoreError::new(
            "INVALID_OP",
            "a drop names at least one transaction to drop or undrop",
        )
        .with_fix("name the transactions (their origin txIds) to drop or undrop")
        .into());
    }
    let n = drops.len() + undrops.len();
    if n > MAX_DROP_GROUP_IDS {
        return Err(CoreError::new(
            "INVALID_OP",
            format!("a drop group names at most {MAX_DROP_GROUP_IDS} transactions, not {n}"),
        )
        .with_details(json!({ "count": n, "max": MAX_DROP_GROUP_IDS }))
        .with_fix("review the branch in several parts")
        .into());
    }
    if let Some(both) = drops.intersection(&undrops).next() {
        return Err(CoreError::new(
            "INVALID_OP",
            format!("transaction {both} is both dropped and undropped"),
        )
        .with_details(json!({ "txId": both }))
        .with_fix("name each transaction in one list only")
        .into());
    }
    let ids: Vec<(&String, bool)> = drops
        .into_iter()
        .map(|id| (id, true))
        .chain(undrops.into_iter().map(|id| (id, false)))
        .collect();
    Ok(ids
        .chunks(chunk)
        .map(|c| {
            let of = |drop: bool| {
                c.iter()
                    .filter(|x| x.1 == drop)
                    .map(|x| x.0.clone())
                    .collect()
            };
            (of(true), of(false))
        })
        .collect())
}

/// `IDEM_KEY_REUSED {reason: partialGroup}`: the group's records found are not `expected`.
fn partial_group(group_id: &str, found: usize, expected: usize) -> StoreError {
    CoreError::new(
        "IDEM_KEY_REUSED",
        format!(
            "drop group {group_id} does not hold the {expected} records this request writes ({found} found)"
        ),
    )
    .with_details(json!({
        "txId": record_id(group_id, 1),
        "groupId": group_id,
        "reason": "partialGroup",
        "records": found,
        "expected": expected,
    }))
    .with_fix("use a new idempotency key (txId) for the rejection")
    .into()
}

/// A txId the group would write that another record holds already: `IDEM_KEY_REUSED`.
fn taken(conn: &rusqlite::Connection, tx_id: &str, group_id: &str) -> Result<(), StoreError> {
    let Some(existing) = db::find_tx(conn, tx_id)? else {
        return Ok(());
    };
    Err(CoreError::new(
        "IDEM_KEY_REUSED",
        format!("drop group {group_id} would write txId {tx_id}, which another record holds"),
    )
    .with_details(json!({
        "txId": tx_id,
        "groupId": group_id,
        "rev": existing.rev,
        "branch": existing.tx.branch,
    }))
    .with_fix("use a new idempotency key (txId) for the rejection")
    .into())
}

fn plan(
    ctx: &mut WriteCtx<'_>,
    r: &DropManyReq,
    chunks: &[Chunk],
) -> Result<Vec<CommittedTx>, StoreError> {
    let txn = ctx.txn;
    // The group's ids against the merge ids' namespace; `<g>-1` was deduped by the write.
    merge_id_taken(txn, &r.tx_id)?;
    for n in 1..=chunks.len() {
        let id = record_id(&r.tx_id, n);
        merge_id_taken(txn, &id)?;
        if n > 1 {
            taken(txn, &id, &r.tx_id)?;
        }
    }
    let into = ctx.target(&r.into)?.id;
    let from = index::resolve(txn, &r.from)?.id;
    // One transaction: one check pins every record (#355).
    if let Some(g) = &r.source_generation {
        history::check(txn, &from, g, u64::MAX)?;
    }
    // The chunks' ids are disjoint: one check of the whole lists is each record's.
    let (drops, undrops): (Vec<String>, Vec<String>) =
        chunks
            .iter()
            .fold((vec![], vec![]), |(mut d, mut u), (cd, cu)| {
                d.extend_from_slice(cd);
                u.extend_from_slice(cu);
                (d, u)
            });
    check_drop(&SqlLog::new(txn), &from, &into, &drops, &undrops)?;
    let mut committed = Vec::with_capacity(chunks.len());
    for (i, (d, u)) in chunks.iter().enumerate() {
        let id = record_id(&r.tx_id, i + 1);
        let link = Link::new_drop(from.clone(), d.clone(), u.clone())?;
        let mut draft = metadata_draft(ctx, &into, &id, &r.author, link.clone())?;
        draft.intent.args_hash = r.args_hash.clone();
        let c = ctx.append(draft)?;
        // What was written reads back as the link it was built from.
        if c.link.as_deref() != Some(&link) {
            return Err(CoreError::new(
                "DB_ERROR",
                format!("the drop record {id} does not read back as written"),
            )
            .into());
        }
        committed.push(c);
    }
    Ok(committed)
}
