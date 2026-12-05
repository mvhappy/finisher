//! Pending transactions (#321, arch D50): edits the client made and the server has not yet
//! committed, drawn over the committed state so a frame shows them at once.
//! [`crate::core::session::Session`] keeps the committed half and delegates here; the rebase of
//! the queue is [`crate::core::pending_rebase`].
//!
//! - **Two states.** `committed` is the server's state at the session's rev; `speculative` is it
//!   with the queue drawn. Frames and audio evaluate `speculative`; the state hash stays the
//!   committed one. With nothing drawn the speculative state *is* the committed one. A drag's
//!   overlays are drawn over `speculative`, never in it ([`crate::core::transient`]).
//! - **What a pending transaction is.** A client `Tx` with a client-made `txId`, normalized as
//!   the store commits one ([`fin_core::normalize`]: a schema-1 shape upgraded) and applied as
//!   the server applies a client's ([`fin_core::ApplyMode::Client`], ids from
//!   [`fin_core::MemIds::after`], the session's measurer). Its `argsHash` is `blake3:<hex>` of
//!   the compact JSON of its ops as proposed, computed once, so a resend is recognised and a
//!   reuse is `IDEM_KEY_REUSED`.
//! - **Names.** Speculative ids are bare `MemIds` ids and never leave the client. A pending
//!   entity's stable name is `(txId, $placeholder)`: a later proposal names it as
//!   `{"pending": txId, "placeholder": "$x"}` wherever an id stands (an effect's param as a
//!   path: with `"param"`, #572), and the core writes the earlier tx's placeholder now and the
//!   real id once it resolved. A bare speculative id is refused ([`crate::core::pending_refs`]).
//! - **Idempotence.** A propose of a pending txId with the same `argsHash` (a retry) returns the
//!   pending one; with another, or a txId resolved this session (the last [`RESOLVED_KEPT`]), it is
//!   `IDEM_KEY_REUSED`. This is stricter than the store's commit (Decision 26), which also
//!   compares author, kind and branch and answers a committed txId with its record: the core
//!   compares the ops only and never re-queues a txId it saw resolve.
//! - **States.** `queued`; `sent` (its send form is frozen: `mark_sent` returns it, and every
//!   retry sends those bytes); `sentUnpredicted` (the sent tx's prediction failed: not drawn, not
//!   dropped, and the ones after it are held, because the server may still commit it; nothing
//!   new is proposed on a held queue). One is sent at a time: only the head of the queue has a
//!   send form before it is sent, its ops rebased to the head and `baseRev` the committed rev.
//! - **Rebase (Task 4).** The sent tx is predicted with the server's own function
//!   (`rebase_tx_env` from its `baseRev` over the records since, under the session's measurer):
//!   the mapped intent and the state equal the store's modulo allocated ids, and it is drawn so
//!   ([`crate::core::pending_exact`]). The queue is drawn
//!   as one transaction rebased over the records since its frame (the concat construction of the
//!   step 4.0 spike, #321). An own record replaces its prediction whatever it says
//!   (`resolved {txId, rev, bindings}`), and the rest continue from it: past its inverse in the
//!   frame, mirrored by it whenever it applied there under its ids (#599); a genuinely
//!   different record (other step sizes or another number of steps, or the `apply_in`
//!   fallback) still drops what it removes ([`crate::core::pending_resolve`]). Every record recomputes
//!   the queue (`rebased {txId}`). Each tx keeps `proposedRev`, the committed rev it was proposed
//!   at: the `seenRev` of arch D41 a stamped session sends, and judges as the store does
//!   ([`crate::core::pending_seen`]).
//! - **Refusals.** A tx whose rebase conflicts, or the sent one the server refused (`reject`),
//!   is removed with what names its entities, and the rest are rebased as if it had never been:
//!   `dropped {txId, error, because?}`. A refused `propose` queues nothing. Nothing is retried.
//! - **Bounds.** At most [`PENDING_MAX`] txs and [`PENDING_MAX_BYTES`] of op JSON
//!   (`PENDING_FULL {limit, have, what}`); past [`PREDICTION_WINDOW`] records since its
//!   `baseRev` the sent tx is no longer predicted by the server's function (still `sent`, drawn
//!   from its last prediction; still held if it was) until its answer. A held queue past as many
//!   records since its frame drops the txs behind the sent one (`PENDING_FULL` of `records`).
//! - **In memory only.** Nothing here survives a reload (mobile decisions §1.4). A client on
//!   `patches.subscribe` holds none: pending ops need `ops.subscribe`'s records.

