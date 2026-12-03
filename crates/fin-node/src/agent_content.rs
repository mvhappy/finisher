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
//! through it, so a pack role is the same definition install validation accepted. Tested through the
//! built binding (`packages/fin-node/test/agent-content.test.ts`): this crate's lib tests do not
//! link napi.
//!
//! `packAgentContent` (8J Tasks 9 to 11) is an installed plugin's agent-facing content, read from
//! its folder (an absolute path: a store folder, or a developer plugin's own): each file its
//! manifest lists under a kind the host consumes, parsed as install validation parses it, with
//! its hash: `{ok: true, id, files, roles: [{definition, sha256}], prompts: [...], skills: [...]}`,
//! `files` every package path read (the manifest first), so the caller can tell when the folder
//! changes.
//!
//! `parseSkill` (8J Task 11) is a skill file's text (Markdown with its front matter), answered as
//! `parseRole` answers, its `sha256` the file's bytes'. A pack whose folder no longer
//! holds what was validated (a file missing, grown past the cap or no longer parsing) is refused
//! whole, `{ok: false, file, reason, message, problem?}`, as `Registry.packContent` refuses one.

// napi registers the exports; a `cargo test` build has no caller.
#![cfg_attr(test, allow(dead_code))]

use std::path::Path;

use fin_plugin_api::definitions::{
    Parsed, Problem, parse_role as role, parse_saved_prompt as prompt, parse_skill as skill,
};
use fin_plugin_api::validate::MAX_AGENT_CONTENT_BYTES;
use fin_plugin_api::{MANIFEST_FILE, Manifest, PackageFiles, PluginId};
use fin_registry::package::LinkFreeDirFiles;
use napi::bindgen_prelude::*;
use napi_derive::napi;
use serde::Serialize;
use serde_json::{Value, json};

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

/// A skill file's text, parsed and checked (module docs).
#[napi(catch_unwind)]
pub fn parse_skill(text: String) -> Result<String> {
    Ok(answer(skill(&text)))
}

/// The agent-facing content of the installed plugin in `dir` (module docs).
#[napi(catch_unwind)]
pub fn pack_agent_content(dir: String) -> Result<String> {
    Ok(read_pack(Path::new(&dir))
        .unwrap_or_else(|refused| refused)
        .to_string())
}

/// Why a pack's content is not served: the file (`""` for the folder) and a stable reason.
fn refuse(file: &str, reason: &str, message: impl std::fmt::Display) -> Value {
    json!({ "ok": false, "file": file, "reason": reason, "message": message.to_string() })
}

fn read_pack(dir: &Path) -> std::result::Result<Value, Value> {
    if !dir.is_absolute() {
        return Err(refuse(
            "",
            "notAbsolute",
            "the plugin folder is not an absolute path",
        ));
    }
    // No symbolic link below the folder: a swapped file or folder would serve outside content.
    let files = LinkFreeDirFiles(dir);
    let bytes = files
        .read(MANIFEST_FILE)
        .ok_or_else(|| refuse(MANIFEST_FILE, "manifest", "is not in the plugin's folder"))?;
    let m: Manifest =
        serde_json::from_slice(&bytes).map_err(|e| refuse(MANIFEST_FILE, "manifest", e))?;
    let c = &m.contributes;
    let roles = read_kind(&files, c.roles.as_deref(), "role", |t| {
        role(t).map(|p| json!({ "definition": p.definition, "sha256": p.sha256 }))
    })?;
    let prompts = read_kind(&files, c.prompts.as_deref(), "prompt", |t| {
        prompt(t).map(|p| json!({ "definition": p.definition, "sha256": p.sha256 }))
    })?;
    let skills = read_kind(&files, c.skills.as_deref(), "skill", |t| {
        skill(t).map(|p| json!({ "definition": p.definition, "sha256": p.sha256 }))
    })?;
    let read: Vec<&str> = std::iter::once(MANIFEST_FILE)
        .chain(c.roles.iter().flatten().map(String::as_str))
        .chain(c.prompts.iter().flatten().map(String::as_str))
        .chain(c.skills.iter().flatten().map(String::as_str))
        .collect();
    Ok(
        json!({ "ok": true, "id": m.id.to_string(), "files": read, "roles": roles, "prompts": prompts, "skills": skills }),
    )
}

/// Each file of one kind, in manifest order, through `parse`; the first that fails refuses the pack.
fn read_kind(
    files: &LinkFreeDirFiles<'_>,
    list: Option<&[String]>,
    what: &str,
    parse: impl Fn(&str) -> std::result::Result<Value, Problem>,
) -> std::result::Result<Vec<Value>, Value> {
    let mut out = Vec::new();
    for file in list.unwrap_or_default() {
        let bytes = files
            .read(file)
            .ok_or_else(|| refuse(file, "missing", "is not in the plugin's folder"))?;
        // The install cap again: a file that grew after install is not parsed.
        if bytes.len() > MAX_AGENT_CONTENT_BYTES {
            return Err(refuse(
                file,
                "agentContentSize",
                format!("is larger than {MAX_AGENT_CONTENT_BYTES} bytes"),
            ));
        }
        let text = std::str::from_utf8(&bytes).map_err(|e| refuse(file, "notUtf8", e))?;
        out.push(parse(text).map_err(|p| {
            let mut r = refuse(file, what, &p.message);
            r["problem"] = json!(p);
            r
        })?);
    }
    Ok(out)
}
