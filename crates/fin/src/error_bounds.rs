//! Bounds on what `fin` puts into an error document (readiness audit CLI-7; arch §9): an agent
//! reads the whole document, so nothing in it grows with what the server or the store holds.
//! `IDEM_KEY_REUSED` lists at most [`COMMITTED_OPS_MAX`] of the other commit's ops plus their
//! total, and an answer fin cannot decode is described ([`describe`]), never embedded.

use fin_core::{CoreError, Op};
use serde_json::{Value, json};

/// The most ops of another commit an `IDEM_KEY_REUSED` document lists.
pub(crate) const COMMITTED_OPS_MAX: usize = 20;
/// The longest prefix (bytes of JSON) of an undecodable answer an error document keeps.
pub(crate) const VALUE_PREFIX_BYTES: usize = 2048;

/// `committedOps` (the first [`COMMITTED_OPS_MAX`]) and `committedOpsTotal` of a commit's `ops`.
pub(crate) fn committed_ops(ops: &[Op]) -> (Value, usize) {
    let shown = &ops[..ops.len().min(COMMITTED_OPS_MAX)];
    (json!(shown), ops.len())
}

/// The JSON kind of `v`.
fn kind(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

/// `{valueKind, valueBytes, valuePrefix}` of `v`: its JSON's length and at most
/// [`VALUE_PREFIX_BYTES`] of it, cut at a character boundary.
pub(crate) fn describe(v: &Value) -> Value {
    let text = v.to_string();
    let mut end = text.len().min(VALUE_PREFIX_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    json!({ "valueKind": kind(v), "valueBytes": text.len(), "valuePrefix": &text[..end] })
}

/// `INTERNAL` for an answer of `tag` fin cannot decode (`e`): the RPC and [`describe`] of the
/// answer, never the answer itself.
pub(crate) fn undecodable(tag: &str, e: impl std::fmt::Display, value: &Value) -> CoreError {
    let mut details = describe(value);
    details["tag"] = json!(tag);
    crate::output::internal(
        format!("finisherd answered {tag} with an unexpected shape: {e}"),
        details,
    )
    .with_fix("use fin and finisherd from the same Finisher release")
}
