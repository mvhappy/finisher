//! `parseRole` and `parseSavedPrompt` (8J Task 7; plugins-first-class §3.2 "Where the schemas
//! live"): a role or saved-prompt file's text checked by `fin_plugin_api::definitions`, so
//! finisherd refuses what install validation refuses, for the same field and reason, and records
//! the hash the crate computes.
//!
//! Each answers JSON text: `{ok: true, definition, sha256}` or `{ok: false, field, reason,
//! message}`. A refusal is an answer, not a throw: the caller names the file in its own error
//! (`ROLE_INVALID`, a saved prompt's `INVALID_REQUEST`).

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_content_binding_answers_both_ways() {
        let bad: serde_json::Value =
            serde_json::from_str(&parse_role("{".into()).unwrap()).unwrap();
        assert_eq!(bad["ok"], false);
        assert_eq!(bad["reason"], "notJson");
        let p =
            r#"{"name":"a","title":"A","role":"editor","mode":"plan","template":"x","params":[]}"#;
        let ok: serde_json::Value =
            serde_json::from_str(&parse_saved_prompt(p.into()).unwrap()).unwrap();
        assert_eq!(ok["ok"], true);
        assert_eq!(ok["sha256"], fin_plugin_api::canonical_sha256(p).unwrap());
    }
}
