//! Pending transactions (#321, arch D50): edits the client made and the server has not yet
//! committed, applied to a speculative copy over the committed state so a frame shows them at
//! once. [`crate::core::session::Session`] keeps the committed half and delegates here.
//!
//! - **Two states.** `committed` is the server's state at the session's rev; `speculative` is it
//!   with the queue applied in order. Frames and audio evaluate `speculative`; the state hash
//!   stays the committed one. With nothing drawn the speculative state *is* the committed one:
//!   nothing is cloned.
//! - **What a pending transaction is.** A client `Tx` with a client-made `txId`, applied as the
//!   server applies a client's ([`ApplyMode::Client`], [`MemIds::after`] the state it lands on,
//!   the session's measurer). Its `argsHash` is `blake3:<hex>` of the compact JSON of its ops as
//!   proposed, computed once, so a resend is recognised and a reuse is `IDEM_KEY_REUSED`.
//! - **Names.** Speculative ids are bare `MemIds` ids and never leave the client. A pending
//!   entity's stable name is `(txId, $placeholder)`: a later proposal names it as
//!   `{"pending": txId, "placeholder": "$x"}` wherever an id stands ([`Op::refs_mut`]), and the
//!   core writes the speculative id now and the real id once that tx resolved. A bare speculative
//!   id is refused ([`crate::core::pending_refs`]): it changes as the queue under it does.
//! - **Idempotence.** A propose of a pending txId with the same `argsHash` (a retry) returns the
//!   pending one; with another, or a txId resolved this session (the last [`RESOLVED_KEPT`]), it is
//!   `IDEM_KEY_REUSED`. This is stricter than the store's commit (Decision 26), which also
//!   compares author, kind and branch and answers a committed txId with its record: the core
//!   compares the ops only and never re-queues a txId it saw resolve.
//! - **States.** `queued`; `sent` (its send form is frozen: `mark_sent` returns it, and every
//!   retry sends those bytes);
//!   `sentUnpredicted` (a sent tx whose prediction failed: not drawn, not dropped, and the ones
//!   after it are held rather than dropped, because the server may still commit it). One is sent
//!   at a time: only the head of the queue has a send form before it is sent.
//! - **Own records.** A record whose `txId` is pending replaces the prediction whatever it says
//!   (`resolved {txId, rev, bindings}`, the record's real ids); every record recomputes the rest
//!   (`rebased {txId}`), as a withdraw does the ones after it. Until the rebase of Task 4, a
//!   queued tx is re-applied as proposed and sent with `baseRev` the committed rev at that
//!   moment, so what is drawn is what is sent. Each keeps `proposedRev`, the committed rev it was
//!   proposed at.
//! - **Refusals.** A queued tx that no longer applies is removed: `dropped {txId, error,
//!   because?}`; one that names an entity of a tx that is gone is removed even while held. A
//!   refused `propose` queues nothing.
//! - **In memory only.** Nothing here survives a reload (mobile decisions §1.4).

use std::collections::{BTreeMap, VecDeque};

use fin_core::{
    ApplyEnv, ApplyMode, CoreError, MemIds, Op, Project, TextMeasurer, Tx, apply_tx_env,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::core::pending_refs::{Drawn, Ref, Target, decode, invalid, not_found};
use crate::core::session::Generation;

/// How many txIds resolved this session are kept to refuse their reuse.
pub const RESOLVED_KEPT: usize = 1024;

/// Where a pending transaction is.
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Proposed {
    pub tx_id: String,
    pub bindings: BTreeMap<String, String>,
}

/// What the sender transmits (what `mark_sent` returned): the tx and the snapshot's generation.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SendForm {
    pub tx: Tx,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub generation: Option<Generation>,
}

/// What happened since the last drain; an open union for its readers (arch D39).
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
    /// The tx was removed: `error` is why, `because` the tx whose loss caused it.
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
struct Entry {
    tx_id: String,
    author: String,
    branch: String,
    schema_version: u32,
    /// The ops as proposed, each pending reference holding the id last written to it.
    ops: Vec<Op>,
    refs: Vec<Ref>,
    args_hash: String,
    /// The committed rev at propose.
    proposed_rev: u64,
    state: State,
    /// The send form, from `mark_sent` on.
    frozen: Option<Tx>,
    /// The speculative bindings while it is drawn.
    bindings: Option<BTreeMap<String, String>>,
}

