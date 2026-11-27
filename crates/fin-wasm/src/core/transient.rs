//! Transient overlays (#321, arch D50, Task 6): a drag's candidate edit, drawn over the pending
//! queue by every frame and never sent. A drag makes a new candidate on every pointer move;
//! proposing each would flood the queue and the server, and drawing none would leave the picture
//! still until the drop. On the drop the editor clears the overlay and proposes the final ops.
//!
//! - **Keys.** [`Session::set_transient`] replaces the overlay of a key (never stacks on it) and
//!   [`Session::clear_transient`] removes it. The local drag is `"self"`; other senders' drags
//!   (Task 9, `@finisher/preview` `Presence`) are keyed `p0`…`p6` by rank, so a drag is
//!   described once, as ops, for the dragger and for everyone watching.
//! - **Never state.** An overlay is never queued, never sent and never an event: `pending()`,
//!   `take_events()`, the committed [`crate::core::session::state_hash`] and
//!   [`Session::speculative_hash`] (the queue's state) do not see it. Frames, audio and the
//!   timeline's end ([`Session::drawn`]) do. With no overlay drawn nothing is cloned or computed
//!   and [`Session::drawn`] *is* the speculative state.
//! - **Order.** After the queue: other senders' overlays in key order, then `"self"` last, each
//!   over the result of the one before. `Presence` ranks the others by when each drag began on
//!   that screen (ties by connection) and keeps one of the [`TRANSIENT_MAX`] for `"self"` (Fable
//!   ruling, 2026-11-27), so no order of keys is the same on every screen; a fixed place for
//!   `"self"` is a rule every screen applies alike: everyone's own drag is drawn over the
//!   others' (what the user drags is what they see under the pointer), the others always in one
//!   order beneath it.
//!   Two screens may still compose two interacting drags differently: both are transient, and
//!   what the server commits on the drops decides.
//! - **How it applies.** As the queue's txs are applied: normalized
//!   ([`fin_core::normalize`]), [`fin_core::ApplyMode::Client`], ids from
//!   [`fin_core::MemIds::after`] the state it applies over, the session's measurer. Its ops name
//!   a pending entity as a proposal does, `{"pending": txId, "placeholder": "$x"}` (and the
//!   parameter path form, [`crate::core::pending_refs`]), resolved against the queue at each
//!   draw; a bare speculative id is refused as a proposal refuses it. A reference to a tx that
//!   resolved this session (the last [`crate::core::pending::RESOLVED_KEPT`]) is written as its
//!   real ids when the overlay is set.
//! - **Checked when set.** Every op is decoded and normalized at once; only a reference to a tx
//!   that is neither drawn now nor known resolved is let through (it is not drawn until it is).
//!   A placeholder its drawn or resolved tx does not bind is `NOT_FOUND`.
//! - **Not drawn, not reported.** One that fails to apply (a foreign commit can make a drag
//!   momentarily invalid; a reference to a tx no longer drawn) is skipped, and the rest still
//!   apply. It stays set, and is drawn again once it applies.
//! - **Follows the state.** Every change of the speculative state (a record, a propose, a
//!   withdraw, a send, a refusal, a re-measure) redraws the overlays over the new one, eagerly,
//!   so a frame never shows one over a stale base. When a record resolves a pending tx, each
//!   overlay's references to it are rewritten to its real ids.
//! - **Bounds.** At most [`TRANSIENT_MAX`] overlays (a new key past them is `PENDING_FULL
//!   {limit, have, what: "overlays"}`: clear one first), each at most [`TRANSIENT_MAX_OPS`] ops
//!   and [`TRANSIENT_MAX_BYTES`] of op JSON as passed (`TRANSIENT_TOO_LARGE {limit, have, what:
//!   "ops" | "bytes"}`: it never fits on a retry); a refused call changes nothing. Malformed ops
//!   are `INVALID_FORMAT`, as a malformed proposal's.
//! - **Cost.** Every redraw applies every overlay (at most 8 × 16 ops). If 8 overlays at 30 Hz
//!   ever matter, the next step is a per-key cache of each overlay's result over its base.
//! - **On a read-only copy too.** An overlay is only drawn, so a partial copy
//!   ([`Session::writable`]) still draws other senders' drags.

