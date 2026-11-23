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
//!   core writes the speculative id now and the real id once that tx resolved.
//! - **States.** `queued`; `sent` (its send form is frozen: every retry sends those bytes);
//!   `sentUnpredicted` (a sent tx whose prediction failed: not drawn, not dropped, and the ones
//!   after it are held rather than dropped, because the server may still commit it). One is sent
//!   at a time: only the head of the queue has a send form before it is sent.
//! - **Own records.** A record whose `txId` is pending replaces the prediction whatever it says
//!   (`resolved {txId, rev, bindings}`, the record's real ids); every record recomputes the rest
//!   (`rebased {txId}`). Until the rebase of Task 4, a queued tx is re-applied as proposed and
//!   sent with `baseRev` the committed rev at that moment, so what is drawn is what is sent.
//! - **Refusals.** A queued tx that no longer applies (or names an entity of one that is gone) is
//!   removed: `dropped {txId, error, because?}`. A refused `propose` queues nothing.
//! - **In memory only.** Nothing here survives a reload (mobile decisions §1.4).

use std::collections::BTreeMap;

use fin_core::{
    ApplyEnv, ApplyMode, CoreError, MemIds, Op, Project, TextMeasurer, Tx, apply_tx_env,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::core::session::Generation;

/// Where a pending transaction is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Queued,
    Sent,
    SentUnpredicted,
}

/// One row of [`Pending::rows`], in queue order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub tx_id: String,
    pub state: State,
    pub args_hash: String,
}

/// What `propose` answers: the tx's id and its speculative bindings (placeholder to bare id).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Proposed {
    pub tx_id: String,
    pub bindings: BTreeMap<String, String>,
}

/// What the sender transmits: the tx and the snapshot's generation.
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

/// What a reference to a pending entity points at now.
#[derive(Debug, Clone)]
enum Target {
    Pending,
    Real(String),
    Gone,
}

/// `{pending, placeholder}` at `ops[op].refs_mut()[slot]`.
#[derive(Debug, Clone)]
struct Ref {
    op: usize,
    slot: usize,
    tx_id: String,
    placeholder: String,
    target: Target,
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
}

/// The string a `{pending, placeholder}` object stands as between parsing and [`Op::refs_mut`];
/// never kept, never sent.
const MARK: &str = "\u{1}pending\u{1}";

/// `INVALID_FORMAT` for a proposal that does not decode.
fn invalid(reason: impl std::fmt::Display) -> CoreError {
    CoreError::new(
        "INVALID_FORMAT",
        format!("the proposal does not decode: {reason}"),
    )
    .with_details(json!({ "what": "proposal", "reason": reason.to_string() }))
    .with_fix("pass {txId, author, branch, schemaVersion, ops}, txId non-empty")
}

fn not_found(tx_id: &str, placeholder: Option<&str>, why: &str) -> CoreError {
    CoreError::new("NOT_FOUND", format!("pending tx {tx_id} {why}"))
        .with_details(json!({ "kind": "pending", "id": tx_id, "placeholder": placeholder }))
        .with_fix("name an entity of a tx that is still pending, or its real id once resolved")
}

/// `INVALID_REQUEST` for a pending tx not in the state the call needs.
fn wrong_state(tx_id: &str, state: State, need: &str) -> CoreError {
    CoreError::new(
        "INVALID_REQUEST",
        format!("pending tx {tx_id} is {state:?}; this needs {need}"),
    )
    .with_details(json!({ "txId": tx_id, "state": state, "need": need }))
}

/// Replaces every `{pending, placeholder}` object under `v` with [`MARK`]`<n>`, pushing `n`'s
/// pair onto `found`.
fn mark(v: &mut Value, found: &mut Vec<(String, String)>) {
    match v {
        Value::Object(m) => {
            if let Some(pair) = pending_pair(m) {
                *v = Value::String(format!("{MARK}{}", found.len()));
                found.push(pair);
                return;
            }
            m.values_mut().for_each(|x| mark(x, found));
        }
        Value::Array(a) => a.iter_mut().for_each(|x| mark(x, found)),
        _ => {}
    }
}