use std::collections::{BTreeMap, VecDeque};

use fin_core::{CommittedTx, CoreError, Op, Project, TextMeasurer, Tx};
#[cfg(feature = "schema")]
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::core::pending_exact::Exact;
use crate::core::pending_names::{localize, strip_ops};
use crate::core::pending_rebase::Frame;
use crate::core::pending_refs::{Drawn, Ref, decode, invalid, not_found, own_only};
use crate::core::pending_seen::Seen;
use crate::core::session::Generation;

/// How many txIds resolved this session are kept (with their real ids) to refuse their reuse.
pub const RESOLVED_KEPT: usize = 1024;
/// The most pending txs a session holds.
pub const PENDING_MAX: usize = 64;
/// The most op JSON (as proposed, in bytes) the pending txs hold together.
pub const PENDING_MAX_BYTES: usize = 1 << 20;
/// The most records the sent tx is predicted over (since its `baseRev`).
pub const PREDICTION_WINDOW: usize = 4096;

/// Where a pending transaction is.
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[cfg_attr(feature = "schema", schemars(rename = "PendingState"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Queued,
    Sent,
    SentUnpredicted,
}

impl State {
    /// The name `details` and the rows carry.
    fn name(self) -> &'static str {
        match self {
            State::Queued => "queued",
            State::Sent => "sent",
            State::SentUnpredicted => "sentUnpredicted",
        }
    }
}

/// One row of [`Pending::rows`], in queue order.
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[cfg_attr(feature = "schema", schemars(rename = "PendingRow"))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub tx_id: String,
    pub state: State,
    pub args_hash: String,
    /// The committed rev when it was proposed.
    pub proposed_rev: u64,
}

/// What `propose` answers: the tx's id and its speculative bindings (placeholder to bare id;
/// none for a retried one not drawn now).
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[cfg_attr(feature = "schema", schemars(rename = "PendingProposed"))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Proposed {
    pub tx_id: String,
    pub bindings: BTreeMap<String, String>,
}

pub use crate::core::pending_send::SendForm;

/// The sent tx as the server's own rebase predicts it at the head: the state and its bindings
/// (the tx's own placeholders to the client's ids).
#[derive(Debug, Clone, Copy)]
pub struct SentPrediction<'a> {
    pub tx_id: &'a str,
    pub project: &'a Project,
    pub bindings: &'a BTreeMap<String, String>,
}

/// What happened since the last drain; an open union for its readers (arch D39).
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[cfg_attr(feature = "schema", schemars(rename = "PendingEvent"))]
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Event {
    /// The tx's own record arrived at `rev`; `bindings` are its real ids.
    Resolved {
        tx_id: String,
        rev: u64,
        bindings: BTreeMap<String, String>,
    },
    /// The committed state under the tx changed; it was recomputed (see `pending()`).
    Rebased { tx_id: String },
    /// The tx was removed: `error` is why. `because`, when present, is the tx the drop follows
    /// from: an earlier one dropped, withdrawn or refused (whose entities it names, or past
    /// whose removal it conflicts), or the answered sent one when the conflict (its first, the
    /// one the message names) names it (`againstTx`) or its entities, or, refused, is with the
    /// state with no record to blame; when its record binds no placeholder the tx names, or it
    /// holds the queue past the record window. Absent for a conflict with another author's
    /// record, or with the state at a committed head, and for the seen-rev judgment (#599).
    Dropped {
        tx_id: String,
        error: CoreError,
        #[serde(skip_serializing_if = "Option::is_none")]
        because: Option<String>,
    },
}

/// What the client proposes: the core adds `baseRev` and `argsHash`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Proposal {
    tx_id: String,
    author: String,
    branch: String,
    schema_version: u32,
    ops: Vec<Value>,
}

