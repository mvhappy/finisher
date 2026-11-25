//! The seen-rev judgment of pending transactions (#599 item 2, arch D41; D50 plan Task 4, open
//! design point 5 and review fix (4)), for [`crate::core::pending`]:
//!
//! - **The stamp.** The embedder gives the author the server will stamp on the session's writes
//!   (from `auth.whoami`); without one (the default) nothing here runs and no `seenRev` is sent,
//!   as before D41 was switched on (#634).
//! - **What is sent.** With a stamp, each tx's send form carries `seenRev`, the committed rev it
//!   was proposed at, kept for its whole life (also once an earlier own edit resolving advanced
//!   the `baseRev` it is sent with), and `seenGeneration`, the session's generation, which the
//!   store requires with it (`fin_store` `CommitOpts::seen_generation`).
//! - **The judgment.** After each record (and each refusal, withdrawal or new measurer) every
//!   queued tx is judged as the store judges it sent now: its part of what is drawn, made at the
//!   head with the txs before it applied, over `(seenRev, head]` with those txs as records of
//!   its own author after the head (as they will be when it is sent), by the store's own
//!   function ([`judge_rewinding`]); records of the stamped author (the user's second device)
//!   are only followed. A refusal (`CONFLICT`: `MOVED_SINCE_SEEN`, `CHANGED_SINCE_SEEN`, …,
//!   with `details.seen` as the store adds it) drops the tx with what depends on it, and the
//!   rest are drawn and judged again.
//! - **Not judged:** the sent tx (the server answers it), a held queue (nothing is drawn), and a
//!   tx whose window is no longer held (more records than the prediction window since it was
//!   proposed, or proposed before the stamp was set): it is sent as it is and the server decides.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use fin_core::rebase::{Window, judge_rewinding};
use fin_core::{
    Applied, ApplyEnv, ApplyMode, CommittedTx, CoreError, Op, Project, TextMeasurer, Tx,
};
use serde_json::{Value, json};

use crate::core::pending::{Entry, Event, Pending};
use crate::core::pending_names::{ns, replace, strip_ops};
use crate::core::pending_rebase::apply_in;

/// The stamp and the records the pending txs' windows need.
#[derive(Debug, Default)]
pub(crate) struct Seen {
    /// The author the server stamps on the session's writes.
    stamp: Option<String>,
    /// Judgment off (tests: a twin that sends `seenRev` and lets the server decide).
    off: bool,
    /// The records after `from`, each with its inverse, oldest first.
    log: VecDeque<(CommittedTx, Vec<Op>)>,
    /// Every record above this rev is in `log`.
    from: u64,
}

/// `e` (a `CONFLICT` of `tx`, judged at the head `rev`) with `details.seen`, as the store adds it.
fn with_seen(mut e: CoreError, tx: &Tx) -> CoreError {
    if let Value::Object(map) = &mut e.details {
        let seen = json!({
            "seenRev": tx.seen_rev,
            "baseRev": tx.base_rev,
            "head": tx.base_rev,
            "branch": tx.branch,
        });
        map.insert("seen".into(), seen);
    }
    e
}

impl Pending {
    /// The author the server stamps on this session's writes (`None`: unstamped, no judgment and
    /// no `seenRev`), from the committed rev `rev` on.
    pub fn set_stamp(&mut self, stamp: Option<String>, rev: u64) {
        self.seen.stamp = stamp.filter(|s| !s.is_empty());
        self.seen.log.clear();
        self.seen.from = rev;
    }

    /// Whether the judgment runs (it does unless turned off); for tests.
    pub fn set_judging(&mut self, on: bool) {
        self.seen.off = !on;
    }

    /// The `seenRev` a send form of `e` carries: its proposing rev, when stamped.
    pub(super) fn seen_rev(&self, e: &Entry) -> Option<u64> {
        self.seen.stamp.as_ref().map(|_| e.proposed_rev)
    }

    /// Keeps record `c` and its `inverse` for the windows of the pending txs.
    pub(crate) fn log_seen(&mut self, c: &CommittedTx, inverse: &[Op]) {
        if self.seen.stamp.is_none() {
            return;
        }
        self.seen.log.push_back((c.clone(), inverse.to_vec()));
        self.trim_seen();
    }

    /// Drops the records no pending tx's window needs, and those past the prediction window.
    pub(crate) fn trim_seen(&mut self) {
        let floor = self.entries.iter().map(|e| e.proposed_rev).min();
        while let Some((c, _)) = self.seen.log.front() {
            if floor.is_some_and(|f| c.rev > f) && self.seen.log.len() <= self.window {
                break;
            }
            self.seen.from = self.seen.from.max(c.rev);
            self.seen.log.pop_front();
        }
    }

