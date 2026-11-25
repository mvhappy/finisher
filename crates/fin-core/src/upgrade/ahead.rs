//! A client one additive model step ahead of this code (#720, owner ruling 2026-11-25: option 1,
//! server-side strict accept). Such a client sends its edits at its own version with its reader
//! floor beside it ([`floor_for`](super::floor_for), under [`RECORD_FLOOR_KEY`]). When this code
//! meets that floor, the edit is read by the strict read this code applies to all new input
//! (`crate::strict`, at `fin-node`'s `parse_tx` and `pluginCommandOutcome`): if everything
//! decodes it is committed at this code's version (a record carries the version of the code that
//! wrote it, #298); otherwise that one edit is refused, [`edit_too_new`]. Without a floor, or with
//! one above this code, the edit keeps today's `SCHEMA_VERSION` refusal, which the client reads
//! as final.

use serde_json::{Value, json};

use super::RECORD_FLOOR_KEY;
use crate::error::CoreError;
use crate::model::SCHEMA_VERSION;
use crate::tx::Op;

/// Takes the floor off a client's tx JSON (`{schemaVersion, minSchemaVersion?, ops, …}`), and
/// restamps a tx above this code's version whose floor this code meets to `SCHEMA_VERSION`,
/// returning the client's version: the caller then decodes it strictly and maps an unread op or
/// key to [`edit_too_new`]. `None`: the tx is at or below this code's version, or above it
/// without a floor this code meets (left at its own stamp, for the caller's `SCHEMA_VERSION`
/// refusal). A floor that is not a version at or below the tx's own is `INVALID_OP`.
pub fn accept_ahead(tx: &mut Value) -> Result<Option<u32>, CoreError> {
    let Value::Object(map) = tx else {
        return Ok(None);
    };
    let at = map
        .get("schemaVersion")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok());
    let floor = match map.remove(RECORD_FLOOR_KEY) {
        None => None,
        Some(f) => Some(
            f.as_u64()
                .and_then(|v| u32::try_from(v).ok())
                .filter(|&v| at.is_none_or(|at| v <= at))
                .ok_or_else(|| bad_floor(&f))?,
        ),
    };
    let (Some(at), Some(floor)) = (at, floor) else {
        return Ok(None);
    };
    if at <= SCHEMA_VERSION || floor > SCHEMA_VERSION {
        return Ok(None);
    }
    map.insert("schemaVersion".into(), json!(SCHEMA_VERSION));
    Ok(Some(at))
}

/// `INVALID_OP` for a floor that is not a model schema version at or below the tx's own.
fn bad_floor(floor: &Value) -> CoreError {
    CoreError::new(
        "INVALID_OP",
        format!("{RECORD_FLOOR_KEY} {floor} is not a model schema version at or below the tx's"),
    )
    .with_details(json!({ "path": format!("/{RECORD_FLOOR_KEY}"), "field": RECORD_FLOOR_KEY }))
    .with_fix(format!(
        "send the client's reader floor, at or below schemaVersion, or omit {RECORD_FLOOR_KEY}"
    ))
}

/// `EDIT_TOO_NEW {serverSchema, clientSchema, op?, key?}`: an edit a client at `client` sent,
/// restamped by [`accept_ahead`], that this code cannot read; `cause` is the strict read's
/// refusal of `input` (the tx or plugin answer as sent, its ops under `ops`). A key nothing read
/// (`details.path` of the strict check) names the key and the op it is in; a decode failure names
/// the first op that does not decode. Per edit: the client stays writable, and an edit that uses
/// nothing new still goes through.
pub fn edit_too_new(input: &Value, client: u32, cause: &CoreError) -> CoreError {
    let ops = input.get("ops").and_then(Value::as_array);
    let op_name = |i: usize| {
        ops.and_then(|o| o.get(i))
            .and_then(|op| op.get("op"))
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    let (op, key) = match cause.details.get("path").and_then(Value::as_str) {
        Some(path) => {
            let mut seg = path.trim_start_matches('/').split('/');
            let first = seg.next();
            let op = (first == Some("ops"))
                .then(|| seg.next()?.parse().ok())
                .flatten()
                .and_then(op_name);
            let key = cause
                .details
                .get("field")
                .and_then(Value::as_str)
                .or_else(|| path.rsplit('/').next())
                .map(str::to_owned);
            (op, key)
        }
        None => {
            let failed = ops.and_then(|o| {
                o.iter()
                    .position(|op| serde_json::from_value::<Op>(op.clone()).is_err())
            });
            (failed.and_then(op_name), None)
        }
    };
    let what = match (&op, &key) {
        (Some(op), Some(key)) => format!("`{key}` of {op}"),
        (Some(op), None) => format!("the op {op}"),
        (None, Some(key)) => format!("the field `{key}`"),
        (None, None) => "this edit".to_owned(),
    };
    let mut details = json!({ "serverSchema": SCHEMA_VERSION, "clientSchema": client });
    if let Some(op) = op {
        details["op"] = json!(op);
    }
    if let Some(key) = key {
        details["key"] = json!(key);
    }
    CoreError::new(
        "EDIT_TOO_NEW",
        format!(
            "the server runs Finisher model {SCHEMA_VERSION}, which cannot read {what} of model \
             {client}: server update needed for this edit"
        ),
    )
    .with_details(details)
    .with_fix(format!("update the server to model schema {client}"))
}
