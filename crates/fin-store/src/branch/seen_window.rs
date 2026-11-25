//! The seen-rev window of a commit (arch D41, #303; plan `2026-11-23-arch-seen-rev.md` Task 3;
//! sub-project 4 §4.3). A tx with `seenRev` is judged over `(w, head]`, `w = min(seenRev,
//! baseRev)`, by `fin_core::rebase::judge_rewinding`; this module reads the window, checks its
//! cursor and decorates the refusals:
//! - the cursor's generation (`CommitOpts::seen_generation`, required with `seenRev`) is checked
//!   as a base's is, against `seenRev`: a cursor from a rewound line is `HISTORY_REWOUND` with
//!   `details.seenRev`, even when its rev number exists again;
//! - `seenRev` above the head is `BASE_REV_AHEAD {field: "seenRev"}`;
//! - a window longer than [`SEEN_WINDOW_MAX`] records is `CONFLICT {reason: SEEN_TOO_OLD}`,
//!   checked on the rev distance before any record is read;
//! - every `CONFLICT` of a judged write carries `details.seen` ([`SeenWindow`]), and every
//!   conflict naming a record (the rebase's too, with or without `seenRev`) carries
//!   `details.since {rev, author}`.

use fin_core::rebase::{
    Conflict, Conflicts, Judge, SEEN_WINDOW_MAX, SeenWindow, Window, judge_rewinding, own_frames,
    reasons, remap_conflict,
};
use fin_core::{ApplyMode, CommittedTx, CoreError, Diff, Link, Op, Project, Tx};
use rusqlite::{Connection, OptionalExtension};
use serde_json::{Value, json};

use crate::branch::lineage;
use crate::{Generation, StoreError, history};

