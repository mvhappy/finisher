//! Bounds on what `fin` puts into an error document (readiness audit CLI-7; arch §9): an agent
//! reads the whole document, so nothing in it grows with what the server or the store holds.
//! `IDEM_KEY_REUSED` lists at most [`COMMITTED_OPS_MAX`] of the other commit's ops, together at
//! most [`COMMITTED_OPS_BYTES`], plus their total; an answer fin cannot decode is described
//! ([`describe`]), never embedded, and so is a decode error's text ([`error_text`]: serde quotes
//! the value it refused, whole).

use fin_core::{CoreError, Op};
use serde_json::{Value, json};

/// The most ops of another commit an `IDEM_KEY_REUSED` document lists.
pub(crate) const COMMITTED_OPS_MAX: usize = 20;
/// The most bytes of JSON the ops an `IDEM_KEY_REUSED` document lists take together.
pub(crate) const COMMITTED_OPS_BYTES: usize = 16 * 1024;
/// The longest prefix (bytes of JSON) of an undecodable answer an error document keeps.
pub(crate) const VALUE_PREFIX_BYTES: usize = 2048;
/// The longest text (bytes) of a decode error an error document keeps.
pub(crate) const ERROR_TEXT_BYTES: usize = 512;

/// `committedOps` and `committedOpsTotal` of a commit's `ops`: its first ops, at most
/// [`COMMITTED_OPS_MAX`] of them and [`COMMITTED_OPS_BYTES`] of JSON together (the list stops
/// before the first op that would pass it, so a large first op lists none).
pub(crate) fn committed_ops(ops: &[Op]) -> (Value, usize) {
    let mut shown = Vec::new();
    let mut bytes = 2; // `[]`
    for op in ops.iter().take(COMMITTED_OPS_MAX) {
        let v = json!(op);
        let n = v.to_string().len() + usize::from(!shown.is_empty());
        if bytes + n > COMMITTED_OPS_BYTES {
            break;
        }
        bytes += n;
        shown.push(v);
    }
    (Value::Array(shown), ops.len())
}

/// The longest prefix of `text` of at most `max` bytes that ends at a character boundary.
fn prefix(text: &str, max: usize) -> &str {
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// `e`'s text, at most [`ERROR_TEXT_BYTES`] (cut at a character boundary, then `…`).
pub(crate) fn error_text(e: impl std::fmt::Display) -> String {
    let text = e.to_string();
    if text.len() <= ERROR_TEXT_BYTES {
        return text;
    }
    format!("{}…", prefix(&text, ERROR_TEXT_BYTES))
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
    json!({ "valueKind": kind(v), "valueBytes": text.len(), "valuePrefix": prefix(&text, VALUE_PREFIX_BYTES) })
}

/// `INTERNAL` for an answer of `tag` fin cannot decode (`e`): the RPC, [`describe`] of the
/// answer and the bounded [`error_text`] of `e`, never the answer itself.
pub(crate) fn undecodable(tag: &str, e: impl std::fmt::Display, value: &Value) -> CoreError {
    let mut details = describe(value);
    details["tag"] = json!(tag);
    crate::output::internal(
        format!(
            "finisherd answered {tag} with an unexpected shape: {}",
            error_text(e)
        ),
        details,
    )
    .with_fix("use fin and finisherd from the same Finisher release")
}
