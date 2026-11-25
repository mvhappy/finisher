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
                None if unread::<Tx>(input, &[], 0, k) => return Err(unknown(&[], k)),
                None => {}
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

/// Walks `input` (at `path` of `doc`) against `decoded`, probing each key `decoded` lacks;
/// the first unread one is `INVALID_OP`. `path` is the place in the client's document; its
/// first `outer` segments lead to `doc`.
fn check_known_fields<T: DeserializeOwned + PartialEq>(
    doc: &Value,
    input: &Value,
    decoded: &Value,
    path: &mut Vec<String>,
    outer: usize,
) -> Result<(), CoreError> {
    walk::<T>(doc, input, decoded, path, outer, false, &mut |p, k| {
        Err(unknown(p, k))
    })
}

/// The keys of `doc` (a stored value) that decoding as `T` ignored (`decoded` is `doc`
/// decoded and encoded again), anywhere but under the top-level keys in `skip`: the counting
/// mode of the strict walk, for the tolerant read of a newer value (arch D39). It also
/// descends into a value the re-encoding left out although a field read it (an object that
/// decoded to its default, which is omitted), so a key inside it is not missed.
pub(crate) fn count_unread<T: DeserializeOwned + PartialEq>(
    doc: &Value,
    decoded: &Value,
    skip: &[&str],
) -> usize {
    count_unread_upto::<T>(doc, decoded, skip, usize::MAX)
}

/// [`count_unread`], stopping at the `upto`th key found: each probe of an unread key decodes
/// the whole document, so a caller that only asks whether there is one stops at the first.
pub(crate) fn count_unread_upto<T: DeserializeOwned + PartialEq>(
    doc: &Value,
    decoded: &Value,
    skip: &[&str],
    upto: usize,
) -> usize {
    let Value::Object(a) = doc else {
        return 0;
    };
    let view: serde_json::Map<String, Value> = a
        .iter()
        .filter(|(k, _)| !skip.contains(&k.as_str()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let mut n = 0;
    let mut count = |_: &[String], _: &str| {
        n += 1;
        if n >= upto {
            // Enough found: the walk stops here.
            return Err(CoreError::new("INTERNAL", "enough unread keys"));
        }
        Ok(())
    };
    // Counting fails only to stop at `upto`.
    let _ = walk::<T>(
        doc,
        &Value::Object(view),
        decoded,
        &mut vec![],
        0,
        true,
        &mut count,
    );
    n
}

/// A value of `v`'s shape with nothing in it: what a walk compares a left-out value with, so
/// every key inside it is probed.
fn hollow(v: &Value) -> Value {
    match v {
        Value::Object(_) => Value::Object(serde_json::Map::new()),
        Value::Array(xs) => Value::Array(xs.iter().map(hollow).collect()),
        _ => Value::Null,
    }
}

/// What the walk does with an unread key at a path: refuse it, or count it.
type Found<'a> = dyn FnMut(&[String], &str) -> Result<(), CoreError> + 'a;

/// Walks `input` (at `path` of `doc`) against `decoded`, calling `found` with each key
/// `decoded` lacks that no field of `T` reads ([`unread`]).
/// With `deep`, a key `decoded` lacks that a field does read is walked against [`hollow`].
fn walk<T: DeserializeOwned + PartialEq>(
    doc: &Value,
    input: &Value,
    decoded: &Value,
    path: &mut Vec<String>,
    outer: usize,
    deep: bool,
    found: &mut Found<'_>,
) -> Result<(), CoreError> {
    match (input, decoded) {
        (Value::Object(a), Value::Object(b)) => {
            for (k, va) in a {
                let hollowed;
                let vb = match b.get(k) {
                    None if unread::<T>(doc, path, outer, k) => {
                        found(path, k)?;
                        continue;
                    }
                    None if deep => {
                        hollowed = hollow(va);
                        &hollowed
                    }
                    None => continue,
                    Some(vb) => vb,
                };
                path.push(k.clone());
                let r = walk::<T>(doc, va, vb, path, outer, deep, found);
                path.pop();
                r?;
            }
            Ok(())
        }
        (Value::Array(a), Value::Array(b)) => {
            for (i, (va, vb)) in a.iter().zip(b).enumerate() {
                path.push(i.to_string());
                let r = walk::<T>(doc, va, vb, path, outer, deep, found);
                path.pop();
                r?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Whether `doc` with `key` (of the object at `path`, past its first `outer` segments) set to
/// [`PROBE`] decodes to the same `T` as `doc` does: no field read the key.
fn unread<T: DeserializeOwned + PartialEq>(
    doc: &Value,
    path: &[String],
    outer: usize,
    key: &str,
) -> bool {
    let Ok(original) = serde_json::from_value::<T>(doc.clone()) else {
        return false;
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
        let Some(next) = next else { return false };
        at = next;
    }
    let Value::Object(obj) = at else {
        return false;
    };
    obj.insert(key.to_string(), Value::String(PROBE.into()));
    matches!(serde_json::from_value::<T>(probed), Ok(t) if t == original)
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
