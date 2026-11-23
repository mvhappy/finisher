//! The plugin host's call helpers (sp8b Task 7): each host call's params decode with the
//! `fin-plugin-api` type the generated schema comes from, and `project.view` renders the same
//! screenplay as `fin view` (fin-core's `view`), offline (no font file states). Task 9 adds a
//! command's argument check and the check of what a command returned. #439 (leak 2): a plugin
//! reads the project redacted (`pluginRedactProject`) and its transaction's asset paths are
//! checked before it applies (`fin_core::plugin_paths`).

// napi registers the export; a `cargo test` build has no caller.
#![cfg_attr(test, allow(dead_code))]

use fin_core::plugin_paths::{check_plugin_ops, redact_for_plugin, redact_value};
use fin_core::upgrade::client_ops::{client_ops_readable, upcast_client_tx};
use fin_core::{CoreError, MemIds, Project, SCHEMA_VERSION, Tx, Via, apply_tx, check_ops_fields};
use fin_plugin_api::protocol::calls::{decode_params, reserved_method};
use fin_plugin_api::protocol::{CommandOut, HostMethod};
use fin_plugin_api::schema_subset::{CompiledArgs, SchemaSubset};
use napi::bindgen_prelude::*;
use napi_derive::napi;
use serde::Deserialize;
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
/// each absolute asset path is its file name (#439, `fin_core::plugin_paths`). The host pins
/// both: the real project for the commit, this one for `project.snapshot` and `project.view`.
#[napi(catch_unwind)]
pub fn plugin_redact_project(project_json: String) -> Result<String> {
    guarded(
        || {
            let project = decode_project(&project_json)?;
            // Through a `Value`: keys sorted, as the real snapshot's. Not byte-identical to the
            // host's `JSON.stringify` (an integral float is `1.0` here, `1` there): it parses
            // the same, and `pages` count these bytes.
            let seen = serde_json::to_value(redact_for_plugin(&project)).map_err(|e| {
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
/// project replaced by its file name (#511, `fin_core::plugin_paths::redact_value`), as JSON
/// (keys sorted). `INVALID_REQUEST` when it is not JSON.
#[napi(catch_unwind)]
pub fn plugin_redact_paths(json: String) -> Result<String> {
    guarded(
        || {
            let mut v: serde_json::Value = serde_json::from_str(&json).map_err(|e| {
                reject(CoreError::new(
                    "INVALID_REQUEST",
                    format!("the payload is not JSON: {e}"),
                ))
            })?;
            redact_value(&mut v);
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

/// The fields of the transaction the host builds around a command's ops.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CommandTxFields {
    tx_id: String,
    author: String,
    branch: String,
    base_rev: u64,
    via: Via,
}

/// `SCHEMA_VERSION` for a plugin's ops of model schema `at` when this host does not read them:
/// it reads its own schema and an older one the client-op upcasters bring up
/// (`fin_core::upgrade::client_ops`, arch D45); a newer one, or an older one below a breaking
/// step, it cannot (audit PLUG-1).
fn unread_schema(at: u64) -> Option<CoreError> {
    let read = u32::try_from(at).is_ok_and(client_ops_readable);
    (!read).then(|| {
        CoreError::new(
            "SCHEMA_VERSION",
            format!("the plugin's ops are of model schema {at}; this host reads {SCHEMA_VERSION}"),
        )
        .with_details(json!({ "expected": SCHEMA_VERSION, "actual": at }))
        .with_fix("rebuild the plugin against this host's SDK")
    })
}

/// A plugin's `tx` answer at an older model schema, brought up to the host's before it decodes
/// (arch D45, #311: `fin_core::upgrade::client_ops`); the refusal when the host cannot read
/// that schema. A `data` answer, or one without `schemaVersion`, is left.
fn upcast_plugin_tx(sent: &mut Value) -> Option<CoreError> {
    if sent["kind"] != "tx" {
        return None;
    }
    if let Some(e) = sent["schemaVersion"].as_u64().and_then(unread_schema) {
        return Some(e);
    }
    upcast_client_tx(sent).err()
}

/// `pluginCommandOutcome`: decodes a `plugin.command` job's result (`CommandOut`) and, for a
/// transaction, builds it on `txJson`'s fields (`via` the host's) and applies it to the
/// project the plugin saw (`projectJson`, at `baseRev`): `{ok: true, kind: "data", value}`,
/// `{ok: true, kind: "tx", tx, bindings, diff}`, `{ok: false, protocol: <error>}` when the
/// result does not decode, or `{ok: false, invalid: <CoreError>}` when fin-core refuses it.
#[napi(catch_unwind)]
pub fn plugin_command_outcome(
    project_json: String,
    out_json: String,
    tx_json: String,
) -> Result<String> {
    guarded(
        || {
            let protocol = |e: serde_json::Error| json!({ "ok": false, "protocol": e.to_string() });
            let mut sent: Value = match serde_json::from_str(&out_json) {
                Ok(v) => v,
                Err(e) => return Ok(protocol(e).to_string()),
            };
            // The model schema is read before the ops are decoded: ops of a schema this host
            // does not read (a newer one may hold an op or a value it does not know) are
            // `SCHEMA_VERSION` with the fix, never a protocol error (audit PLUG-1); ops of an
            // older one it reads are upcast first, and decode and are checked as upcast (D45).
            if let Some(e) = upcast_plugin_tx(&mut sent) {
                return Ok(json!({ "ok": false, "invalid": e }).to_string());
            }
            let out: CommandOut = match serde_json::from_value(sent.clone()) {
                Ok(o) => o,
                Err(e) => return Ok(protocol(e).to_string()),
            };
            let mut ops = match out {
                CommandOut::Data { value } => {
                    return Ok(json!({ "ok": true, "kind": "data", "value": value }).to_string());
                }
                CommandOut::Tx {
                    ops,
                    schema_version,
                } => {
                    if let Some(e) = schema_version.and_then(|at| unread_schema(at.into())) {
                        return Ok(json!({ "ok": false, "invalid": e }).to_string());
                    }
                    ops
                }
            };
            // A key decoding ignored (a typo) is refused, not dropped (CORE-2).
            if let Err(e) = check_ops_fields(&sent["ops"], &ops) {
                return Ok(json!({ "ok": false, "invalid": e }).to_string());
            }
            let f: CommandTxFields = serde_json::from_str(&tx_json).map_err(|e| {
                reject(CoreError::new(
                    "INTERNAL",
                    format!("the command's tx fields do not decode: {e}"),
                ))
            })?;
            let project = decode_project(&project_json)?;
            // No path outside the project from a plugin; a redacted name written back is the real
            // path again (#439), before the ops apply, so the tx, diff and inverse hold it.
            if let Err(e) = check_plugin_ops(&project, &mut ops) {
                return Ok(json!({ "ok": false, "invalid": e }).to_string());
            }
            let tx = Tx {
                tx_id: f.tx_id,
                author: f.author,
                branch: f.branch,
                base_rev: f.base_rev,
                schema_version: SCHEMA_VERSION,
                ops,
                args_hash: None,
                via: Some(Box::new(f.via)),
            };
            let out = match apply_tx(&project, &tx, &mut MemIds::after(&project)) {
                Ok(a) => {
                    json!({ "ok": true, "kind": "tx", "tx": tx, "bindings": a.bindings, "diff": a.diff })
                }
                Err(e) => json!({ "ok": false, "invalid": e }),
            };
            Ok(out.to_string())
        },
        || {},
    )
}
