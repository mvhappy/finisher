//! The references of a pending proposal (#321, arch D50), for [`crate::core::pending`]:
//!
//! - `{"pending": txId, "placeholder": "$x"}` stands where an id does ([`Op::refs_mut`]) and
//!   names an entity of an earlier pending tx; it is decoded here into a [`Ref`] and that tx's
//!   namespaced placeholder written in its place: the queue is rebased as one transaction (the
//!   concat), where each tx's placeholders carry its ordinal ([`crate::core::pending_names`]).
//! - `{"pending": txId, "placeholder": "$b", "param": "radius"}` stands as the parameter path
//!   of a `param.set`, `keyframe.set` or `keyframe.remove` and names `param` of an effect of an
//!   earlier pending tx (#572): it is the path `effects.<that effect>.<param>`, its effect
//!   segment a [`Ref`] like the one above (`effects.$q<k>_b.radius` in the concat, the real id
//!   once that tx resolved). Refs are numbered in [`Op::try_for_each_ref`] order: an op's id
//!   slots, then its path segments.
//! - A bare speculative id is refused wherever an op names an id: in its id slots and in the
//!   effect segment of its parameter paths ([`Op::try_for_each_ref`]). Speculative ids are
//!   recomputed whenever the queue under them changes (a withdraw, a drop, a foreign record), so a
//!   bare one would silently come to name another entity; the stable names are the forms above.
//!   Only ids speculative *now* are refused: an id a tx held before a recompute can equal a bare
//!   committed id that a foreign record brought back (an undo of a delete), and is then taken as
//!   that entity.
//! - Either form anywhere else (the path form where an id stands, the id form as a path, either
//!   in another field) is refused (`INVALID_FORMAT`): the forms are reserved.

use std::collections::BTreeMap;

use fin_core::{CoreError, Op};
use serde_json::{Map, Value, json};

use crate::core::pending::{Entry, Pending};
use crate::core::pending_names::{foreign, ns, strip};

/// What a reference to a pending entity points at now.
#[derive(Debug, Clone)]
pub(crate) enum Target {
    /// The earlier tx is pending: the reference holds its namespaced placeholder
    /// ([`crate::core::pending_names::ns`]).
    Pending,
    /// The earlier tx resolved: the reference holds its real id.
    Real,
    Gone,
}

/// A reference to `placeholder` of the pending tx `tx_id`.
#[derive(Debug, Clone)]
pub(crate) struct Ref {
    pub tx_id: String,
    pub placeholder: String,
    pub target: Target,
}

/// A drawn pending tx: its txId, queue ordinal and speculative bindings (placeholder to bare id).
pub(crate) type Drawn<'a> = (&'a str, u64, &'a BTreeMap<String, String>);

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

