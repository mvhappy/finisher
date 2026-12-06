//! `Session` for the render worker: [`crate::core::session::Session`] behind `wasm-bindgen`.
//! Documents cross as JSON text (the RPC client already holds them as text or plain objects);
//! times are canonical rationals (`"15/4"`); revisions are JS numbers (exact integers to 2^53);
//! a failure throws the error object `{code, message, details, fix?}`.
//!
//! `writable` (#317, arch D39): whether the copy may write (read-only once it skipped something
//! a newer Finisher wrote, or once its server refused its edits finally, `serverRefused`, #720).
//! Pending transactions (#321, arch D50): `propose`, `withdraw`,
//! `pending`, `pendingBindings`, `sendForm`, `markSent`, `reject` and `takeEvents` over
//! [`crate::core::pending`]. Frames and audio show them; `stateHash` stays the committed state's
//! and `speculativeHash` the queue's. A drag (Task 6): `setTransient` and `clearTransient` over
//! [`crate::core::transient`], drawn by frames and audio after the queue, never sent, queued or
//! reported, and in neither hash.
//! Reads for a client store (sub-project 9 Task 6): `takeChanges`, `entitiesJson` and
//! `entitiesJsonByIds` over [`crate::core::changes`], of the state the queue draws.

use fin_core::{CoreError, Rational};
use serde::Serialize;
use wasm_bindgen::prelude::*;

use crate::core::session::{self, MAX_REV, invalid_rev, plan_hash};

/// `err` as a plain JS object `{code, message, details, fix?}`.
pub(crate) fn throw(err: &CoreError) -> JsValue {
    let text = serde_json::to_string(err).expect("an error serialises");
    js_sys::JSON::parse(&text).unwrap_or_else(|_| JsValue::from_str(&text))
}

/// `rev`, a JS number, as a revision: a non-negative integer no greater than [`MAX_REV`].
fn rev_of(rev: f64) -> Result<u64, JsValue> {
    #[allow(clippy::cast_precision_loss)]
    let max = MAX_REV as f64;
    if rev.is_finite() && rev.fract() == 0.0 && (0.0..=max).contains(&rev) {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        return Ok(rev as u64);
    }
    Err(throw(&invalid_rev(rev)))
}

/// A session rev as a JS number: exact, since the session never holds one above [`MAX_REV`].
#[allow(clippy::cast_precision_loss)]
fn number(rev: u64) -> f64 {
    debug_assert!(rev <= MAX_REV, "the session holds only safe revisions");
    rev as f64
}

fn time(t: &str) -> Result<Rational, JsValue> {
    t.parse().map_err(|e: CoreError| throw(&e))
}

fn json_of(v: &impl Serialize) -> String {
    serde_json::to_string(v).expect("a plan serialises")
}

/// A branch's project at a revision, kept current from `ops.subscribe`.
#[wasm_bindgen]
pub struct Session(session::Session);

#[wasm_bindgen]
impl Session {
    /// `snapshot.get`'s `project` (JSON), `rev` and `generation` (JSON, when it had one).
    #[wasm_bindgen(js_name = fromSnapshot)]
    pub fn from_snapshot(
        project_json: &str,
        rev: f64,
        generation_json: Option<String>,
    ) -> Result<Session, JsValue> {
        let rev = rev_of(rev)?;
        session::Session::from_snapshot(project_json, rev, generation_json.as_deref())
            .map(Session)
            .map_err(|e| throw(&e))
    }

    /// Applies one `ops.subscribe` item (JSON); returns the new rev. `REV_GAP` or
    /// `REPLAY_FAILED` → re-snapshot; a rev above 2^53 − 1 is `INVALID_FORMAT`.
    pub fn apply(&mut self, committed_tx_json: &str) -> Result<f64, JsValue> {
        self.0
            .apply(committed_tx_json)
            .map(number)
            .map_err(|e| throw(&e))
    }

    #[wasm_bindgen(getter)]
    pub fn rev(&self) -> f64 {
        number(self.0.rev())
    }

