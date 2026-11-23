//! The references of a pending proposal (#321, arch D50), for [`crate::core::pending`]:
//!
//! - `{"pending": txId, "placeholder": "$x"}` stands where an id does ([`Op::refs_mut`]) and
//!   names an entity of an earlier pending tx; it is decoded here into a [`Ref`] and that tx's
//!   speculative id written in its place.
//! - A bare speculative id is refused wherever an op names an id: in its id slots and in the
//!   effect segment of its parameter paths ([`Op::try_for_each_ref`]). Speculative ids are
//!   recomputed whenever the queue under them changes (a withdraw, a drop, a foreign record), so a
//!   bare one would silently come to name another entity; the stable name is the pair above.
//!   Only ids speculative *now* are refused: an id a tx held before a recompute can equal a bare
//!   committed id that a foreign record brought back (an undo of a delete), and is then taken as
//!   that entity. Naming a pending entity inside a path segment is not supported yet.
//! - Any other object with exactly the keys `pending` and `placeholder` is refused
//!   (`INVALID_FORMAT`): the form is reserved.

use std::collections::BTreeMap;

use fin_core::{CoreError, Op};
use serde_json::{Map, Value, json};

/// What a reference to a pending entity points at now.
#[derive(Debug, Clone)]
pub(crate) enum Target {
    Pending,
    Real(String),
    Gone,
}

/// `{pending, placeholder}` at `ops[op].refs_mut()[slot]`.
#[derive(Debug, Clone)]
pub(crate) struct Ref {
    pub op: usize,
    pub slot: usize,
    pub tx_id: String,
    pub placeholder: String,
    pub target: Target,
}

/// A drawn pending tx: its txId and speculative bindings (placeholder to bare id).
pub(crate) type Drawn<'a> = (&'a str, &'a BTreeMap<String, String>);

/// The string a `{pending, placeholder}` object stands as between parsing and [`Op::refs_mut`];
/// never kept, never sent, and refused in a proposal's own strings.
const MARK: &str = "\u{1}pending\u{1}";

/// `INVALID_FORMAT` for a proposal that does not decode.
pub(crate) fn invalid(reason: impl std::fmt::Display) -> CoreError {
    CoreError::new(
        "INVALID_FORMAT",
        format!("the proposal does not decode: {reason}"),
    )
    .with_details(json!({ "what": "proposal", "reason": reason.to_string() }))
    .with_fix("pass {txId, author, branch, schemaVersion, ops}, txId non-empty")
}

pub(crate) fn not_found(tx_id: &str, placeholder: Option<&str>, why: &str) -> CoreError {
    CoreError::new("NOT_FOUND", format!("pending tx {tx_id} {why}"))
        .with_details(json!({ "kind": "pending", "id": tx_id, "placeholder": placeholder }))
        .with_fix("name an entity of a tx that is still pending, or its real id once resolved")
}

/// `INVALID_REQUEST` for a bare speculative id: it is not a stable name.
fn speculative(id: &str, tx_id: &str, placeholder: &str) -> CoreError {
    CoreError::new(
        "INVALID_REQUEST",
        format!("{id} is pending tx {tx_id}'s speculative id for {placeholder}; it may change"),
    )
    .with_details(json!({ "id": id, "pending": tx_id, "placeholder": placeholder }))
    .with_fix(format!(
        "name the entity as {{\"pending\": \"{tx_id}\", \"placeholder\": \"{placeholder}\"}}"
    ))
}

/// Decodes a proposal's ops: each `{pending, placeholder}` becomes a [`Ref`] with `drawn`'s
/// speculative id written in its slot. Errors: `INVALID_FORMAT` (an op that does not decode, a
/// reference that does not stand where an id does, the reserved mark in the proposal's own
/// text), `INVALID_REQUEST` (a bare speculative id of `drawn`), `NOT_FOUND` (a reference to a
/// tx not drawn, or to a placeholder it does not bind).
pub(crate) fn decode(
    raw: Vec<Value>,
    drawn: &[Drawn<'_>],
) -> Result<(Vec<Op>, Vec<Ref>), CoreError> {
    let mut found = Vec::new();
    let mut ops = Vec::with_capacity(raw.len());
    for mut v in raw {
        mark(&mut v, &mut found)?;
        ops.push(serde_json::from_value::<Op>(v).map_err(invalid)?);
    }
    for op in &mut ops {
        op.try_for_each_ref(|r| refuse_speculative(r, drawn))?;
    }
    let mut used = vec![false; found.len()];
    let mut refs = Vec::with_capacity(found.len());
    for (i, op) in ops.iter_mut().enumerate() {
        for (slot, r) in op.refs_mut().into_iter().enumerate() {
            let Some(n) = r.strip_prefix(MARK) else {
                continue;
            };
            let n = n
                .parse::<usize>()
                .ok()
                .filter(|&n| used.get(n) == Some(&false))
                .ok_or_else(|| invalid("a pending reference is used more than once"))?;
            used[n] = true;
            let (tx_id, placeholder) = found[n].clone();
            let Some((_, b)) = drawn.iter().find(|(t, _)| *t == tx_id) else {
                return Err(not_found(
                    &tx_id,
                    Some(&placeholder),
                    "is not pending and drawn",
                ));
            };
            let Some(id) = b.get(&placeholder) else {
                return Err(not_found(
                    &tx_id,
                    Some(&placeholder),
                    "binds no such placeholder",
                ));
            };
            r.clone_from(id);
            refs.push(Ref {
                op: i,
                slot,
                tx_id,
                placeholder,
                target: Target::Pending,
            });
        }
    }
    if used.contains(&false) {
        return Err(invalid("a pending reference stands only where an id does"));
    }
    Ok((ops, refs))
}

fn refuse_speculative(r: &str, drawn: &[Drawn<'_>]) -> Result<(), CoreError> {
    for (tx_id, b) in drawn {
        if let Some((placeholder, _)) = b.iter().find(|(_, id)| id.as_str() == r) {
            return Err(speculative(r, tx_id, placeholder));
        }
    }
    Ok(())
}

/// Replaces every `{pending, placeholder}` object under `v` with [`MARK`]`<n>`, pushing `n`'s
/// pair onto `found`; a string of the proposal's own holding [`MARK`] is refused.
fn mark(v: &mut Value, found: &mut Vec<(String, String)>) -> Result<(), CoreError> {
    match v {
        Value::Object(m) => {
            if let Some(pair) = pending_pair(m) {
                *v = Value::String(format!("{MARK}{}", found.len()));
                found.push(pair);
                return Ok(());
            }
            m.values_mut().try_for_each(|x| mark(x, found))
        }
        Value::Array(a) => a.iter_mut().try_for_each(|x| mark(x, found)),
        Value::String(s) if s.contains(MARK) => Err(invalid("a string holds a reserved mark")),
        _ => Ok(()),
    }
}

fn pending_pair(m: &Map<String, Value>) -> Option<(String, String)> {
    if m.len() != 2 {
        return None;
    }
    let tx = m.get("pending")?.as_str()?;
    let ph = m.get("placeholder")?.as_str()?;
    Some((tx.to_string(), ph.to_string()))
}
