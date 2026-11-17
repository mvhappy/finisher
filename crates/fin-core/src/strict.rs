//! Strict keys for new input (CORE-2): a key of a client's transaction or a plugin's ops that
//! decoding ignored is `INVALID_OP` naming its path, so a typo such as `vaule` in `param.set`
//! is refused instead of resetting the parameter. Stored records stay lenient: only the entry
//! points (`fin-node`'s `parse_tx` and `pluginCommandOutcome`) run these checks.
//!
//! A key is checked only when the decoded value has no key of that name at the same place
//! (most keys do, so most need no work). Such a key is either unknown or known but written as
//! its default (`null`, `[]`) or under an alias (`clip.delete`). To tell them apart, the input
//! is decoded again with that key's value replaced by a string no field takes as its default;
//! if the result is still equal, nothing read the key.

use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::error::CoreError;
use crate::tx::{Op, Tx};

/// The replacement value of a probed key: a string, which no structured field accepts and a
/// string field keeps, so it changes the decode of every key that is read.
const PROBE: &str = "\u{1}fin:unread-key-probe";

/// `INVALID_OP` for the first key of `input` (a client's [`Tx`]) that decoding ignored, in
/// the transaction or any of its ops. `decoded` is `input` decoded and encoded again.
pub fn check_tx_fields(input: &Value, decoded: &Value) -> Result<(), CoreError> {
    if let (Value::Object(a), Value::Object(b)) = (input, decoded) {
        for (k, va) in a {
            match b.get(k) {
                None => probe_key::<Tx>(input, &[], 0, k)?,
                // Each op is its own document: probing one decodes that op, not the whole tx.
                Some(vb) if k == "ops" => {
                    if let (Value::Array(xs), Value::Array(ys)) = (va, vb) {
                        for (i, (x, y)) in xs.iter().zip(ys).enumerate() {
                            check_op_fields(i, x, y)?;
                        }
                    }
                }
                Some(vb) => check_known_fields::<Tx>(input, va, vb, &mut vec![k.clone()], 0)?,
            }
        }
    }
    Ok(())
}

/// [`check_tx_fields`] for one op at index `index` of its list (`/ops/<index>/...`): a
/// plugin's ops, which arrive without a transaction.
pub fn check_op_fields(index: usize, input: &Value, decoded: &Value) -> Result<(), CoreError> {
    let mut path = vec!["ops".to_string(), index.to_string()];
    check_known_fields::<Op>(input, input, decoded, &mut path, 2)
}

/// [`check_op_fields`] for a list: `input` the ops as sent (a plugin's `CommandOut::Tx`),
/// `ops` the same decoded. Input that is not a list of that length is not checked here: it
/// did not decode as `ops`.
pub fn check_ops_fields(input: &Value, ops: &[Op]) -> Result<(), CoreError> {
    let Value::Array(xs) = input else {
        return Ok(());
    };
    for (i, (x, op)) in xs.iter().zip(ops).enumerate() {
        let decoded = serde_json::to_value(op)
            .map_err(|e| CoreError::new("INTERNAL", format!("an op does not encode: {e}")))?;
        check_op_fields(i, x, &decoded)?;
    }
    Ok(())
}

/// Walks `input` (at `path` of `doc`) against `decoded`, probing each key `decoded` lacks.
/// `path` is the place in the client's document; its first `outer` segments lead to `doc`.
fn check_known_fields<T: DeserializeOwned + PartialEq>(
    doc: &Value,
    input: &Value,
    decoded: &Value,
    path: &mut Vec<String>,
    outer: usize,
) -> Result<(), CoreError> {
    match (input, decoded) {
        (Value::Object(a), Value::Object(b)) => {
            for (k, va) in a {
                match b.get(k) {
                    None => probe_key::<T>(doc, path, outer, k)?,
                    Some(vb) => {
                        path.push(k.clone());
                        let r = check_known_fields::<T>(doc, va, vb, path, outer);
                        path.pop();
                        r?;
                    }
                }
            }
            Ok(())
        }
        (Value::Array(a), Value::Array(b)) => {
            for (i, (va, vb)) in a.iter().zip(b).enumerate() {
                path.push(i.to_string());
                let r = check_known_fields::<T>(doc, va, vb, path, outer);
                path.pop();
                r?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// `INVALID_OP` when `doc` with `key` (of the object at `path`, past its first `outer`
/// segments) set to [`PROBE`] decodes to the same `T` as `doc` does: no field read the key.
fn probe_key<T: DeserializeOwned + PartialEq>(
    doc: &Value,
    path: &[String],
    outer: usize,
    key: &str,
) -> Result<(), CoreError> {
    let Ok(original) = serde_json::from_value::<T>(doc.clone()) else {
        return Ok(());
    };
    let mut probed = doc.clone();
    let mut at = &mut probed;
    // The path was walked in this document, so each step is there.
    for seg in path.get(outer..).unwrap_or_default() {
        let next = match at {
            Value::Object(m) => m.get_mut(seg),
            Value::Array(v) => seg.parse::<usize>().ok().and_then(|i| v.get_mut(i)),
            _ => None,
        };
        let Some(next) = next else { return Ok(()) };
        at = next;
    }
    let Value::Object(obj) = at else {
        return Ok(());
    };
    obj.insert(key.to_string(), Value::String(PROBE.into()));
    match serde_json::from_value::<T>(probed) {
        Ok(t) if t == original => Err(unknown(path, key)),
        _ => Ok(()),
    }
}

fn pointer(path: &[String], key: &str) -> String {
    let esc = |s: &str| s.replace('~', "~0").replace('/', "~1");
    let mut p: String = path.iter().map(|s| format!("/{}", esc(s))).collect();
    p.push('/');
    p.push_str(&esc(key));
    p
}

fn unknown(path: &[String], key: &str) -> CoreError {
    CoreError::new(
        "INVALID_OP",
        format!("unknown field `{key}` at {}", pointer(path, key)),
    )
    .with_details(json!({ "path": pointer(path, key), "field": key }))
    .with_fix(format!(
        "remove `{key}` or correct its name; the fields are in the fin-core Tx schema"
    ))
}