    /// The snapshot's generation as JSON, for `ops.subscribe`; `undefined` when it had none.
    #[wasm_bindgen(getter)]
    pub fn generation(&self) -> Option<String> {
        self.0.generation().map(json_of)
    }

    /// The frame plan of `timeline` at `t`, as JSON.
    #[wasm_bindgen(js_name = frameJson)]
    pub fn frame_json(&self, timeline: &str, t: &str) -> Result<String, JsValue> {
        let plan = self.0.frame(timeline, time(t)?).map_err(|e| throw(&e))?;
        Ok(json_of(&plan))
    }

    /// [`plan_hash`] of the frame plan of `timeline` at `t` (as `fin look` hashes it).
    #[wasm_bindgen(js_name = frameHash)]
    pub fn frame_hash(&self, timeline: &str, t: &str) -> Result<String, JsValue> {
        let plan = self.0.frame(timeline, time(t)?).map_err(|e| throw(&e))?;
        Ok(plan_hash(&plan))
    }

    /// `{rate, end, resolution}` of `timeline`, as JSON (the player's clock and end, 6F Task 16).
    #[wasm_bindgen(js_name = timelineJson)]
    pub fn timeline_json(&self, timeline: &str) -> Result<String, JsValue> {
        let info = self.0.timeline(timeline).map_err(|e| throw(&e))?;
        Ok(json_of(&info))
    }

    /// The audio plan of `timeline` over `[from, to)`, as JSON.
    #[wasm_bindgen(js_name = audioJson)]
    pub fn audio_json(&self, timeline: &str, from: &str, to: &str) -> Result<String, JsValue> {
        let plan = self
            .0
            .audio(timeline, time(from)?, time(to)?)
            .map_err(|e| throw(&e))?;
        Ok(json_of(&plan))
    }

    /// [`plan_hash`] of the audio plan of `timeline` over `[from, to)`.
    #[wasm_bindgen(js_name = audioHash)]
    pub fn audio_hash(&self, timeline: &str, from: &str, to: &str) -> Result<String, JsValue> {
        let plan = self
            .0
            .audio(timeline, time(from)?, time(to)?)
            .map_err(|e| throw(&e))?;
        Ok(plan_hash(&plan))
    }

    /// Measures captions from now on with `fonts` (a copy: the object stays the caller's).
    #[wasm_bindgen(js_name = setFonts)]
    pub fn set_fonts(&mut self, fonts: &super::fonts::FetchedFonts) {
        self.0.set_fonts(fonts.0.clone());
    }

    /// The request each measured caption of `plan_json` (this session's `frameJson`) was measured
    /// with, by item, as JSON: what the compositor's `setCaptions` takes before it draws that plan
    /// (#860). Over the drawn state (pending txs and overlays included), as the plan was.
    #[wasm_bindgen(js_name = captionRequestsJson)]
    pub fn caption_requests_json(&self, plan_json: &str) -> Result<String, JsValue> {
        let plan = crate::core::compositor::plan(plan_json).map_err(|e| throw(&e))?;
        Ok(json_of(&crate::core::captions::requests(
            self.0.drawn(),
            &plan,
        )))
    }

    /// The project's state hash: the hash the tests compare with fin-store's head (no server RPC
    /// exposes one). The committed state's, pending transactions excluded.
    #[wasm_bindgen(js_name = stateHash)]
    pub fn state_hash(&self) -> String {
        session::state_hash(self.0.project())
    }

    /// The state hash of the queue's state: the committed state with the drawn pending txs.
    /// Frames show that with the drag overlays (`setTransient`) over it; this hash leaves them out.
    #[wasm_bindgen(js_name = speculativeHash)]
    pub fn speculative_hash(&self) -> String {
        self.0.speculative_hash()
    }

    /// Whether this copy may write: returns, or throws `NEWER_FORMAT {kind: "branch", class:
    /// "additive", sinceRev, schemaVersion, supported}` once it skipped something a newer
    /// Finisher wrote (it still follows). `commitGuarded` asks it before a `tx.commit`.
    pub fn writable(&self) -> Result<(), JsValue> {
        self.0.writable().map_err(|e| throw(&e))
    }

