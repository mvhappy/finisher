//! A surface's state document and a render's context (plan 8K Task 8; first-class spec §5.4,
//! §5.13), without napi so `tests/plugin_ui.rs` runs it natively: `pluginUiState` and
//! `pluginUiRenderContext` (`plugin_calls.rs`) are these on the JS thread.
//!
//! - [`state_check`]: the state a `plugin.ui` render answered, against the surface's declared
//!   `state` schema (the argument schema subset) and at most 64 KiB serialised
//!   (`fin_plugin_api::manifest::ui::state::check_state`): `{ok: true}` or `{ok: false,
//!   problems}`, each problem `{path, reason, message}` (the host answers `UI_STATE_INVALID`).
//! - [`render_context`]: the `context` a render gets, from the surface's `dependsOn` and the
//!   client's host context (`fin_plugin_api::protocol::render_context`): no live source, no
//!   undeclared path, `project.id` and `branch.id` the host's.
//! - [`missing_ids`]: a reveal's ids its branch does not hold (8K Task 9; `pluginUiMissingIds`).

use fin_plugin_api::manifest::ui::state::check_state;
use fin_plugin_api::protocol::render_context as context_of;
use fin_plugin_api::schema_subset::{CompiledArgs, SchemaSubset};
use serde_json::{Map, Value, json};

/// `{ok: true}` or `{ok: false, problems}` for `state_json` against `schema_json`; `Err` when
/// either is no JSON or the schema does not compile (the manifest validated it, so a host bug).
pub fn state_check(schema_json: &str, state_json: &str) -> Result<Value, String> {
    let schema: Value = serde_json::from_str(schema_json)
        .map_err(|e| format!("the state schema is no JSON: {e}"))?;
    let state: Value =
        serde_json::from_str(state_json).map_err(|e| format!("the state is no JSON: {e}"))?;
    let compiled = CompiledArgs::new(&SchemaSubset::new(schema))
        .map_err(|e| format!("the state schema does not compile: {e:?}"))?;
    Ok(match check_state(&compiled, &state) {
        Ok(()) => json!({ "ok": true }),
        Err(problems) => json!({ "ok": false, "problems": problems }),
    })
}

/// The render's context as JSON, from `depends_json` (the surface's `dependsOn`, an array of
/// strings) and `client_json` (the client's host context, an object); `Err` for other shapes.
pub fn render_context(
    depends_json: &str,
    client_json: &str,
    project: &str,
    branch: &str,
) -> Result<String, String> {
    let depends: Vec<String> = serde_json::from_str(depends_json)
        .map_err(|e| format!("dependsOn is no list of paths: {e}"))?;
    let client: Map<String, Value> = serde_json::from_str(client_json)
        .map_err(|e| format!("the client's context is no object: {e}"))?;
    serde_json::to_string(&context_of(&depends, &client, project, branch))
        .map_err(|e| e.to_string())
}

/// The ids of `ids_json` (an array of strings) that `project_json` (a branch's project) does not
/// hold (`Project::entity_ids`), in order: a reveal's arguments resolve on its branch or the
/// reveal is refused (plan 8K Task 9, fc §5.15). `Err` when either does not decode.
pub fn missing_ids(project_json: &str, ids_json: &str) -> Result<Vec<String>, String> {
    let project: fin_core::Project = serde_json::from_str(project_json)
        .map_err(|e| format!("the project does not decode: {e}"))?;
    let ids: Vec<String> =
        serde_json::from_str(ids_json).map_err(|e| format!("the ids are no list: {e}"))?;
    let held: std::collections::HashSet<&str> = project.entity_ids().into_iter().collect();
    Ok(ids
        .into_iter()
        .filter(|id| !held.contains(id.as_str()))
        .collect())
}