#[derive(Debug)]
pub(super) struct Entry {
    pub(super) tx_id: String,
    author: String,
    branch: String,
    schema_version: u32,
    /// Its namespace in the concat ([`crate::core::pending_names`]).
    pub(super) ord: u64,
    /// Its ops in the queue's frame, namespaced; each pending reference holds the earlier tx's
    /// namespaced placeholder, or the real id once that one resolved.
    pub(super) form: Vec<Op>,
    pub(super) refs: Vec<Ref>,
    args_hash: String,
    /// The length of its op JSON as proposed.
    bytes: usize,
    pub(super) proposed_rev: u64,
    pub(super) state: State,
    /// The send form, from `mark_sent` on.
    pub(super) frozen: Option<Tx>,
    /// Its part of the last prediction (positions at the head), while drawn.
    pub(super) current: Option<Vec<Op>>,
    /// The speculative bindings while it is drawn.
    pub(super) bindings: Option<BTreeMap<String, String>>,
}

impl Entry {
    /// The tx of `ops` (this entry's) at `base_rev`.
    pub(super) fn tx(&self, base_rev: u64, ops: Vec<Op>) -> Tx {
        Tx {
            tx_id: self.tx_id.clone(),
            author: self.author.clone(),
            branch: self.branch.clone(),
            base_rev,
            schema_version: self.schema_version,
            ops,
            args_hash: Some(self.args_hash.clone()),
            via: None,
            seen_rev: None,
            stack: None,
            subject: None,
        }
    }

    fn row(&self) -> Row {
        Row {
            tx_id: self.tx_id.clone(),
            state: self.state,
            args_hash: self.args_hash.clone(),
            proposed_rev: self.proposed_rev,
        }
    }

    fn proposed(&self) -> Proposed {
        Proposed {
            tx_id: self.tx_id.clone(),
            bindings: self.bindings.clone().unwrap_or_default(),
        }
    }
}

/// The queue and the speculative state it draws.
#[derive(Debug)]
pub struct Pending {
    pub(super) entries: Vec<Entry>,
    /// `None` while nothing is drawn: the speculative state is the committed one.
    pub(super) speculative: Option<Project>,
    pub(super) events: Vec<Event>,
    /// The txIds resolved this session with their record's bindings, the last [`RESOLVED_KEPT`].
    resolved: VecDeque<(String, BTreeMap<String, String>)>,
    /// The state the entries' forms are written over, while any is pending.
    pub(super) frame: Option<Frame>,
    /// The records applied after the frame's rev or the sent tx's `baseRev`, the older.
    pub(super) records: Vec<CommittedTx>,
    /// The sent tx's prediction by the server's function, while it is sent.
    pub(super) exact: Option<Exact>,
    next_ord: u64,
    pub(super) window: usize,
    /// The seen-rev stamp and the records its judgment needs ([`crate::core::pending_seen`]).
    pub(super) seen: Seen,
    /// What each redraw leaves for [`crate::core::changes`] ([`crate::core::changes_trail`]).
    pub(super) trail: crate::core::changes_trail::Trail,
}

impl Default for Pending {
    fn default() -> Pending {
        Pending {
            entries: Vec::new(),
            speculative: None,
            events: Vec::new(),
            resolved: VecDeque::new(),
            frame: None,
            records: Vec::new(),
            exact: None,
            next_ord: 0,
            window: PREDICTION_WINDOW,
            seen: Seen::default(),
            trail: Default::default(),
        }
    }
}

