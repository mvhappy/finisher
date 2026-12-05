//! The plugin host's call helpers (sp8b Task 7): each host call's params decode with the
//! `fin-plugin-api` type the generated schema comes from, and `project.view` renders the same
//! screenplay as `fin view` (fin-core's `view`), offline (no font file states). Task 9 adds a
//! command's argument check and the check of what a command returned (`plugin_outcome.rs`).
//! #439 (leak 2): a plugin reads the project redacted (`pluginRedactProject`) and its
//! transaction's asset locations are checked before it applies (`fin_core::plugin_paths`).

// napi registers the export; a `cargo test` build has no caller.
#![cfg_attr(test, allow(dead_code))]

use fin_core::plugin_paths::{Roots, redact_for_plugin_in, redact_value_in};
use fin_core::{CoreError, Project};
use fin_plugin_api::protocol::HostMethod;
use fin_plugin_api::protocol::calls::{decode_params, reserved_method};
use fin_plugin_api::schema_subset::{CompiledArgs, SchemaSubset};
use napi::bindgen_prelude::*;
use napi_derive::napi;
use serde_json::{Value, json};

use crate::{encode, guarded, reject};

/// `pluginHostFeatures`: the host-API feature ids of `fin_plugin_api::features::HOST_FEATURES`,
/// sorted (arch D39, #300): the one table the TypeScript host announces in `PluginContext`.
#[napi]
pub fn plugin_host_features() -> Vec<String> {
    fin_plugin_api::host_features()
        .into_iter()
        .map(|f| f.to_string())
        .collect()
}

/// `decodePluginCall`: `{ok: true, params}` (canonical), `{ok: false, feature: "call:<method>"}`
/// for a reserved method (the feature id it arrives under, arch D39), `{ok: false, unknown:
/// true}` for any other name, or `{ok: false, error}` when the params do not decode (the host
/// answers `PLUGIN_PROTOCOL`).
#[napi(catch_unwind)]
pub fn decode_plugin_call(method: String, params_json: String) -> Result<String> {
    guarded(
        || {
            let out = match HostMethod::from_name(&method) {
                None => match reserved_method(&method) {
                    Some(feature) => json!({ "ok": false, "feature": feature }),
                    None => json!({ "ok": false, "unknown": true }),
                },
                Some(m) => match serde_json::from_str::<Value>(&params_json) {
                    Err(e) => json!({ "ok": false, "error": e.to_string() }),
                    Ok(params) => match decode_params(m, &params) {
                        Ok(params) => json!({ "ok": true, "params": params }),
                        Err(error) => json!({ "ok": false, "error": error }),
                    },
                },
            };
            Ok(out.to_string())
        },
        || {},
    )
}

/// `pluginRedactProject`: `projectJson` (a snapshot's project) as a plugin reads it, as JSON:
/// each absolute asset path is its file name (#439, `fin_core::plugin_paths`), and each path
/// inside a text position (names, labels, caption words, text params) too, under `roots` (the
/// host's folders) exactly and elsewhere by shape (#545, `redact_for_plugin_in`), with the
/// reader floor `snapshot.get` serves (`fin_core::upgrade::served_project`, #725). The host pins
/// both: the real project for the commit, this one for `project.snapshot` and `project.view`
/// (and for `pluginCommandOutcome`'s restore).
#[napi(catch_unwind)]
pub fn plugin_redact_project(project_json: String, roots: Option<Vec<String>>) -> Result<String> {
    guarded(
        || {
            let project = decode_project(&project_json)?;
            let roots = Roots::new(roots.iter().flatten());
            // Through a `Value`: keys sorted, as the real snapshot's. Not byte-identical to the
            // host's `JSON.stringify` (an integral float is `1.0` here, `1` there): it parses
            // the same, and `pages` count these bytes. With its reader floor, as `snapshot.get`
            // serves the project, through the same helper (arch D39, #637, #725): a plugin is a
            // reader too.
            let seen = fin_core::upgrade::served_project(&redact_for_plugin_in(&project, &roots))
                .map_err(|e| {
                reject(CoreError::new(
                    "INTERNAL",
                    format!("cannot encode result: {e}"),
                ))
            })?;
            encode(&seen)
        },
        || {},
    )
}

/// `pluginRedactPaths`: `json` (a plugin-bound hook payload) with every string outside the
/// project replaced by its file name (#511, `fin_core::plugin_paths::redact_value`), then each
/// path inside longer text, under `roots` (the host's folders) and by shape (#545,
/// `redact_value_in`), as JSON (keys sorted). `INVALID_REQUEST` when it is not JSON.
#[napi(catch_unwind)]
pub fn plugin_redact_paths(json: String, roots: Option<Vec<String>>) -> Result<String> {
    guarded(
        || {
            let mut v: serde_json::Value = serde_json::from_str(&json).map_err(|e| {
                reject(CoreError::new(
                    "INVALID_REQUEST",
                    format!("the payload is not JSON: {e}"),
                ))
            })?;
            redact_value_in(&mut v, &Roots::new(roots.iter().flatten()));
            encode(&v)
        },
        || {},
    )
}

/// The snapshot's project, `INTERNAL` when it does not decode (the host made it).
fn decode_project(project_json: &str) -> Result<Project> {
    serde_json::from_str(project_json).map_err(|e| {
        reject(CoreError::new(
            "INTERNAL",
            format!("the snapshot's project does not decode: {e}"),
        ))
    })
}

