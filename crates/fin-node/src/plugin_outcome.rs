//! The check of what a plugin command returned (sp8b Task 9), without napi so
//! `tests/plugin_calls.rs` runs it natively: `pluginCommandOutcome` (`plugin_calls.rs`) is this
//! on the JS thread. A transaction stamped with an older model schema is brought up by the
//! client-op upcasters first (arch D45), so a step that refuses an op (8 → 9 refuses `asset.add`
//! and `asset.update`, arch D40) answers `invalid` with the step's error, which the host reports
//! as `PLUGIN_TX_INVALID`. A transaction's asset locations are checked against the project the
//! plugin read first (#439, `fin_core::plugin_paths`). One stamped above the host with a floor
//! the host meets (`minSchemaVersion`: a plugin built one additive model step ahead, #720, owner
//! ruling option 1) is restamped to the host's version and read by the same strict read, as a
//! client's edit is (`fin_core::upgrade::accept_ahead`): an op or key the host leaves unread, or
//! an apply-time refusal that depends on the host model's specs alone (a parameter or effect
//! kind it has no spec for, an enum value or a bound beyond its spec:
//! `fin_core::upgrade::too_new_at_apply`), is `invalid` with `EDIT_TOO_NEW`, the error a
//! client's edit gets.

use fin_core::plugin_paths::{check_plugin_ops, check_plugin_ops_seen};
use fin_core::upgrade::client_ops::{client_ops_readable, upcast_client_tx};
use fin_core::upgrade::{accept_ahead, edit_too_new};
use fin_core::{CoreError, MemIds, Project, SCHEMA_VERSION, Tx, Via, apply_tx, check_ops_fields};
use fin_plugin_api::protocol::CommandOut;
use serde::Deserialize;
use serde_json::{Value, json};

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
/// step, it cannot (audit PLUG-1). A newer one's fix is the host's update (#720: the plugin is
/// ahead of it); an older one's, the plugin's rebuild.
fn unread_schema(at: u64) -> Option<CoreError> {
    let read = u32::try_from(at).is_ok_and(client_ops_readable);
    (!read).then(|| {
        let fix = if at > u64::from(SCHEMA_VERSION) {
            format!(
                "update Finisher to model schema {at}, or use a version of the plugin built for model schema {SCHEMA_VERSION}"
            )
        } else {
            "rebuild the plugin against this host's SDK".to_owned()
        };
        CoreError::new(
            "SCHEMA_VERSION",
            format!("the plugin's ops are of model schema {at}; this host reads {SCHEMA_VERSION}"),
        )
        .with_details(json!({ "expected": SCHEMA_VERSION, "actual": at }))
        .with_fix(fix)
    })
}

/// A plugin's `tx` answer at an older model schema, brought up to the host's before it decodes
/// (arch D45, #311: `fin_core::upgrade::client_ops`); one ahead of the host whose floor it meets
/// restamped to the host's (#720: `Ok(Some(plugin's version))`, for [`edit_too_new`]); the
/// refusal when the host cannot read that schema. A `data` answer, or one without
/// `schemaVersion`, is left.
fn upcast_plugin_tx(sent: &mut Value) -> Result<Option<u32>, CoreError> {
    if sent["kind"] != "tx" {
        return Ok(None);
    }
    let ahead = accept_ahead(sent)?;
    if let Some(e) = sent["schemaVersion"].as_u64().and_then(unread_schema) {
        return Err(e);
    }
    upcast_client_tx(sent)?;
    Ok(ahead)
}