fn pending_pair(m: &Map<String, Value>) -> Option<(String, String)> {
    if m.len() != 2 {
        return None;
    }
    let tx = m.get("pending")?.as_str()?;
    let ph = m.get("placeholder")?.as_str()?;
    Some((tx.to_string(), ph.to_string()))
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
        if self.find(&p.tx_id).is_some() {
            return Err(CoreError::new(
                "IDEM_KEY_REUSED",
                format!("tx {} is already pending", p.tx_id),
            )
            .with_details(json!({ "txId": p.tx_id }))
            .with_fix("give each proposal a new txId"));
        }
        let ops_json = serde_json::to_string(&p.ops).map_err(invalid)?;
        let args_hash = format!("blake3:{}", blake3::hash(ops_json.as_bytes()).to_hex());
        let mut found = Vec::new();
        let mut ops = Vec::with_capacity(p.ops.len());
        for mut v in p.ops {
            mark(&mut v, &mut found);
            ops.push(serde_json::from_value::<Op>(v).map_err(invalid)?);
        }
        let mut refs = Vec::with_capacity(found.len());
        for (i, op) in ops.iter_mut().enumerate() {
            for (slot, r) in op.refs_mut().into_iter().enumerate() {
                let n = r.strip_prefix(MARK).and_then(|n| n.parse::<usize>().ok());
                let Some((tx_id, placeholder)) = n.and_then(|n| found.get(n)).cloned() else {
                    continue;
                };
                let Some(b) = self.bindings(&tx_id) else {
                    return Err(not_found(
                        &tx_id,
                        Some(&placeholder),
                        "is not pending and drawn",
                    ));
                };
                let Some(id) = b.get(&placeholder) else {
                    return Err(not_found(
                        &tx_id,
                        Some(&placeholder),
                        "binds no such placeholder",
                    ));
                };
                r.clone_from(id);
                refs.push(Ref {
                    op: i,
                    slot,
                    tx_id,
                    placeholder,
                    target: Target::Pending,
                });
            }
        }
        if refs.len() != found.len() {
            return Err(invalid("a pending reference stands only where an id does"));
        }
        let mut e = Entry {
            tx_id: p.tx_id,
            author: p.author,
            branch: p.branch,
            schema_version: p.schema_version,
            ops,
            refs,
            args_hash,
            state: State::Queued,
            frozen: None,
            bindings: None,
        };
        let base = self.speculative.as_ref().unwrap_or(committed);
        let applied = apply(base, &e.tx(rev), m)?;
        e.bindings = Some(applied.bindings.clone());
        self.speculative = Some(applied.project);
        let out = Proposed {
            tx_id: e.tx_id.clone(),
            bindings: applied.bindings,
        };
        self.entries.push(e);
        Ok(out)
    }

    /// Removes a queued tx the user undid before it was sent and recomputes the rest.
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
        self.recompute(committed, rev, m, false);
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

    /// Freezes the head's send form: every retry sends those bytes.
    pub fn mark_sent(&mut self, tx_id: &str, rev: u64) -> Result<(), CoreError> {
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
        e.frozen = Some(tx);
        e.state = State::Sent;
        Ok(())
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
            self.events.push(Event::Resolved {
                tx_id: own.tx_id,
                rev,
                bindings: real.clone(),
            });
        }
        self.recompute(committed, rev, m, true);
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
    /// a sent one before it is unpredicted (then it is held, not drawn); a sent one that fails is
    /// `sentUnpredicted`. `rebased`: report each survivor as rebased.
    fn recompute(
        &mut self,
        committed: &Project,
        rev: u64,
        m: Option<&dyn TextMeasurer>,
        rebased: bool,
    ) {
        let mut spec: Option<Project> = None;
        let mut held = false;
        let mut i = 0;
        while i < self.entries.len() {
            let base = spec.as_ref().unwrap_or(committed);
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
                Err(_) if held => e.bindings = None,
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
            if rebased {
                let tx_id = self.entries[i].tx_id.clone();
                self.events.push(Event::Rebased { tx_id });
            }
            i += 1;
        }
        self.speculative = spec;
    }

    /// Writes into entry `i`'s ops the id each of its references names now; the error names the
    /// tx whose loss it is.
    fn write_refs(&mut self, i: usize) -> Result<(), Loss> {
        let (before, rest) = self.entries.split_at_mut(i);
        let e = &mut rest[0];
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
