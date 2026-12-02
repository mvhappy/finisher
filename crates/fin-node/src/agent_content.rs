//! `parseRole` and `parseSavedPrompt` (8J Task 7; plugins-first-class §3.2 "Where the schemas
//! live"): a role or saved-prompt file's text checked by `fin_plugin_api::definitions`, so
//! finisherd refuses what install validation refuses, for the same field and reason, and records
//! the hash the crate computes.
//!
//! Each answers JSON text: `{ok: true, definition, sha256}` or `{ok: false, field, reason,
//! message}`. A refusal is an answer, not a throw: the caller names the file in its own error
//! (`ROLE_INVALID`, a saved prompt's `INVALID_REQUEST`). Tested through the built binding
//! (`packages/fin-node/test/agent-content.test.ts`): this crate's lib tests do not link napi.

// napi registers the exports; a `cargo test` build has no caller.
#![cfg_attr(test, allow(dead_code))]

use fin_plugin_api::definitions::{
    Parsed, Problem, parse_role as role, parse_saved_prompt as prompt,
};
use napi::bindgen_prelude::*;
use napi_derive::napi;
use serde::Serialize;
use serde_json::json;

fn answer<T: Serialize>(r: std::result::Result<Parsed<T>, Problem>) -> String {
    match r {
        Ok(p) => json!({ "ok": true, "definition": p.definition, "sha256": p.sha256 }),
        Err(p) => {
            json!({ "ok": false, "field": p.field, "reason": p.reason, "message": p.message })
        }
    }
    .to_string()
}

/// A role file's text, parsed and checked (module docs).
#[napi(catch_unwind)]
pub fn parse_role(json: String) -> Result<String> {
    Ok(answer(role(&json)))
}

/// A saved prompt's text, parsed and checked (module docs).
#[napi(catch_unwind)]
pub fn parse_saved_prompt(json: String) -> Result<String> {
    Ok(answer(prompt(&json)))
}