#[cfg(feature = "test-hooks")]
thread_local! {
    /// Records this thread's windows decoded (`Store::seen_window_reads_for_test`).
    static READS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

fn reads(n: usize) {
    #[cfg(feature = "test-hooks")]
    READS.with(|r| r.set(r.get() + n as u64));
    #[cfg(not(feature = "test-hooks"))]
    let _ = n;
}

#[cfg(feature = "test-hooks")]
impl crate::Store {
    /// The records the seen-rev windows of this thread's commits decoded since the last call
    /// (each once: its committed form and its inverse come from one read), reset to 0.
    #[doc(hidden)]
    pub fn seen_window_reads_for_test() -> u64 {
        READS.with(|r| r.replace(0))
    }
}

/// `seenRev` without the generation it was read at: `INVALID_OP {field: seenGeneration}`;
/// then the cursor's generation, checked as a base's is ([`history::check`]), against
/// `seenRev`. A tx without `seenRev` is not checked, and a `seenGeneration` beside none is
/// ignored, not refused (#661): the server drops an agent's or MCP client's own `seenRev`
/// (`chain/seen.ts`: it stamps the window itself; without cursors configured,
/// `chain.ts`'s `dropSeenRev`, it sends the write unjudged) and leaves the payload's `seenGeneration` in the
/// commit's meta, so a refusal would refuse a write for a field the server removed. With no
/// `seenRev` there is no window, so the generation judges nothing.
pub(crate) fn check_cursor(
    conn: &Connection,
    tx: &Tx,
    seen_generation: Option<&Generation>,
) -> Result<(), StoreError> {
    let Some(seen_rev) = tx.seen_rev else {
        return Ok(());
    };
    let Some(g) = seen_generation else {
        return Err(CoreError::new(
            "INVALID_OP",
            "seenRev was sent without the generation it was read at",
        )
        .with_details(json!({ "field": "seenGeneration", "txId": tx.tx_id }))
        .with_fix("send seenGeneration, the branch generation the seenRev was read at")
        .into());
    };
    history::check(conn, &tx.branch, g, seen_rev).map_err(|e| match e {
        StoreError::Core(mut e) => {
            if let Value::Object(map) = &mut e.details {
                map.insert("seenRev".into(), json!(seen_rev));
                map.insert("baseRev".into(), json!(tx.base_rev));
            }
            StoreError::Core(e)
        }
        e => e,
    })
}

/// `seenRev` above the head: `BASE_REV_AHEAD {field: "seenRev"}`.
pub(crate) fn check_ahead(tx: &Tx, head: u64) -> Result<(), CoreError> {
    match tx.seen_rev {
        Some(seen) if seen > head => Err(CoreError::new(
            "BASE_REV_AHEAD",
            format!("seenRev {seen} is ahead of head {head}"),
        )
        .with_details(json!({
            "txId": tx.tx_id, "seenRev": seen, "head": head, "branch": tx.branch,
            "field": "seenRev",
        }))
        .with_fix("read the branch and send the rev it answered as seenRev")),
        _ => Ok(()),
    }
}

/// The window of a tx with `seenRev`: its records in rev order, `before` the base first, and
/// each record's inverse.
pub(crate) struct SeenRead {
    seen: SeenWindow,
    records: Vec<CommittedTx>,
    inverses: Vec<Vec<Op>>,
    /// Per record, whether it is her own copy (`own_copy`, #760).
    own_copies: Vec<bool>,
    /// Records `..before` are at or below the base.
    before: usize,
}

impl SeenRead {
    /// The window of `tx` (its `seenRev` checked: at most the head) on its branch, whose head
    /// is at `head`. Refused `SEEN_TOO_OLD` before any record is read when it is longer than
    /// [`SEEN_WINDOW_MAX`]. Pending diffs are filled first, as `records_since` does; each
    /// record is decoded once.
    pub(crate) fn read(
        conn: &Connection,
        tx: &Tx,
        seen_rev: u64,
        head: u64,
    ) -> Result<SeenRead, StoreError> {
        let seen = SeenWindow {
            seen_rev,
            base_rev: tx.base_rev,
            head,
            branch: tx.branch.clone(),
        };
        let w = seen_rev.min(tx.base_rev);
        if head - w > SEEN_WINDOW_MAX as u64 {
            let c = Conflicts::one(Conflict::new(&tx.tx_id, 0, reasons::SEEN_TOO_OLD, None));
            return Err(with_seen(c.into(), &seen).into());
        }
        // Under the write lock the window's end is the head: each record and its inverse from
        // one read of its bytes.
        let (records, inverses): (Vec<_>, Vec<_>) =
            lineage::records_with_inverses_since(conn, &tx.branch, w)?
                .into_iter()
                .unzip();
        reads(records.len());
        let before = records.iter().take_while(|c| c.rev <= tx.base_rev).count();
        let own_copies = records
            .iter()
            .map(|c| own_copy(conn, &tx.author, c))
            .collect();
        Ok(SeenRead {
            seen,
            records,
            inverses,
            own_copies,
            before,
        })
    }

    /// `seenThrough` of `tx`, committed at `rev` (the own-records rule, #634): the largest `t` in
    /// `[seenRev, rev]` with no compared record in `(seenRev, t]` (`own_frames`: another
    /// author's, or one of hers the judge compares as his: a copy not her own, or any record of
    /// hers above a compared one but a judged one, #746, #760),
    /// so the content of such a record is never taken as seen. The window holds every record
    /// above `seenRev`, so nothing more is read; the history it covers is fixed under the write
    /// lock, so another author's commit can only land above `rev`.
    pub(crate) fn through(&self, author: &str, rev: u64) -> u64 {
        let skip = self
            .records
            .iter()
            .take_while(|r| r.rev <= self.seen.seen_rev)
            .count();
        let above: Vec<&CommittedTx> = self.records[skip..].iter().collect();
        let frames = own_frames(author, &above, &self.own_copies[skip..]);
        above
            .iter()
            .zip(frames)
            .find(|(_, frame)| !frame)
            .map_or(rev, |(r, _)| r.rev - 1)
    }

    /// The records of `(baseRev, head]`: what the rebase runs over.
    pub(crate) fn after(&self) -> &[CommittedTx] {
        &self.records[self.before..]
    }

    /// `tx` (as sent, made at `base`; `own`, its diff there) judged over the window, the states
    /// rebuilt from `head`; for a stale tx, then its rebased ops (`rebased`) against the ones
    /// sent, canonical at the base: a write with `seenRev` is never remapped.
    pub(crate) fn judge(
        &self,
        tx: &Tx,
        own: &Diff,
        base: &Project,
        head: &Project,
        rebased: Option<&[Op]>,
    ) -> Result<(), CoreError> {
        let window = Window {
            base,
            before: &self.records[..self.before],
            after: self.after(),
            mode: Some(ApplyMode::Client),
            own_copies: &self.own_copies,
        };
        let inverses: Vec<&[Op]> = self.inverses.iter().map(Vec::as_slice).collect();
        let found =
            judge_rewinding(tx, own, &window, head, &inverses).map_err(|e| self.decorate(e))?;
        let found = found.or_else(|| {
            let rebased = rebased?;
            let sent = fin_core::canonicalize(base, tx).unwrap_or_else(|_| tx.clone());
            remap_conflict(&tx.tx_id, &sent.ops, rebased, self.after())
        });
        match found {
            Some(c) => Err(self.decorate(c.into())),
            None => Ok(()),
        }
    }

    /// `e`, the error of `tx` that did not apply (fresh at the head, or stale at its base):
    /// when the op that failed names an entity another author's record of the window removed
    /// or changed, that `CONFLICT` instead; else `e`, decorated.
    pub(crate) fn failed(&self, tx: &Tx, base: &Project, e: CoreError) -> CoreError {
        if e.code == "CONFLICT" {
            return self.decorate(e);
        }
        let Some(op) = e.details["opIndex"]
            .as_u64()
            .and_then(|i| usize::try_from(i).ok())
        else {
            return e;
        };
        let window = Window {
            base,
            before: &self.records[..self.before],
            after: self.after(),
            mode: Some(ApplyMode::Client),
            own_copies: &self.own_copies,
        };
        match Judge::failed_op(tx, op, &window) {
            Ok(Some(c)) => self.decorate(c.into()),
            _ => e,
        }
    }

    /// `e` with `details.seen` and each conflict's `since` ([`with_since`]).
    pub(crate) fn decorate(&self, e: CoreError) -> CoreError {
        with_seen(with_since(e, &self.records), &self.seen)
    }
}

/// Whether `c` is `author`'s own copy (#760): a merge or cherry-pick she made that re-ran an
/// `edit` record of hers carrying `seenRev`. A merge names the record it copied (`origin`).
/// A pick names only the origin root (and the root's hash) whatever record was picked, the
/// root or a copy of it (sp4 §4.2), so it is her own only when it can have re-run nothing but
/// the root: no recovery (`recovers`), the root on the pick's `from` branch, and no other
/// record copying the root (`record_links.origin`): every copy of a copy of the root goes
/// back to one that names the root. Any other copy is compared, which may over-refuse a pick
/// of the root made beside a copy of it, never pass one of a copy while the log holds that
/// copy (an import rewind that drops it on another branch can leave the pick looking like hers).
///
/// Read under the write lock, so light: one indexed row of the origin (its kind, author,
/// branch and record bytes, never its diff) and, for a pick, one index probe. A read that
/// fails makes the copy compared, never an error.
fn own_copy(conn: &Connection, author: &str, c: &CommittedTx) -> bool {
    if c.tx.author != author {
        return false;
    }
    let (origin, from) = match c.link.as_deref() {
        Some(Link::Merge { origin, .. }) => (origin, None),
        Some(Link::CherryPick {
            origin,
            from,
            recovers: None,
            ..
        }) => (origin, Some(from.as_str())),
        _ => return false,
    };
    judged_origin(conn, author, origin, from.map(|f| (f, c.tx.tx_id.as_str()))).unwrap_or(false)
}

/// Whether `origin` is an `edit` of `author`'s carrying `seenRev`; for a pick (`pick`: its
/// `from` and txId), also on `from`, with no record but the pick copying it ([`own_copy`]).
fn judged_origin(
    conn: &Connection,
    author: &str,
    origin: &str,
    pick: Option<(&str, &str)>,
) -> Result<bool, StoreError> {
    let row: Option<(String, String, String, Vec<u8>)> = conn
        .prepare_cached("SELECT kind, author, branch, record_bytes FROM txs WHERE tx_id = ?1")?
        .query_row([origin], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })
        .optional()?;
    let Some((kind, by, branch, bytes)) = row else {
        return Ok(false);
    };
    if kind != "edit" || by != author {
        return Ok(false);
    }
    if let Some((from, tx_id)) = pick {
        let copied = conn
            .prepare_cached("SELECT 1 FROM record_links WHERE origin = ?1 AND tx_id != ?2 LIMIT 1")?
            .query_row([origin, tx_id], |_| Ok(()))
            .optional()?
            .is_some();
        if branch != from || copied {
            return Ok(false);
        }
    }
    let record = crate::db::parse_record(None, &bytes)?;
    Ok(record.intent.author == author && record.intent.seen_rev.is_some())
}

