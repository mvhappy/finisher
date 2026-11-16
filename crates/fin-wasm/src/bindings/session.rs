//! `Session` for the render worker: [`crate::core::session::Session`] behind `wasm-bindgen`.
//! Documents cross as JSON text (the RPC client already holds them as text or plain objects);
//! times are canonical rationals (`"15/4"`); revisions are JS numbers (exact integers to 2^53);
//! a failure throws the error object `{code, message, details, fix?}`.

use fin_core::{CoreError, Rational};
use serde::Serialize;
use serde_json::json;
use wasm_bindgen::prelude::*;

use crate::core::session::{self, plan_hash};

/// `err` as a plain JS object `{code, message, details, fix?}`.
fn throw(err: &CoreError) -> JsValue {
    let text = serde_json::to_string(err).expect("an error serialises");
    js_sys::JSON::parse(&text).unwrap_or_else(|_| JsValue::from_str(&text))
}

/// `rev`, a JS number, as a revision: a non-negative integer no greater than 2^53 − 1.
fn rev_of(rev: f64) -> Result<u64, JsValue> {
    const MAX: f64 = 9_007_199_254_740_991.0;
    if rev.is_finite() && rev.fract() == 0.0 && (0.0..=MAX).contains(&rev) {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        return Ok(rev as u64);
    }
    Err(throw(
        &CoreError::new("INVALID_FORMAT", "a revision is a non-negative integer")
            .with_details(json!({ "what": "rev", "reason": rev.to_string() }))
            .with_fix("pass the rev exactly as the server sent it"),
    ))
}

#[allow(clippy::cast_precision_loss)]
fn number(rev: u64) -> f64 {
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

    /// Applies one `ops.subscribe` item (JSON); returns the new rev. `REV_GAP` → re-snapshot.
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

    /// The project's state hash, to compare with the server's.
    #[wasm_bindgen(js_name = stateHash)]
    pub fn state_hash(&self) -> String {
        session::state_hash(self.0.project())
    }
}