    /// The floor to send as `tx.minSchemaVersion` beside a tx at `schemaVersion` (#720): this
    /// build's reader floor when the tx is at this build's version and the server is behind it;
    /// `undefined` otherwise. `commitGuarded` adds it; `sendForm` and `markSent` carry it.
    #[wasm_bindgen(js_name = sendFloor)]
    pub fn send_floor(&self, schema_version: u32) -> Option<u32> {
        self.0.send_floor(schema_version)
    }

    /// The server refused a write of this copy, a tx at `schemaVersion`, with `errorJson` (its
    /// error object as it arrived, #720). Throws the final `SERVER_TOO_OLD {serverSchema,
    /// clientSchema}` when the server cannot read this build's edits at all (its own
    /// `SERVER_TOO_OLD`, or a `SCHEMA_VERSION {expected}` below `schemaVersion`); from then on
    /// `writable()`, `propose`, `sendForm` and `markSent` throw it too, so nothing more is sent.
    /// Returns for any other refusal (`EDIT_TOO_NEW`: that edit only), changing nothing.
    /// `commitGuarded` calls it with every refusal of a `tx.commit`; `reject` does the same.
    #[wasm_bindgen(js_name = serverRefused)]
    pub fn server_refused(&mut self, error_json: &str, schema_version: u32) -> Result<(), JsValue> {
        let v: serde_json::Value = serde_json::from_str(error_json).unwrap_or_default();
        let error = CoreError {
            code: v
                .get("code")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            message: String::new(),
            details: v.get("details").cloned().unwrap_or_default(),
            fix: None,
            class: None,
        };
        match self.0.server_refused(&error, schema_version) {
            Some(e) => Err(throw(&e)),
            None => Ok(()),
        }
    }

    /// Applies a client tx (JSON `{txId, author, branch, schemaVersion, ops}`) speculatively and
    /// queues it; returns `{txId, bindings}` as JSON. A refused one queues nothing.
    pub fn propose(&mut self, tx_json: &str) -> Result<String, JsValue> {
        let out = self.0.propose(tx_json).map_err(|e| throw(&e))?;
        Ok(json_of(&out))
    }

    /// Removes a queued tx not yet sent; the ones after it are recomputed.
    pub fn withdraw(&mut self, tx_id: &str) -> Result<(), JsValue> {
        self.0.withdraw(tx_id).map_err(|e| throw(&e))
    }

    /// The pending txs in queue order, as JSON `[{txId, state, argsHash, proposedRev}]`.
    pub fn pending(&self) -> String {
        json_of(&self.0.pending())
    }

    /// A drawn pending tx's speculative bindings as JSON; `undefined` otherwise.
    #[wasm_bindgen(js_name = pendingBindings)]
    pub fn pending_bindings(&self, tx_id: &str) -> Option<String> {
        self.0.pending_bindings(tx_id).map(json_of)
    }

    /// The author the server stamps on this session's writes (from `auth.whoami`); `undefined`
    /// or empty: unstamped, the default. A stamped session sends each tx's proposing rev as
    /// `tx.seenRev` with `seenGeneration`, and drops (`takeEvents`) a pending tx the server would
    /// refuse for what another author changed since (arch D41). Throws `INVALID_REQUEST` when
    /// the snapshot had no generation.
    #[wasm_bindgen(js_name = setAuthor)]
    pub fn set_author(&mut self, author: Option<String>) -> Result<(), JsValue> {
        self.0.set_author(author.as_deref()).map_err(|e| throw(&e))
    }

    /// What to send for `tx_id`, as JSON `{tx, generation?, seenGeneration?}` (`tx.commit`'s
    /// payload fields; `tx.minSchemaVersion` to a server behind this build, #720); frozen once
    /// `markSent`.
    #[wasm_bindgen(js_name = sendForm)]
    pub fn send_form(&self, tx_id: &str) -> Result<String, JsValue> {
        let form = self.0.send_form(tx_id).map_err(|e| throw(&e))?;
        Ok(json_of(&form))
    }