/// `pluginProjectView`: `{lines, elided, tokens}` of `projectJson` (a snapshot's project).
#[napi(catch_unwind)]
pub fn plugin_project_view(
    project_json: String,
    range: Option<String>,
    budget: Option<f64>,
) -> Result<String> {
    guarded(
        || {
            let project = decode_project(&project_json)?;
            let budget = match budget {
                None => None,
                Some(b) if b.is_finite() && b >= 0.0 && b.fract() == 0.0 => Some(b as u64),
                Some(_) => {
                    return Err(reject(
                        CoreError::new("INVALID_REQUEST", "budget: a whole number of tokens")
                            .with_details(json!({ "field": "budget" })),
                    ));
                }
            };
            let v =
                fin_core::view::screenplay(&project, range.as_deref(), budget).map_err(reject)?;
            encode(&v)
        },
        || {},
    )
}

/// A command's argument schema compiled once per installed version (sp8b Task 9): the host
/// checks `args` with it before a `plugin.command` job is created.
#[napi]
pub struct PluginCommandArgs {
    compiled: CompiledArgs,
}

#[napi]
impl PluginCommandArgs {
    /// Compiles `schema_json` (a manifest's `args`); `PLUGIN_MANIFEST_INVALID {at, problem}`
    /// when it is outside the subset (the manifest validator refused that at install).
    #[napi(constructor)]
    pub fn new(schema_json: String) -> Result<PluginCommandArgs> {
        let value: Value = serde_json::from_str(&schema_json).map_err(|e| {
            reject(CoreError::new(
                "PLUGIN_MANIFEST_INVALID",
                format!("a command's args schema is not JSON: {e}"),
            ))
        })?;
        let compiled = CompiledArgs::new(&SchemaSubset::new(value)).map_err(|e| {
            reject(
                CoreError::new("PLUGIN_MANIFEST_INVALID", e.message.clone())
                    .with_details(json!({ "at": e.at, "problem": e.problem })),
            )
        })?;
        Ok(PluginCommandArgs { compiled })
    }

    /// `{ok: true}` or `{ok: false, problems: [ArgProblem]}` (sorted by path).
    #[napi(catch_unwind)]
    pub fn validate(&self, args_json: String) -> Result<String> {
        let args: Value = serde_json::from_str(&args_json).map_err(|e| {
            reject(CoreError::new(
                "INVALID_REQUEST",
                format!("args are not JSON: {e}"),
            ))
        })?;
        let out = match self.compiled.validate(&args) {
            Ok(()) => json!({ "ok": true }),
            Err(problems) => json!({ "ok": false, "problems": problems }),
        };
        Ok(out.to_string())
    }
}

/// `pluginCommandOutcome`: decodes a `plugin.command` job's result (`CommandOut`) and, for a
/// transaction, builds it on `txJson`'s fields (`via` the host's) and applies it to the
/// project the plugin saw (`projectJson`, at `baseRev`): `{ok: true, kind: "data", value}`,
/// `{ok: true, kind: "tx", tx, bindings, diff}`, `{ok: false, protocol: <error>}` when the
/// result does not decode, or `{ok: false, invalid: <CoreError>}` when fin-core refuses it.
/// `seenJson` is the project as the plugin read it (`pluginRedactProject`'s pinned answer): text
/// it writes back unchanged is restored against it (#545); without it, against the project
/// redacted again with no known root.
#[napi(catch_unwind)]
pub fn plugin_command_outcome(
    project_json: String,
    out_json: String,
    tx_json: String,
    seen_json: Option<String>,
) -> Result<String> {
    guarded(
        || {
            crate::plugin_outcome::command_outcome(
                &project_json,
                &out_json,
                &tx_json,
                seen_json.as_deref(),
            )
            .map(|v| v.to_string())
            .map_err(reject)
        },
        || {},
    )
}

/// `pluginUiState` (8K Task 8, `plugin_ui.rs`): `{ok: true}` or `{ok: false, problems}` for a
/// render's state (`stateJson`) against its surface's `state` schema (`schemaJson`) and 64 KiB.
#[napi(catch_unwind)]
pub fn plugin_ui_state(schema_json: String, state_json: String) -> Result<String> {
    guarded(
        || {
            crate::plugin_ui::state_check(&schema_json, &state_json)
                .map(|v| v.to_string())
                .map_err(|m| reject(CoreError::new("INVALID_REQUEST", m)))
        },
        || {},
    )
}

/// `pluginUiRenderContext` (8K Task 8, `plugin_ui.rs`): a render's `context`, as JSON, from the
/// surface's `dependsOn` (`dependsJson`) and the client's host context (`contextJson`), on
/// `project`'s `branch`: no live source, no undeclared path, the project and branch the host's.
#[napi(catch_unwind)]
pub fn plugin_ui_render_context(
    depends_json: String,
    context_json: String,
    project: String,
    branch: String,
) -> Result<String> {
    guarded(
        || {
            crate::plugin_ui::render_context(&depends_json, &context_json, &project, &branch)
                .map_err(|m| reject(CoreError::new("INVALID_REQUEST", m)))
        },
        || {},
    )
}

/// `pluginUiMissingIds` (8K Task 9, `plugin_ui.rs`): the ids of `idsJson` that `projectJson` (a
/// branch's project, as the registry's snapshot holds it) does not hold, in order.
#[napi(catch_unwind)]
pub fn plugin_ui_missing_ids(project_json: String, ids_json: String) -> Result<Vec<String>> {
    guarded(
        || {
            crate::plugin_ui::missing_ids(&project_json, &ids_json)
                .map_err(|m| reject(CoreError::new("INVALID_REQUEST", m)))
        },
        || {},
    )
}