/// Decodes a `plugin.command` job's result (`CommandOut`) and, for a transaction, builds it on
/// `tx_json`'s fields (`via` the host's) and applies it to the project the plugin saw
/// (`project_json`, at `baseRev`; `seen_json` its pinned redacted form, which the restore of
/// text written back unchanged reads, #545): `{ok: true, kind: "data", value}`, `{ok: true, kind: "tx", tx,
/// bindings, diff}`, `{ok: false, protocol: <error>}` when the result does not decode, or
/// `{ok: false, invalid: <CoreError>}` when fin-core refuses it. `Err`: the host's own inputs do
/// not decode (`INTERNAL`).
pub fn command_outcome(
    project_json: &str,
    out_json: &str,
    tx_json: &str,
    seen_json: Option<&str>,
) -> Result<Value, CoreError> {
    let protocol = |e: serde_json::Error| json!({ "ok": false, "protocol": e.to_string() });
    let mut sent: Value = match serde_json::from_str(out_json) {
        Ok(v) => v,
        Err(e) => return Ok(protocol(e)),
    };
    // The model schema is read before the ops are decoded: ops of a schema this host does not
    // read (a newer one may hold an op or a value it does not know) are `SCHEMA_VERSION` with
    // the fix, never a protocol error (audit PLUG-1); ops of an older one it reads are upcast
    // first, and decode and are checked as upcast (D45).
    let ahead = match upcast_plugin_tx(&mut sent) {
        Ok(ahead) => ahead,
        Err(e) => return Ok(json!({ "ok": false, "invalid": e })),
    };
    // What the host cannot read of a newer plugin's ops is that outcome's refusal (#720), not a
    // protocol error.
    let too_new = |e: CoreError| match ahead {
        Some(at) if e.code == "INVALID_OP" => edit_too_new(&sent, at, &e),
        _ => e,
    };
    let out: CommandOut = match serde_json::from_value(sent.clone()) {
        Ok(o) => o,
        Err(e) if ahead.is_some() => {
            let e = CoreError::new("INVALID_OP", format!("the ops do not decode: {e}"));
            return Ok(json!({ "ok": false, "invalid": too_new(e) }));
        }
        Err(e) => return Ok(protocol(e)),
    };
    let mut ops = match out {
        CommandOut::Data { value } => {
            return Ok(json!({ "ok": true, "kind": "data", "value": value }));
        }
        // The floor was read off before decoding (`accept_ahead`).
        CommandOut::Tx {
            ops,
            schema_version,
            ..
        } => {
            if let Some(e) = schema_version.and_then(|at| unread_schema(at.into())) {
                return Ok(json!({ "ok": false, "invalid": e }));
            }
            ops
        }
    };
    // A key decoding ignored (a typo) is refused, not dropped (CORE-2).
    if let Err(e) = check_ops_fields(&sent["ops"], &ops) {
        return Ok(json!({ "ok": false, "invalid": too_new(e) }));
    }
    let f: CommandTxFields = serde_json::from_str(tx_json).map_err(|e| {
        CoreError::new(
            "INTERNAL",
            format!("the command's tx fields do not decode: {e}"),
        )
    })?;
    let project: Project = serde_json::from_str(project_json).map_err(|e| {
        CoreError::new(
            "INTERNAL",
            format!("the snapshot's project does not decode: {e}"),
        )
    })?;
    // No path outside the project from a plugin; a redacted name written back is the real path
    // again (#439), and a text written back as the plugin read it the real text (#545, against
    // the pinned `seen` project), before the ops apply, so the tx, diff and inverse hold them.
    let checked = match seen_json {
        Some(seen) => {
            let seen: Project = serde_json::from_str(seen).map_err(|e| {
                CoreError::new(
                    "INTERNAL",
                    format!("the snapshot's redacted project does not decode: {e}"),
                )
            })?;
            check_plugin_ops_seen(&project, &seen, &mut ops)
        }
        None => check_plugin_ops(&project, &mut ops),
    };
    if let Err(e) = checked {
        return Ok(json!({ "ok": false, "invalid": e }));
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
        seen_rev: None,
        stack: None,
        subject: None,
    };
    Ok(
        match apply_tx(&project, &tx, &mut MemIds::after(&project)) {
            Ok(a) => {
                json!({ "ok": true, "kind": "tx", "tx": tx, "bindings": a.bindings, "diff": a.diff })
            }
            // What a plugin ahead names that only its model knows (#720).
            Err(e) => {
                let e = match ahead {
                    Some(at) => fin_core::upgrade::too_new_at_apply(at, e),
                    None => e,
                };
                json!({ "ok": false, "invalid": e })
            }
        },
    )
}