/// Decodes a proposal's ops for the queue under ordinal `ord`: its own placeholders are
/// namespaced ([`ns`]), and each reference becomes a [`Ref`] with the earlier tx's namespaced
/// placeholder written in its slot (the concat's name for it). Errors: `INVALID_FORMAT` (an op
/// that does not decode, a reference that does not stand where its form may, the reserved mark
/// in the proposal's own text), `INVALID_REQUEST` (a bare speculative id of `drawn`),
/// `NOT_FOUND` (a reference to a tx not drawn, or to a placeholder it does not bind).
pub(crate) fn decode(
    raw: Vec<Value>,
    drawn: &[Drawn<'_>],
    ord: u64,
) -> Result<(Vec<Op>, Vec<Ref>), CoreError> {
    let mut found = Vec::new();
    let mut ops = Vec::with_capacity(raw.len());
    for mut v in raw {
        mark(&mut v, &mut found)?;
        ops.push(serde_json::from_value::<Op>(v).map_err(invalid)?);
    }
    for op in &mut ops {
        op.try_for_each_ref(|r| refuse_speculative(r, drawn))?;
        op.for_each_ref(|r| {
            if r.starts_with('$') {
                *r = ns(ord, r);
            }
        });
    }
    let mut used = vec![false; found.len()];
    let mut refs = Vec::with_capacity(found.len());
    for op in &mut ops {
        let ids = op.refs_mut().len();
        let paths = matches!(
            op,
            Op::ParamSet(_) | Op::KeyframeSet(_) | Op::KeyframeRemove(_)
        );
        let mut slot = 0;
        op.try_for_each_ref(|r| {
            let at_path = slot >= ids;
            slot += 1;
            let Some(n) = r.strip_prefix(MARK) else {
                return Ok(());
            };
            let n = n
                .parse::<usize>()
                .ok()
                .filter(|&n| used.get(n) == Some(&false))
                .ok_or_else(|| invalid("a pending reference is used more than once"))?;
            let f = &found[n];
            if f.path != at_path || (at_path && !paths) {
                return Err(invalid(misplaced(f.path)));
            }
            used[n] = true;
            let Some((_, at, b)) = drawn.iter().find(|(t, ..)| *t == f.tx_id) else {
                return Err(not_found(
                    &f.tx_id,
                    Some(&f.placeholder),
                    "is not pending and drawn",
                ));
            };
            if !b.contains_key(&f.placeholder) {
                return Err(not_found(
                    &f.tx_id,
                    Some(&f.placeholder),
                    "binds no such placeholder",
                ));
            }
            *r = ns(*at, &f.placeholder);
            refs.push(Ref {
                tx_id: f.tx_id.clone(),
                placeholder: f.placeholder.clone(),
                target: Target::Pending,
            });
            Ok(())
        })?;
    }
    if let Some(n) = used.iter().position(|u| !u) {
        return Err(invalid(misplaced(found[n].path)));
    }
    Ok((ops, refs))
}

impl Pending {
    /// Entry `i`'s form names an entity of an earlier entry by its namespaced placeholder
    /// without having written a reference: its time-form keyframe ops took their key form over
    /// the queue (#623; a time-form op is bound once, in the frame its author wrote it over, its
    /// earlier pending edits included). Each such name is a reference too, so it is retargeted
    /// when that tx resolves and drops with it when that tx is dropped.
    pub(crate) fn track_bound(&mut self, i: usize) {
        let (before, rest) = self.entries.split_at_mut(i);
        let e = &mut rest[0];
        for (k, name) in foreign(&e.form, e.ord) {
            let Some(t) = before.iter().find(|t| t.ord == k) else {
                // Only an earlier entry's name can be met; `own_only` refuses to send one.
                debug_assert!(false, "{} names {name} of no earlier entry", e.tx_id);
                continue;
            };
            let placeholder = strip(&name);
            let known = e
                .refs
                .iter()
                .any(|r| r.tx_id == t.tx_id && r.placeholder == placeholder);
            if !known {
                e.refs.push(Ref {
                    tx_id: t.tx_id.clone(),
                    placeholder,
                    target: Target::Pending,
                });
            }
        }
    }

    /// Every name a form holds of another tx's without a reference to it (`txId: name`):
    /// empty, whatever happened to the queue; for tests.
    pub fn untracked(&self) -> Vec<String> {
        let mut out = Vec::new();
        for e in &self.entries {
            for (k, name) in foreign(&e.form, e.ord) {
                let owner = self.entries.iter().find(|t| t.ord == k);
                let tracked = owner.is_some_and(|t| {
                    e.refs
                        .iter()
                        .any(|r| r.tx_id == t.tx_id && r.placeholder == strip(&name))
                });
                if !tracked {
                    out.push(format!("{}: {name}", e.tx_id));
                }
            }
        }
        out
    }
}

/// Fails closed when the send form of `e` (`ops`, namespaced) still holds another tx's
/// placeholder: stripped, it would read as one of its own and mint a new entity (#623).
pub(crate) fn own_only(e: &Entry, ops: &[Op]) -> Result<(), CoreError> {
    match foreign(ops, e.ord).first() {
        None => Ok(()),
        Some((_, name)) => Err(CoreError::new(
            "INTERNAL",
            format!(
                "pending tx {} still names {name} of another pending tx; it is not sent",
                e.tx_id
            ),
        )
        .with_details(json!({ "txId": e.tx_id, "name": name }))),
    }
}

/// Why a reference of the path form (`path`) or the id form is refused where it stands.
fn misplaced(path: bool) -> &'static str {
    if path {
        "a pending path reference stands only at a parameter path"
    } else {
        "a pending reference stands only where an id does"
    }
}