/// A failed write or apply of a pending tx, and the earlier tx whose loss caused it (boxed: the
/// error is large).
type Loss = Box<(CoreError, Option<String>)>;
impl Entry {
    fn tx(&self, base_rev: u64) -> Tx {
        Tx {
            tx_id: self.tx_id.clone(),
            author: self.author.clone(),
            branch: self.branch.clone(),
            base_rev,
            schema_version: self.schema_version,
            ops: self.ops.clone(),
            args_hash: Some(self.args_hash.clone()),
            via: None,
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
#[derive(Debug, Default)]
pub struct Pending {
    entries: Vec<Entry>,
    /// `None` while nothing is drawn: the speculative state is the committed one.
    speculative: Option<Project>,
    events: Vec<Event>,
    /// The txIds resolved this session, the last [`RESOLVED_KEPT`].
    resolved: VecDeque<String>,
}

/// `INVALID_REQUEST` for a pending tx not in the state the call needs.
fn wrong_state(tx_id: &str, state: State, need: &str) -> CoreError {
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

fn apply(
    base: &Project,
    tx: &Tx,
    m: Option<&dyn TextMeasurer>,
) -> Result<fin_core::Applied, CoreError> {
    let mut ids = MemIds::after(base);
    apply_tx_env(
        base,
        tx,
        &mut ids,
        ApplyMode::Client,
        ApplyEnv::measuring(m),
    )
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

    fn find(&self, tx_id: &str) -> Option<usize> {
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
        if self.resolved.contains(&p.tx_id) {
            return Err(reused(&p.tx_id, "was already committed"));
        }
        if let Some(i) = self.find(&p.tx_id) {
            let e = &self.entries[i];
            if e.args_hash == args_hash {
                return Ok(e.proposed());
            }
            return Err(reused(&p.tx_id, "is already pending with other ops"));
        }
        let drawn: Vec<Drawn<'_>> = self
            .entries
            .iter()
            .filter_map(|e| Some((e.tx_id.as_str(), e.bindings.as_ref()?)))
            .collect();
        let (ops, refs) = decode(p.ops, &drawn)?;
        let mut e = Entry {
            tx_id: p.tx_id,
            author: p.author,
            branch: p.branch,
            schema_version: p.schema_version,
            ops,
            refs,
            args_hash,
            proposed_rev: rev,
            state: State::Queued,
            frozen: None,
            bindings: None,
        };
        let base = self.speculative.as_ref().unwrap_or(committed);
        let applied = apply(base, &e.tx(rev), m)?;
        e.bindings = Some(applied.bindings);
        self.speculative = Some(applied.project);
        let out = e.proposed();
        self.entries.push(e);
        Ok(out)
    }

    /// Removes a queued tx the user undid before it was sent and recomputes the rest; each one
    /// after it that survives is `rebased` (its bindings may change).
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
        let gone = self.entries.remove(i);
        self.retarget(&gone.tx_id, |_| Target::Gone);
        self.recompute(committed, rev, m, i);
        Ok(())
    }

    /// The tx to send: frozen once sent; else the head of the queue, drawn, at `rev`.
    pub fn send_form(
        &self,
        tx_id: &str,
        rev: u64,
        generation: Option<&Generation>,
    ) -> Result<SendForm, CoreError> {
        let i = self
            .find(tx_id)
            .ok_or_else(|| not_found(tx_id, None, "is not pending"))?;
        let e = &self.entries[i];
        let tx = match &e.frozen {
            Some(tx) => tx.clone(),
            None if i == 0 && e.bindings.is_some() => e.tx(rev),
            None => {
                return Err(
                    wrong_state(tx_id, e.state, "the head of the queue, predicted")
                        .with_fix("send the txs before it first; one is sent at a time"),
                );
            }
        };
        Ok(SendForm {
            tx,
            generation: generation.cloned(),
        })
    }

    /// Freezes the head's send form and returns it: the sender sends it, and every retry sends
    /// those bytes.
    pub fn mark_sent(
        &mut self,
        tx_id: &str,
        rev: u64,
        generation: Option<&Generation>,
    ) -> Result<SendForm, CoreError> {
        let i = self
            .find(tx_id)
            .ok_or_else(|| not_found(tx_id, None, "is not pending"))?;
        let e = &self.entries[i];
        if e.state != State::Queued || i != 0 || e.bindings.is_none() {
            return Err(wrong_state(
                tx_id,
                e.state,
                "the head of the queue, queued and predicted",
            ));
        }
        let tx = e.tx(rev);
        let e = &mut self.entries[i];
        e.frozen = Some(tx.clone());
        e.state = State::Sent;
        Ok(SendForm {
            tx,
            generation: generation.cloned(),
        })
    }

    /// After the session applied the record `tx_id` at `rev` (bindings `real`): resolves the
    /// pending tx it is, if any, and recomputes the rest over `committed`.
    pub fn committed(
        &mut self,
        tx_id: &str,
        real: &BTreeMap<String, String>,
        committed: &Project,
        rev: u64,
        m: Option<&dyn TextMeasurer>,
    ) {
        if self.entries.is_empty() {
            return;
        }
        if let Some(i) = self.find(tx_id) {
            let own = self.entries.remove(i);
            self.retarget(&own.tx_id, |ph| {
                real.get(ph).cloned().map_or(Target::Gone, Target::Real)
            });
            if self.resolved.len() == RESOLVED_KEPT {
                self.resolved.pop_front();
            }
            self.resolved.push_back(own.tx_id.clone());
            self.events.push(Event::Resolved {
                tx_id: own.tx_id,
                rev,
                bindings: real.clone(),
            });
        }
        self.recompute(committed, rev, m, 0);
    }

    /// Points every reference to `tx_id`'s entities at `to(placeholder)`.
    fn retarget(&mut self, tx_id: &str, to: impl Fn(&str) -> Target) {
        for r in self.entries.iter_mut().flat_map(|e| e.refs.iter_mut()) {
            if r.tx_id == tx_id {
                r.target = to(&r.placeholder);
            }
        }
    }

    /// Re-applies the queue in order over `committed`. A queued tx that fails is dropped, unless
    /// a sent one before it is unpredicted (then it is held, not drawn) and it names nothing
    /// gone; a sent one that fails is `sentUnpredicted`. Each survivor from index `rebased_from`
    /// on is reported `rebased`.
    fn recompute(
        &mut self,
        committed: &Project,
        rev: u64,
        m: Option<&dyn TextMeasurer>,
        rebased_from: usize,
    ) {
        let mut spec: Option<Project> = None;
        let mut held = false;
        let mut i = 0;
        while i < self.entries.len() {
            let base = spec.as_ref().unwrap_or(committed);
            let gone = self.entries[i]
                .refs
                .iter()
                .any(|r| matches!(r.target, Target::Gone));
            let outcome = match self.entries[i].frozen.clone() {
                Some(tx) => apply(base, &tx, m).map_err(|e| Box::new((e, None))),
                None => self.write_refs(i).and_then(|()| {
                    apply(base, &self.entries[i].tx(rev), m).map_err(|e| Box::new((e, None)))
                }),
            };
            let e = &mut self.entries[i];
            match outcome {
                Ok(applied) => {
                    e.bindings = Some(applied.bindings);
                    if e.state == State::SentUnpredicted {
                        e.state = State::Sent;
                    }
                    spec = Some(applied.project);
                }
                Err(_) if e.frozen.is_some() => {
                    e.bindings = None;
                    e.state = State::SentUnpredicted;
                    held = true;
                }
                Err(_) if held && !gone => e.bindings = None,
                Err(loss) => {
                    let (error, because) = *loss;
                    let gone = self.entries.remove(i);
                    self.retarget(&gone.tx_id, |_| Target::Gone);
                    self.events.push(Event::Dropped {
                        tx_id: gone.tx_id,
                        error,
                        because,
                    });
                    continue;
                }
            }
            if i >= rebased_from {
                let tx_id = self.entries[i].tx_id.clone();
                self.events.push(Event::Rebased { tx_id });
            }
            i += 1;
        }
        self.speculative = spec;
    }

    /// Writes into entry `i`'s ops the id each of its references names now; the error names the
    /// tx whose loss it is, a gone one first.
    fn write_refs(&mut self, i: usize) -> Result<(), Loss> {
        let (before, rest) = self.entries.split_at_mut(i);
        let e = &mut rest[0];
        if let Some(r) = e.refs.iter().find(|r| matches!(r.target, Target::Gone)) {
            let err = not_found(&r.tx_id, Some(&r.placeholder), "is gone");
            return Err(Box::new((err, Some(r.tx_id.clone()))));
        }
        for r in &e.refs {
            let id = match &r.target {
                Target::Real(id) => id.clone(),
                Target::Gone => {
                    let err = not_found(&r.tx_id, Some(&r.placeholder), "is gone");
                    return Err(Box::new((err, Some(r.tx_id.clone()))));
                }
                Target::Pending => {
                    let earlier = before.iter().find(|b| b.tx_id == r.tx_id);
                    let id = earlier
                        .and_then(|b| b.bindings.as_ref())
                        .and_then(|b| b.get(&r.placeholder));
                    match id {
                        Some(id) => id.clone(),
                        None => {
                            let err = not_found(&r.tx_id, Some(&r.placeholder), "is not drawn");
                            return Err(Box::new((err, Some(r.tx_id.clone()))));
                        }
                    }
                }
            };
            let mut slots = e.ops[r.op].refs_mut();
            if let Some(s) = slots.get_mut(r.slot) {
                **s = id;
            }
        }
        Ok(())
    }
}
