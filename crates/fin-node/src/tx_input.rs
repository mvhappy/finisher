//! A client's transaction as `tx.commit` and `planCommit` take it (`tasks.rs`): decoded
//! strictly, with the members only the server sets and an `asset.add`'s media facts refused.
//! One from a client one additive model step ahead (#720, owner ruling option 1: stamped above
//! this server with a floor it meets, `minSchemaVersion`) is restamped to this server's version
//! first (`fin_core::upgrade::accept_ahead`) and read by the same strict read: an op or key it
//! leaves unread refuses that edit `EDIT_TOO_NEW` (`fin_core::upgrade::edit_too_new`). This is the
//! one entry of every client's edit: the WASM client, `fin` and agents (through finisherd).

use fin_core::{CoreError, Tx};
use napi::bindgen_prelude::*;
use serde_json::json;

use crate::reject;

/// A client's tx. Decoding normalises rationals and ignores unknown keys (stored data is read
/// leniently), so times not in canonical form are refused here (`INVALID_TIME` naming the
/// canonical form), and so are keys nothing decodes (`INVALID_OP` naming the path).
pub(crate) fn parse_tx(json: &str) -> Result<Tx> {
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
    Ok(tx)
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