fn refuse_speculative(r: &str, drawn: &[Drawn<'_>]) -> Result<(), CoreError> {
    for (tx_id, _, b) in drawn {
        if let Some((placeholder, _)) = b.iter().find(|(_, id)| id.as_str() == r) {
            return Err(speculative(r, tx_id, placeholder));
        }
    }
    Ok(())
}

/// A reference as the proposal wrote it: the path form (`path`) or the id form.
struct Found {
    tx_id: String,
    placeholder: String,
    path: bool,
}

/// Replaces every reference under `v` with [`MARK`]`<n>` (the id form) or
/// `effects.`[`MARK`]`<n>.<param>` (the path form), pushing `n`'s reference onto `found`; a
/// string of the proposal's own holding [`MARK`], as a value or as an object key, is refused.
fn mark(v: &mut Value, found: &mut Vec<Found>) -> Result<(), CoreError> {
    match v {
        Value::Object(m) if m.keys().any(|k| k.contains(MARK)) => {
            Err(invalid("a string holds a reserved mark"))
        }
        Value::Object(m) => {
            if let Some((f, param)) = pending_form(m) {
                let at = format!("{MARK}{}", found.len());
                *v = Value::String(match param {
                    Some(p) if p.contains(MARK) => {
                        return Err(invalid("a string holds a reserved mark"));
                    }
                    Some(p) => format!("effects.{at}.{p}"),
                    None => at,
                });
                found.push(f);
                return Ok(());
            }
            m.values_mut().try_for_each(|x| mark(x, found))
        }
        Value::Array(a) => a.iter_mut().try_for_each(|x| mark(x, found)),
        Value::String(s) if s.contains(MARK) => Err(invalid("a string holds a reserved mark")),
        _ => Ok(()),
    }
}

/// The reference `m` is, with its `param` for the path form: exactly the string keys `pending`
/// and `placeholder`, and `param` for the path form.
fn pending_form(m: &Map<String, Value>) -> Option<(Found, Option<String>)> {
    let param = match m.len() {
        2 => None,
        3 => Some(m.get("param")?.as_str()?.to_string()),
        _ => return None,
    };
    let tx = m.get("pending")?.as_str()?;
    let ph = m.get("placeholder")?.as_str()?;
    let f = Found {
        tx_id: tx.to_string(),
        placeholder: ph.to_string(),
        path: param.is_some(),
    };
    Some((f, param))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The path form names the earlier tx's effect by its namespaced placeholder, numbered
    /// after the op's id slots (#572).
    #[test]
    fn path_ref_is_the_earlier_txs_namespaced_placeholder() {
        let b: BTreeMap<String, String> =
            [("$c".into(), "c4".into()), ("$f".into(), "fx1".into())].into();
        let drawn: [Drawn<'_>; 1] = [("p1", 3, &b)];
        let raw = vec![json!({"op": "param.set", "value": 5.0,
            "path": {"pending": "p1", "placeholder": "$f", "param": "radius"},
            "item": {"pending": "p1", "placeholder": "$c"}})];
        let (ops, refs) = decode(raw, &drawn, 4).unwrap();
        let v = serde_json::to_value(&ops[0]).unwrap();
        assert_eq!(v["item"], "$q3_c");
        assert_eq!(v["path"], "effects.$q3_f.radius");
        let named: Vec<&str> = refs.iter().map(|r| r.placeholder.as_str()).collect();
        assert_eq!(named, ["$c", "$f"]);
        // The concat's name stands as one effect segment.
        assert_eq!(
            fin_core::params::effect_path("effects.$q3_f.radius"),
            Some(("$q3_f", "radius"))
        );
    }
}
