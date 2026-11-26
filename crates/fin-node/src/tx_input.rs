//! A client's transaction as `tx.commit` and `planCommit` take it (`tasks.rs`): decoded
//! strictly, with the members only the server sets and an `asset.add`'s media facts refused.
//! One from a client one additive model step ahead (#720, owner ruling option 1: stamped above
//! this server with a floor it meets, `minSchemaVersion`) is restamped to this server's version
//! first (`fin_core::upgrade::accept_ahead`) and read by the same strict read: an op or key it
//! leaves unread refuses that edit `EDIT_TOO_NEW` (`fin_core::upgrade::edit_too_new`), and so does
//! a parameter or effect kind it has no spec for at apply ([`at_apply`]); a malformed tx (a
//! failure no op or key explains) keeps `INVALID_OP`. This is the one entry of every client's
//! edit: the WASM client, `fin` and agents (through finisherd). `fontsPlan`'s pre-check reads
//! the ops the same way ([`parse_ops`]).

use fin_core::{CoreError, Op, Tx};
use napi::bindgen_prelude::*;
use serde_json::json;

use crate::reject;

/// A client's tx. Decoding normalises rationals and ignores unknown keys (stored data is read
/// leniently), so times not in canonical form are refused here (`INVALID_TIME` naming the
/// canonical form), and so are keys nothing decodes (`INVALID_OP` naming the path).
pub(crate) fn parse_tx(json: &str) -> Result<ClientTx> {
    let bad = |e: serde_json::Error| reject(decode_error(&e));
    let mut input: serde_json::Value = serde_json::from_str(json).map_err(bad)?;
    let ahead = fin_core::upgrade::accept_ahead(&mut input).map_err(reject)?;
    refuse_server_fields(&input).map_err(reject)?;
    refuse_media(&input).map_err(reject)?;
    // What this server cannot read of a newer client's edit is that edit's refusal (#720).
    let too_new = |e: CoreError| match ahead {
        Some(client) if e.code == "INVALID_OP" => {
            fin_core::upgrade::edit_too_new(&input, client, &e)
        }
        _ => e,
    };
    let tx: Tx = serde_json::from_value(input.clone())
        .map_err(|e| too_new(decode_error(&e)))
        .map_err(reject)?;
    let decoded = serde_json::to_value(&tx).map_err(bad)?;
    fin_core::check_canonical_times(&input, &decoded).map_err(reject)?;
    // A key decoding ignored (a typo) is refused, not dropped (CORE-2).
    fin_core::check_tx_fields(&input, &decoded)
        .map_err(too_new)
        .map_err(reject)?;
    Ok(ClientTx { tx, ahead })
}

/// A client's transaction as read by [`parse_tx`]: `ahead`, the client's own model version when
/// it was one additive step ahead and restamped to this server's (#720), for [`at_apply`].
pub(crate) struct ClientTx {
    pub tx: Tx,
    pub ahead: Option<u32>,
}

/// An apply-time refusal of an edit from a client `ahead` of this server: one that depends on
/// this model's specs alone (marked `specOnly` at its source, `fin_core::upgrade::SPEC_ONLY_CODES`:
/// a path or effect kind with no spec, an enum value or a bound beyond the spec) is
/// `EDIT_TOO_NEW` with the path (`fin_core::upgrade::too_new_at_apply`); anything else, and any
/// refusal of an edit at this server's version, is as it was.
pub(crate) fn at_apply(ahead: Option<u32>, e: CoreError) -> CoreError {
    match ahead {
        Some(client) => fin_core::upgrade::too_new_at_apply(client, e),
        None => e,
    }
}

/// The ops of a tx about to be committed, as `fontsPlan` takes them (`opsJson`, a JSON `Op[]`)
/// with the tx's `schemaVersion` and `minSchemaVersion` when the client sends them (#720): one
/// a step ahead whose floor this server meets is read by the same strict read as [`parse_tx`]'s
/// (an op or key it leaves unread is `EDIT_TOO_NEW`), returning the client's version for
/// [`at_apply`]; any other is decoded as before (`INVALID_OP`, "ops do not decode").
pub(crate) fn parse_ops(
    ops_json: &str,
    schema_version: Option<u32>,
    min_schema_version: Option<u32>,
) -> Result<(Vec<Op>, Option<u32>)> {
    let lenient = |e: serde_json::Error| {
        reject(
            CoreError::new("INVALID_OP", format!("ops do not decode: {e}"))
                .with_details(json!({ "reason": e.to_string() }))
                .with_fix("send the ops of the tx about to be committed"),
        )
    };
    let ops: serde_json::Value = serde_json::from_str(ops_json).map_err(lenient)?;
    let mut input = json!({ "schemaVersion": schema_version, "ops": ops });
    if let Some(floor) = min_schema_version {
        input[fin_core::upgrade::RECORD_FLOOR_KEY] = json!(floor);
    }
    let ahead = fin_core::upgrade::accept_ahead(&mut input).map_err(reject)?;
    let Some(client) = ahead else {
        return Ok((
            serde_json::from_value(input["ops"].take()).map_err(lenient)?,
            None,
        ));
    };
    let too_new = |e: CoreError| fin_core::upgrade::edit_too_new(&input, client, &e);
    let ops: Vec<Op> = serde_json::from_value(input["ops"].clone()).map_err(|e| {
        reject(too_new(CoreError::new(
            "INVALID_OP",
            format!("ops do not decode: {e}"),
        )))
    })?;
    fin_core::check_ops_fields(&input["ops"], &ops)
        .map_err(too_new)
        .map_err(reject)?;
    Ok((ops, ahead))
}

/// `INVALID_OP` for a transaction that does not decode.
fn decode_error(e: &serde_json::Error) -> CoreError {
    CoreError::new("INVALID_OP", format!("transaction does not decode: {e}"))
        .with_details(json!({ "reason": e.to_string() }))
        .with_fix("send a transaction matching the fin-core Tx schema")
}

/// The members only server code sets (arch D44, D53): `stack`, the undo stack a rollback's
/// record acts on, and `subject`. Decoding accepts both (the log holds them), so a client tx
/// naming either is refused here: `INVALID_OP`, `details.path` the member.
fn refuse_server_fields(input: &serde_json::Value) -> std::result::Result<(), CoreError> {
    match ["stack", "subject"]
        .into_iter()
        .find(|k| input.get(k).is_some())
    {
        Some(k) => Err(
            CoreError::new("INVALID_OP", format!("a transaction does not take {k}"))
                .with_details(json!({ "path": k, "field": k }))
                .with_fix(format!(
                    "send the transaction without {k}: only the server sets it"
                )),
        ),
        None => Ok(()),
    }
}

/// An `asset.add` carries the model's fields only: `MediaInfo` is in the `asset.probe` answer
/// and never stored (sub-project 6 spec §4.4). Decoding would drop the unknown key silently;
/// refusing it tells a client that sent it.
fn refuse_media(input: &serde_json::Value) -> std::result::Result<(), CoreError> {
    let ops = input
        .get("ops")
        .and_then(|o| o.as_array())
        .map_or(&[][..], |v| v.as_slice());
    for (i, op) in ops.iter().enumerate() {
        if op.get("op").and_then(|o| o.as_str()) == Some("asset.add") && op.get("media").is_some() {
            return Err(CoreError::new("INVALID_OP", "asset.add does not take media facts")
                .with_details(json!({ "path": format!("/ops/{i}/media") }))
                .with_fix("send the probe's kind, duration, video and audio only; media stays in the asset.probe answer"));
        }
    }
    Ok(())
}