    /// Judges the queue (module docs) and drops what the server would refuse; `rebased` events
    /// since `from` are kept once per tx still pending.
    pub(crate) fn judge_seen(
        &mut self,
        committed: &Project,
        rev: u64,
        m: Option<&dyn TextMeasurer>,
        from: usize,
    ) {
        let mut dropped = false;
        while let Some((i, error)) = self.first_refused(committed, rev, m) {
            if i == 0 {
                // As the server's refusal of it sent now is answered (`mark_sent`, `reject`):
                // the frame moves to the head, the rest are rebased past its form inverted.
                self.write_over_head(committed, rev);
                let tx_id = self.entries[0].tx_id.clone();
                self.events.push(Event::Dropped {
                    tx_id,
                    error,
                    because: None,
                });
                self.drop_dependants(0);
                self.replace_head(committed, rev, None);
            } else {
                self.remove(i, Some((error, None)));
            }
            self.predict(committed, rev, m, i);
            dropped = true;
        }
        self.trim_seen();
        if !dropped {
            return;
        }
        let tail = self.events.split_off(from.min(self.events.len()));
        let mut once = BTreeSet::new();
        for ev in tail {
            if let Event::Rebased { tx_id } = &ev
                && (self.find(tx_id).is_none() || !once.insert(tx_id.clone()))
            {
                continue;
            }
            self.events.push(ev);
        }
    }

    /// The first queued tx the server would refuse, with the refusal.
    fn first_refused(
        &self,
        committed: &Project,
        rev: u64,
        m: Option<&dyn TextMeasurer>,
    ) -> Option<(usize, CoreError)> {
        let stamp = self.seen.stamp.as_deref().filter(|_| !self.seen.off)?;
        let judged = |e: &Entry| e.frozen.is_none() && e.proposed_rev >= self.seen.from;
        let floor = self
            .entries
            .iter()
            .filter(|e| judged(e))
            .map(|e| e.proposed_rev)
            .min()?;
        // Nothing of another author in any window: nothing to judge.
        if !self
            .seen
            .log
            .iter()
            .any(|(c, _)| c.rev > floor && c.tx.author != stamp)
        {
            return None;
        }
        let mut state = committed.clone();
        let mut names: BTreeMap<String, String> = BTreeMap::new();
        let mut own: Vec<(CommittedTx, Vec<Op>)> = Vec::new();
        for (j, e) in self.entries.iter().enumerate() {
            // A held queue draws nothing: the sent tx's answer comes first.
            let mut ops = e.current.clone()?;
            for (ph, id) in &names {
                replace(&mut ops, ph, id);
            }
            let mut tx = e.tx(rev, strip_ops(&ops));
            tx.author = stamp.to_string();
            tx.seen_rev = Some(e.proposed_rev);
            let applied = apply_in(&state, &tx, ApplyEnv::measuring(m)).ok()?;
            if judged(e)
                && let Some(error) = self.judge_one(&tx, &applied, &state, &own)
            {
                return Some((j, error));
            }
            names.extend(
                applied
                    .bindings
                    .iter()
                    .map(|(k, v)| (ns(e.ord, k), v.clone())),
            );
            let record = CommittedTx {
                rev: rev + 1 + j as u64,
                tx,
                diff: applied.diff,
                bindings: applied.bindings,
                link: None,
            };
            own.push((record, applied.inverse));
            state = applied.project;
        }
        None
    }

    /// The store's judgment of `tx` (made at `base`, the head with the earlier pending txs
    /// `own` applied; `applied` its apply there) over its window: the refusal, if any.
    fn judge_one(
        &self,
        tx: &Tx,
        applied: &Applied,
        base: &Project,
        own: &[(CommittedTx, Vec<Op>)],
    ) -> Option<CoreError> {
        let seen = tx.seen_rev?;
        let window: Vec<&(CommittedTx, Vec<Op>)> = self
            .seen
            .log
            .iter()
            .filter(|(c, _)| c.rev > seen)
            .chain(own)
            .collect();
        let records: Vec<CommittedTx> = window.iter().map(|(c, _)| c.clone()).collect();
        let inverses: Vec<&[Op]> = window.iter().map(|(_, i)| i.as_slice()).collect();
        let w = Window {
            base,
            before: &records,
            after: &[],
            mode: Some(ApplyMode::Client),
        };
        let e: CoreError = match judge_rewinding(tx, &applied.diff, &w, base, &inverses) {
            Ok(Some(c)) => c.into(),
            Err(e) if e.code == "CONFLICT" => e,
            // Judged clean, or not judgeable here: the server decides.
            _ => return None,
        };
        Some(with_seen(e, tx))
    }
}