use std::collections::BTreeMap;

use fin_core::{ApplyEnv, CoreError, Op, Project, SCHEMA_VERSION, TextMeasurer, Tx};
use serde_json::{Map, Value, json};

use crate::core::pending::{Event, Pending};
use crate::core::pending_names::{ns, strip_ops};
use crate::core::pending_rebase::apply_in;
use crate::core::pending_refs::{Drawn, decode, not_found};
use crate::core::session::Session;

/// The most overlays a session holds.
pub const TRANSIENT_MAX: usize = 8;
/// The most ops one overlay holds.
pub const TRANSIENT_MAX_OPS: usize = 16;
/// The most op JSON (in bytes, as passed) one overlay holds.
pub const TRANSIENT_MAX_BYTES: usize = 16 * 1024;

/// The namespace of an overlay's own placeholders while its references are decoded: no queue
/// ordinal reaches it.
const OWN: u64 = u64::MAX;

/// The namespaces of the stand-ins for txs not drawn while an overlay is checked (counting down
/// from here): no queue ordinal reaches them either.
const ABSENT_ORD: u64 = u64::MAX - 1;

/// The id a reference to a tx not drawn stands as while its overlay is checked; never applied.
const ABSENT_ID: &str = "\u{1}absent";

/// The local drag's key, drawn last.
pub const SELF: &str = "self";

/// The overlays by key, as set, and what they draw.
#[derive(Debug, Default)]
pub struct Transient {
    overlays: BTreeMap<String, Vec<Value>>,
    /// `None` while none is drawn: the drawn state is the speculative one.
    drawn: Option<Project>,
}

/// `PENDING_FULL {limit, have, what: "overlays"}`: a new key past [`TRANSIENT_MAX`].
fn full(have: usize) -> CoreError {
    CoreError::new(
        "PENDING_FULL",
        format!("the session would hold {have} drag overlays, past its limit of {TRANSIENT_MAX}"),
    )
    .with_details(json!({ "limit": TRANSIENT_MAX, "have": have, "what": "overlays" }))
    .with_fix("clear another overlay first")
}

/// `TRANSIENT_TOO_LARGE {limit, have, what}`: one overlay holds more `what` (`ops`, `bytes`).
fn too_large(limit: usize, have: usize, what: &str) -> CoreError {
    CoreError::new(
        "TRANSIENT_TOO_LARGE",
        format!("the drag overlay holds {have} {what}, past its limit of {limit}"),
    )
    .with_details(json!({ "limit": limit, "have": have, "what": what }))
    .with_fix("describe the drag with fewer ops")
}

/// `INVALID_FORMAT` for overlay ops that do not decode.
fn invalid(reason: impl std::fmt::Display) -> CoreError {
    CoreError::new(
        "INVALID_FORMAT",
        format!("the overlay does not decode: {reason}"),
    )
    .with_details(json!({ "what": "transient", "reason": reason.to_string() }))
    .with_fix("pass a non-empty key and a JSON array of ops")
}

/// The drawn pending txs, for references.
fn drawn_of(p: &Pending) -> Vec<Drawn<'_>> {
    p.entries
        .iter()
        .filter_map(|e| Some((e.tx_id.as_str(), e.ord, e.bindings.as_ref()?)))
        .collect()
}