/// `e`, a `CONFLICT`, with `details.seen`.
fn with_seen(mut e: CoreError, seen: &SeenWindow) -> CoreError {
    if e.code == "CONFLICT"
        && let Value::Object(map) = &mut e.details
    {
        map.insert("seen".into(), json!(seen));
    }
    e
}

/// `e`, a `CONFLICT`, with `details.since {rev, author}` on each of its conflicts that names a
/// record of `records` (by its txId) and has no `since` yet: whichever rule refused, the
/// conflict names the other author (D41).
pub(crate) fn with_since(mut e: CoreError, records: &[CommittedTx]) -> CoreError {
    if e.code != "CONFLICT" {
        return e;
    }
    let Some(all) = e.details.get_mut("conflicts").and_then(Value::as_array_mut) else {
        return e;
    };
    for c in all {
        let Some(against) = c.get("againstTx").and_then(Value::as_str) else {
            continue;
        };
        let Some(rec) = records.iter().find(|r| r.tx.tx_id == against) else {
            continue;
        };
        let since = json!({ "rev": rec.rev, "author": rec.tx.author });
        let Some(obj) = c.as_object_mut() else {
            continue;
        };
        let details = obj.entry("details").or_insert_with(|| json!({}));
        if let Value::Object(d) = details
            && !d.contains_key("since")
        {
            d.insert("since".into(), since);
        }
    }
    e
}

#[cfg(test)]
#[path = "seen_window_tests.rs"]
mod tests;