/// `INVALID_REQUEST` for a pending tx not in the state the call needs.
pub(super) fn wrong_state(tx_id: &str, state: State, need: &str) -> CoreError {
    CoreError::new(
        "INVALID_REQUEST",
        format!("pending tx {tx_id} is {}; this needs {need}", state.name()),
    )
    .with_details(json!({ "txId": tx_id, "state": state.name(), "need": need }))
}

/// `IDEM_KEY_REUSED` for a txId already used for another command.
fn reused(tx_id: &str, why: &str) -> CoreError {
    CoreError::new("IDEM_KEY_REUSED", format!("tx {tx_id} {why}"))
        .with_details(json!({ "txId": tx_id }))
        .with_fix("give each proposal a new txId")
}

/// `PENDING_FULL {limit, have, what}`: the queue would hold `have` of `what` (`transactions`,
/// `bytes` of op JSON, or `records` under a held queue), past `limit`.
pub(super) fn full(limit: usize, have: usize, what: &str) -> CoreError {
    CoreError::new(
        "PENDING_FULL",
        format!("the pending queue would hold {have} {what}, past its limit of {limit}"),
    )
    .with_details(json!({ "limit": limit, "have": have, "what": what }))
    .with_fix("wait for the server to answer the pending edits, then propose again")
}

impl Pending {
    /// The speculative state, or `None` when it is the committed one.
    pub fn speculative(&self) -> Option<&Project> {
        self.speculative.as_ref()
    }

    pub fn rows(&self) -> Vec<Row> {
        self.entries.iter().map(Entry::row).collect()
    }