/// `raw` as ops over the queue `drawn`: each pending reference its speculative id, normalized.
fn prepare(key: &str, raw: &[Value], drawn: &[Drawn<'_>]) -> Result<Tx, CoreError> {
    let (mut ops, _) = decode(raw.to_vec(), drawn, OWN).map_err(|e| {
        if e.code == "INVALID_FORMAT" {
            invalid(e.details["reason"].as_str().unwrap_or(&e.message))
        } else {
            e
        }
    })?;
    let names: BTreeMap<String, &String> = drawn
        .iter()
        .flat_map(|(_, ord, b)| b.iter().map(move |(ph, id)| (ns(*ord, ph), id)))
        .collect();
    for op in &mut ops {
        op.for_each_ref(|r| {
            if let Some(id) = names.get(r.as_str()) {
                r.clone_from(id);
            }
        });
    }
    let ops: Vec<Op> = strip_ops(&ops);
    fin_core::normalize(Tx {
        tx_id: format!("transient:{key}"),
        author: String::new(),
        branch: String::new(),
        base_rev: 0,
        schema_version: SCHEMA_VERSION,
        ops,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
    })
}

impl Transient {
    /// Draws every overlay over `base` (the speculative state of `queue`), skipping one that
    /// fails; nothing at all without overlays.
    fn draw(&mut self, base: &Project, queue: &Pending, m: Option<&dyn TextMeasurer>) {
        self.drawn = None;
        if self.overlays.is_empty() {
            return;
        }
        let drawn = drawn_of(queue);
        let others = self.overlays.iter().filter(|(k, _)| k.as_str() != SELF);
        for (key, raw) in others.chain(self.overlays.get_key_value(SELF)) {
            let at = self.drawn.as_ref().unwrap_or(base);
            let applied =
                prepare(key, raw, &drawn).and_then(|tx| apply_in(at, &tx, ApplyEnv::measuring(m)));
            if let Ok(a) = applied {
                self.drawn = Some(a.project);
            }
        }
    }
}

impl Session {
    /// Replaces the overlay `key` with `ops_json` (a JSON array of ops), drawn after the pending
    /// queue and never sent (module docs). Errors, each changing nothing: `INVALID_FORMAT` (an
    /// empty key, ops that do not decode), `INVALID_REQUEST` (a bare speculative id),
    /// `NOT_FOUND` (a placeholder a drawn or resolved tx does not bind), `TRANSIENT_TOO_LARGE`
    /// and `PENDING_FULL` (the bounds). Ops that do not apply now are kept and not drawn.
    pub fn set_transient(&mut self, key: &str, ops_json: &str) -> Result<(), CoreError> {
        if key.is_empty() {
            return Err(invalid("the key is empty"));
        }
        if ops_json.len() > TRANSIENT_MAX_BYTES {
            return Err(too_large(TRANSIENT_MAX_BYTES, ops_json.len(), "bytes"));
        }
        let mut raw: Vec<Value> = serde_json::from_str(ops_json).map_err(invalid)?;
        if raw.len() > TRANSIENT_MAX_OPS {
            return Err(too_large(TRANSIENT_MAX_OPS, raw.len(), "ops"));
        }
        let have = self.transient.overlays.len();
        if have >= TRANSIENT_MAX && !self.transient.overlays.contains_key(key) {
            return Err(full(have + 1));
        }
        let drawn = drawn_of(&self.pending);
        // Not drawn: written as its real ids when resolved, else a stand-in while it is checked.
        let mut absent: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        for (tx_id, placeholder) in references(&raw) {
            if drawn.iter().any(|(t, ..)| *t == tx_id) {
                continue;
            }
            match self.pending.resolution(&tx_id) {
                Some(real) if real.contains_key(&placeholder) => {
                    let real = real.clone();
                    raw.iter_mut().for_each(|v| retarget(v, &tx_id, &real));
                }
                Some(_) => {
                    let why = "resolved without binding that placeholder";
                    return Err(not_found(&tx_id, Some(&placeholder), why));
                }
                None => {
                    let stand_in = absent.entry(tx_id).or_default();
                    stand_in.insert(placeholder, ABSENT_ID.to_string());
                }
            }
        }
        let mut check = drawn;
        check.extend(
            absent
                .iter()
                .zip(0..)
                .map(|((t, b), i)| (t.as_str(), ABSENT_ORD - i, b)),
        );
        prepare(key, &raw, &check)?;
        self.transient.overlays.insert(key.to_string(), raw);
        self.redraw();
        Ok(())
    }

    /// Removes the overlay `key`, if any.
    pub fn clear_transient(&mut self, key: &str) {
        if self.transient.overlays.remove(key).is_some() {
            self.redraw();
        }
    }

    /// The state frames show: [`Session::speculative`] with the overlays that apply drawn over
    /// it (that state itself while none is drawn).
    pub fn drawn(&self) -> &Project {
        self.transient
            .drawn
            .as_ref()
            .unwrap_or_else(|| self.speculative())
    }

    /// Draws the overlays again over the speculative state, after it changed.
    pub(super) fn redraw(&mut self) {
        let base = self.pending.speculative().unwrap_or(&self.project);
        let m = self.measurer.as_deref();
        self.transient.draw(base, &self.pending, m);
    }

    /// [`Session::redraw`] after a record: each pending tx it resolved (the `resolved` events
    /// from `from` on) is named by its real ids in the overlays first.
    pub(super) fn redraw_after_record(&mut self, from: usize) {
        if self.transient.overlays.is_empty() {
            return;
        }
        for e in &self.pending.events[from..] {
            if let Event::Resolved {
                tx_id, bindings, ..
            } = e
            {
                for raw in self.transient.overlays.values_mut() {
                    raw.iter_mut().for_each(|v| retarget(v, tx_id, bindings));
                }
            }
        }
        self.redraw();
    }
}

/// Rewrites every reference under `v` to an entity of `tx_id` as its real id (`real`: the
/// record's bindings), the path form as its parameter path.
fn retarget(v: &mut Value, tx_id: &str, real: &BTreeMap<String, String>) {
    match v {
        Value::Object(m) => match resolved(m, tx_id, real) {
            Some(s) => *v = Value::String(s),
            None => m.values_mut().for_each(|x| retarget(x, tx_id, real)),
        },
        Value::Array(a) => a.iter_mut().for_each(|x| retarget(x, tx_id, real)),
        _ => {}
    }
}

/// The reference `m` is (`{pending, placeholder}`, or with `param` for the path form, as
/// [`crate::core::pending_refs`] reads them): its tx, placeholder and param.
fn reference(m: &Map<String, Value>) -> Option<(&str, &str, Option<&str>)> {
    let param = match m.len() {
        2 => None,
        3 => Some(m.get("param")?.as_str()?),
        _ => return None,
    };
    let tx = m.get("pending")?.as_str()?;
    Some((tx, m.get("placeholder")?.as_str()?, param))
}

/// What the reference `m` to `tx_id` stands as once that tx resolved, if it is one.
fn resolved(
    m: &Map<String, Value>,
    tx_id: &str,
    real: &BTreeMap<String, String>,
) -> Option<String> {
    let (tx, placeholder, param) = reference(m)?;
    let id = real.get(placeholder).filter(|_| tx == tx_id)?;
    Some(match param {
        None => id.clone(),
        Some(p) => format!("effects.{id}.{p}"),
    })
}

/// Every `(txId, placeholder)` the references under `raw` name, once each.
fn references(raw: &[Value]) -> Vec<(String, String)> {
    fn walk(v: &Value, out: &mut Vec<(String, String)>) {
        match v {
            Value::Object(m) => match reference(m) {
                Some((t, p, _)) => {
                    let r = (t.to_string(), p.to_string());
                    if !out.contains(&r) {
                        out.push(r);
                    }
                }
                None => m.values().for_each(|x| walk(x, out)),
            },
            Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    raw.iter().for_each(|v| walk(v, &mut out));
    out
}