    /// Freezes the send form of the head of the queue and returns it as JSON `{tx,
    /// generation?, seenGeneration?}`: the sender sends what this returned (every retry the same
    /// bytes).
    #[wasm_bindgen(js_name = markSent)]
    pub fn mark_sent(&mut self, tx_id: &str) -> Result<String, JsValue> {
        let form = self.0.mark_sent(tx_id).map_err(|e| throw(&e))?;
        Ok(json_of(&form))
    }

    /// The server definitively refused the sent tx `tx_id` with the error `errorJson` (`{code,
    /// message, details, fix?}`): it is dropped with what names its entities, and the rest are
    /// rebased without it (`takeEvents` reports each).
    pub fn reject(&mut self, tx_id: &str, error_json: &str) -> Result<(), JsValue> {
        let error: CoreError = serde_json::from_str(error_json).map_err(|e| {
            throw(
                &CoreError::new("INVALID_FORMAT", format!("the error does not decode: {e}"))
                    .with_details(serde_json::json!({ "what": "error", "reason": e.to_string() }))
                    .with_fix("pass the server's error object as it arrived"),
            )
        })?;
        self.0.reject(tx_id, error).map_err(|e| throw(&e))
    }

    /// Replaces the overlay `key` (`"self"`: the local drag; a sender's key for another's) with
    /// `opsJson`, a JSON array of ops (`{pending, placeholder}` names a pending entity), drawn
    /// after the queue (other senders' in key order, `"self"` last) and never sent. Throws
    /// `INVALID_FORMAT`, `INVALID_REQUEST` (a bare speculative id), `NOT_FOUND` (a placeholder
    /// its tx does not bind), `PENDING_FULL` (8 overlays) or `TRANSIENT_TOO_LARGE` (16 ops, 16
    /// KiB), changing nothing; ops that do not apply now are kept and not drawn.
    #[wasm_bindgen(js_name = setTransient)]
    pub fn set_transient(&mut self, key: &str, ops_json: &str) -> Result<(), JsValue> {
        self.0.set_transient(key, ops_json).map_err(|e| throw(&e))
    }

    /// Removes the overlay `key`, if any.
    #[wasm_bindgen(js_name = clearTransient)]
    pub fn clear_transient(&mut self, key: &str) {
        self.0.clear_transient(key);
    }

    /// What happened since the last call, as a JSON array of `resolved`, `rebased` and
    /// `dropped` events (an open union: skip a `type` you do not know).
    #[wasm_bindgen(js_name = takeEvents)]
    pub fn take_events(&mut self) -> String {
        json_of(&self.0.take_events())
    }

    /// What changed in the state the queue draws since the last call, as JSON `{all, project,
    /// changed, shifts}`: read `changed` (ids by kind) again with `entitiesJsonByIds`, an id
    /// that does not come back being gone, and move every other item on a shift's `track`
    /// starting at or after `from` by `by`, the shifts in order. `project`: the project's own
    /// part changed. `all` (the first call, and past 4096 entries): read `entitiesJson` instead.
    #[wasm_bindgen(js_name = takeChanges)]
    pub fn take_changes(&mut self) -> String {
        json_of(&self.0.take_changes())
    }

    /// The project as a store keeps it, as JSON `{project, entities}`: its own part, and every
    /// asset, bin, style, timeline, track and item as `patches.subscribe` upserts one.
    #[wasm_bindgen(js_name = entitiesJson)]
    pub fn entities_json(&self) -> String {
        json_of(&self.0.entities())
    }

    /// `entitiesJson` of the entities `idsJson` names alone: ids by kind (`SessionIdsToRead`),
    /// as `takeChanges` gives them in `changed`, a kind left out naming none. An id nothing
    /// holds gives nothing. Throws `INVALID_FORMAT`.
    #[wasm_bindgen(js_name = entitiesJsonByIds)]
    pub fn entities_json_by_ids(&self, ids_json: &str) -> Result<String, JsValue> {
        let ids = crate::core::changes::ids(ids_json).map_err(|e| throw(&e))?;
        Ok(json_of(&self.0.entities_by_ids(&ids)))
    }
}