    /// The speculative ids of `tx_id` while it is pending and drawn.
    pub fn bindings(&self, tx_id: &str) -> Option<&BTreeMap<String, String>> {
        self.find(tx_id)
            .and_then(|i| self.entries[i].bindings.as_ref())
    }

    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    /// The sent tx's prediction by the server's own function, while it has one.
    pub fn sent_prediction(&self) -> Option<SentPrediction<'_>> {
        let x = self.prediction()?;
        Some(SentPrediction {
            tx_id: &self.entries[0].tx_id,
            project: &x.applied.project,
            bindings: &x.applied.bindings,
        })
    }

    /// How many records the sent tx is predicted over ([`PREDICTION_WINDOW`] unless changed).
    pub fn set_window(&mut self, n: usize) {
        self.window = n;
    }

    /// The real ids of `tx_id` if it resolved this session (the last [`RESOLVED_KEPT`]).
    pub(super) fn resolution(&self, tx_id: &str) -> Option<&BTreeMap<String, String>> {
        self.resolved
            .iter()
            .find(|(t, _)| t == tx_id)
            .map(|(_, b)| b)
    }

    pub(super) fn find(&self, tx_id: &str) -> Option<usize> {
        self.entries.iter().position(|e| e.tx_id == tx_id)
    }

    /// Applies `tx_json` over the speculative state and queues it; on any error nothing is
    /// queued. `committed`/`rev`: the session's.
    pub fn propose(
        &mut self,
        tx_json: &str,
        committed: &Project,
        rev: u64,
        m: Option<&dyn TextMeasurer>,
    ) -> Result<Proposed, CoreError> {
        let p: Proposal = serde_json::from_str(tx_json).map_err(invalid)?;
        if p.tx_id.is_empty() {
            return Err(invalid("txId is empty"));
        }
        let ops_json = serde_json::to_string(&p.ops).map_err(invalid)?;
        let args_hash = format!("blake3:{}", blake3::hash(ops_json.as_bytes()).to_hex());
        if self.resolution(&p.tx_id).is_some() {
            return Err(reused(&p.tx_id, "was already committed"));
        }
        if let Some(i) = self.find(&p.tx_id) {
            let e = &self.entries[i];
            if e.args_hash == args_hash {
                return Ok(e.proposed());
            }
            return Err(reused(&p.tx_id, "is already pending with other ops"));
        }
        if self.entries.len() >= PENDING_MAX {
            return Err(full(PENDING_MAX, self.entries.len() + 1, "transactions"));
        }
        let bytes = self.entries.iter().map(|e| e.bytes).sum::<usize>() + ops_json.len();
        if bytes > PENDING_MAX_BYTES {
            return Err(full(PENDING_MAX_BYTES, bytes, "bytes"));
        }
        if let Some(e) = self.entries.first()
            && e.state == State::SentUnpredicted
        {
            return Err(
                wrong_state(&e.tx_id, e.state, "a predicted queue to write over")
                    .with_fix("wait for the sent tx's answer; the edit is made on what is drawn"),
            );
        }
        self.write_over_head(committed, rev);
        let drawn: Vec<Drawn<'_>> = self
            .entries
            .iter()
            .filter_map(|e| Some((e.tx_id.as_str(), e.ord, e.bindings.as_ref()?)))
            .collect();
        let ord = self.next_ord;
        let (form, refs) = decode(p.ops, &drawn, ord)?;
        // As the store commits a client tx: a schema-1 shape upgraded, values canonical (#574).
        let normal = fin_core::normalize(Tx {
            tx_id: p.tx_id,
            author: p.author,
            branch: p.branch,
            base_rev: rev,
            schema_version: p.schema_version,
            ops: form,
            args_hash: None,
            via: None,
            seen_rev: None,
            stack: None,
            subject: None,
        })?;
        self.entries.push(Entry {
            tx_id: normal.tx_id,
            author: normal.author,
            branch: normal.branch,
            schema_version: normal.schema_version,
            ord,
            form: normal.ops,
            refs,
            args_hash,
            bytes: ops_json.len(),
            proposed_rev: rev,
            state: State::Queued,
            frozen: None,
            current: None,
            bindings: None,
        });
        match self.draw_proposed(m) {
            Ok(()) => {
                self.next_ord += 1;
                Ok(self.entries[self.entries.len() - 1].proposed())
            }
            Err(failed) => {
                let (e, concat_id, off) = *failed;
                let gone = self.entries.pop().expect("just pushed");
                Err(localize(e, &concat_id, &gone.tx_id, off))
            }
        }
    }

    /// Removes a queued tx the user undid before it was sent, with what names its entities
    /// (dropped), and rebases the rest as if it had never been; each one after it that
    /// survives is `rebased`.
    pub fn withdraw(
        &mut self,
        tx_id: &str,
        committed: &Project,
        rev: u64,
        m: Option<&dyn TextMeasurer>,
    ) -> Result<(), CoreError> {
        let i = self
            .find(tx_id)
            .ok_or_else(|| not_found(tx_id, None, "is not pending"))?;
        if self.entries[i].state != State::Queued {
            return Err(wrong_state(tx_id, self.entries[i].state, "a queued tx"));
        }
        let from = self.events.len();
        self.remove(i, None);
        self.predict(committed, rev, m, i);
        self.judge_seen(committed, rev, m, from);
        Ok(())
    }

    /// Recomputes the queue under a new measurer `m` (#573): what it accepts or refuses may
    /// change (a caption that overflows now is dropped; a sent tx held under the old one may be
    /// predicted again). Only a tx whose drawn part or bindings changed is `rebased` (#599).
    pub fn remeasure(&mut self, committed: &Project, rev: u64, m: Option<&dyn TextMeasurer>) {
        if !self.entries.is_empty() {
            let from = self.events.len();
            self.predict_changed(committed, rev, m);
            self.judge_seen(committed, rev, m, from);
        }
    }

    /// The tx to send: frozen once sent; else the head of the queue, drawn, rebased to the head
    /// at `rev`.
    pub fn send_form(
        &self,
        tx_id: &str,
        rev: u64,
        generation: Option<&Generation>,
        floor: Option<u32>,
    ) -> Result<SendForm, CoreError> {
        let i = self
            .find(tx_id)
            .ok_or_else(|| not_found(tx_id, None, "is not pending"))?;
        let e = &self.entries[i];
        let tx = match (&e.frozen, &e.current) {
            (Some(tx), _) => tx.clone(),
            (None, Some(ops)) if i == 0 => {
                own_only(e, ops)?;
                Tx {
                    seen_rev: self.seen_rev(e),
                    ..e.tx(rev, strip_ops(ops))
                }
            }
            _ => {
                return Err(
                    wrong_state(tx_id, e.state, "the head of the queue, predicted")
                        .with_fix("send the txs before it first; one is sent at a time"),
                );
            }
        };
        Ok(SendForm::new(tx, generation, floor))
    }

    /// Freezes the head's send form and returns it: the sender sends it, and every retry sends
    /// those bytes. From now on it is predicted with the server's function from `rev`.
    pub fn mark_sent(
        &mut self,
        tx_id: &str,
        committed: &Project,
        rev: u64,
        generation: Option<&Generation>,
        floor: Option<u32>,
        m: Option<&dyn TextMeasurer>,
    ) -> Result<SendForm, CoreError> {
        let i = self
            .find(tx_id)
            .ok_or_else(|| not_found(tx_id, None, "is not pending"))?;
        let e = &self.entries[i];
        if e.state != State::Queued || i != 0 || e.current.is_none() {
            return Err(wrong_state(
                tx_id,
                e.state,
                "the head of the queue, queued and predicted",
            ));
        }
        self.write_over_head(committed, rev);
        let seen_rev = self.seen_rev(&self.entries[0]);
        let e = &mut self.entries[0];
        own_only(e, &e.form)?;
        let tx = Tx {
            seen_rev,
            ..e.tx(rev, strip_ops(&e.form))
        };
        e.frozen = Some(tx.clone());
        e.state = State::Sent;
        self.exact = Some(Exact::at(committed));
        self.predict_exact(committed, m);
        Ok(SendForm::new(tx, generation, floor))
    }

    /// After the session applied the record `c` (the state was `before`, is `committed` at
    /// `rev`): resolves the pending tx it is, if any, and recomputes the rest.
    pub fn committed(
        &mut self,
        c: &CommittedTx,
        inverse: &[Op],
        before: &Project,
        committed: &Project,
        rev: u64,
        m: Option<&dyn TextMeasurer>,
    ) {
        self.log_seen(c, inverse);
        if self.entries.is_empty() {
            return;
        }
        let from = self.events.len();
        match self.find(&c.tx.tx_id) {
            Some(0) => self.resolve(c, before, committed, rev, m),
            Some(i) => {
                // A later tx's record (an earlier connection sent it): it stands as a record by
                // another author, and the queue no longer holds it.
                self.retarget_real(i, &c.bindings);
                self.remember(&c.tx.tx_id, rev, &c.bindings);
                self.remove(i, None);
                self.records.push(c.clone());
                self.check_window(committed, rev);
                self.predict(committed, rev, m, 0);
            }
            None => {
                self.records.push(c.clone());
                self.check_window(committed, rev);
                self.predict(committed, rev, m, 0);
            }
        }
        self.judge_seen(committed, rev, m, from);
    }

    /// Reports `tx_id` resolved at `rev` and keeps it to refuse its reuse.
    pub(super) fn remember(&mut self, tx_id: &str, rev: u64, real: &BTreeMap<String, String>) {
        if self.resolved.len() == RESOLVED_KEPT {
            self.resolved.pop_front();
        }
        self.resolved.push_back((tx_id.to_string(), real.clone()));
        self.events.push(Event::Resolved {
            tx_id: tx_id.to_string(),
            rev,
            bindings: real.clone(),
        });
    }
}
