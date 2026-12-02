//! `parseRole` and `parseSavedPrompt` (8J Task 7; plugins-first-class §3.2 "Where the schemas
//! live"): a role or saved-prompt file's text checked by `fin_plugin_api::definitions`, so
//! finisherd refuses what install validation refuses, for the same field and reason, and records
//! the hash the crate computes.
//!
//! Each answers JSON text: `{ok: true, definition, sha256}` or `{ok: false, field, reason,
//! message}`. A refusal is an answer, not a throw: the caller names the file in its own error
//! (`ROLE_INVALID`, a saved prompt's `INVALID_REQUEST`).
//!
//! `packRole` (8J Task 9) is a pack's role: the file checked as `parseRole` does, and its
//! qualified id `<pack>:<name>` (plugins-first-class §4.4), or `{field: "pack", reason:
//! "notPack"}` when `pack` is not a plugin id. finisherd's `PackContent` reads a pack's roles
//! through it, so a pack role is the same definition install validation accepted.

use fin_plugin_api::PluginId;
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

/// A pack's role file: `parseRole`'s answer with the role's qualified `id` (module docs).
#[napi(catch_unwind)]
pub fn pack_role(pack: String, json: String) -> Result<String> {
    if PluginId::parse(&pack).is_err() {
        let message = format!("{pack:?} is not a pack id (@publisher/name)");
        return Ok(
            json!({ "ok": false, "field": "pack", "reason": "notPack", "message": message })
                .to_string(),
        );
    }
    Ok(match role(&json) {
        Ok(p) => {
            let id = format!("{pack}:{}", p.definition.name);
            json!({ "ok": true, "id": id, "definition": p.definition, "sha256": p.sha256 })
        }
        Err(p) => {
            json!({ "ok": false, "field": p.field, "reason": p.reason, "message": p.message })
        }
    }
    .to_string())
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

    #[test]
    fn pack_role_answers_its_qualified_id() {
        let role = |pack: &str, text: &str| -> serde_json::Value {
            serde_json::from_str(&pack_role(pack.into(), text.into()).unwrap()).unwrap()
        };
        assert_eq!(role("finisher", "{}")["reason"], "notPack");
        assert_eq!(role("@test/pack", "{")["reason"], "notJson");
    }
}
