//! Names in the queue's one-transaction form (#321, arch D50, Task 4): the queue is predicted as
//! the concatenation of its transactions' ops (the concat), so each tx's own placeholders carry
//! its queue ordinal: `$x` of the tx with ordinal 3 is `$q3_x` there. The prefix holds no `.`,
//! so a namespaced placeholder still stands as one segment of a parameter path. What leaves the
//! core (a send form, bindings, an error) is stripped back to the tx's own names.

use std::collections::BTreeMap;

use fin_core::{CoreError, Op};
use serde_json::Value;

/// `$x` of the tx with ordinal `ord`, in the concat: `$q<ord>_x`.
pub(crate) fn ns(ord: u64, placeholder: &str) -> String {
    let rest = placeholder.strip_prefix('$').unwrap_or(placeholder);
    format!("$q{ord}_{rest}")
}

/// The length of a namespace prefix (`$q<digits>_`) at the start of `s`, if it has one.
fn prefix_len(s: &str) -> Option<usize> {
    let digits = s.strip_prefix("$q")?;
    let n = digits.bytes().take_while(u8::is_ascii_digit).count();
    (n > 0 && digits.as_bytes().get(n) == Some(&b'_')).then_some(2 + n + 1)
}

/// `s` with a leading namespace prefix replaced by `$` (`$q3_x` → `$x`); other strings as they
/// are.
pub(crate) fn strip(s: &str) -> String {
    match prefix_len(s) {
        Some(n) => format!("${}", &s[n..]),
        None => s.to_string(),
    }
}

/// Whether `s` is a placeholder of the tx with ordinal `ord` in the concat.
pub(crate) fn owned_by(s: &str, ord: u64) -> bool {
    s.strip_prefix(&format!("$q{ord}_")).is_some()
}

/// Namespaces every placeholder of `ops` not namespaced yet as the tx with ordinal `ord`'s.
pub(crate) fn ns_ops(ops: &mut [Op], ord: u64) {
    for op in ops {
        op.for_each_ref(|r| {
            if r.starts_with('$') && prefix_len(r).is_none() {
                *r = ns(ord, r);
            }
        });
    }
}

/// `ops` with every namespaced placeholder stripped (in id slots and parameter paths).
pub(crate) fn strip_ops(ops: &[Op]) -> Vec<Op> {
    let mut out = ops.to_vec();
    for op in &mut out {
        op.for_each_ref(|r| {
            if prefix_len(r).is_some() {
                *r = strip(r);
            }
        });
    }
    out
}

/// Every namespaced placeholder of `ops` another tx owns (one of an ordinal other than `ord`),
/// with that ordinal, once each (in id slots and parameter paths).
pub(crate) fn foreign(ops: &[Op], ord: u64) -> Vec<(u64, String)> {
    let mut out: Vec<(u64, String)> = Vec::new();
    for op in ops {
        op.clone().for_each_ref(|r| {
            if let Some(n) = prefix_len(r)
                && let Ok(k) = r[2..n - 1].parse::<u64>()
                && k != ord
                && !out.iter().any(|(_, x)| x == r)
            {
                out.push((k, r.clone()));
            }
        });
    }
    out
}

/// Replaces `from` by `to` wherever an op of `ops` names it (id slots and path segments).
pub(crate) fn replace(ops: &mut [Op], from: &str, to: &str) {
    for op in ops {
        op.for_each_ref(|r| {
            if r == from {
                *r = to.to_string();
            }
        });
    }
}

/// The bindings of the tx with ordinal `ord`, from the concat's: its own names, stripped.
pub(crate) fn bindings_of(all: &BTreeMap<String, String>, ord: u64) -> BTreeMap<String, String> {
    all.iter()
        .filter(|(k, _)| owned_by(k, ord))
        .map(|(k, v)| (strip(k), v.clone()))
        .collect()
}

/// Names the keys a canonicalisation minted for ops `off..` of the concat (`$kf<k>`, `$kf<k>_<n>`)
/// as placeholders of the tx with ordinal `ord` (`$q<ord>_kf<k - off>`), so they stay stable
/// when the ops before them change; a name the tx already uses gets `_m` until it is free.
pub(crate) fn own_minted(ops: &mut [Op], ord: u64, off: usize) {
    let mut minted: Vec<String> = Vec::new();
    let mut used: Vec<String> = Vec::new();
    for op in ops.iter_mut() {
        op.for_each_ref(|r| {
            if r.starts_with('$') && prefix_len(r).is_none() {
                if !minted.contains(r) {
                    minted.push(r.clone());
                }
            } else if r.starts_with('$') {
                used.push(r.clone());
            }
        });
    }
    for m in minted {
        let local = m
            .strip_prefix("$kf")
            .and_then(|rest| {
                let n = rest.bytes().take_while(u8::is_ascii_digit).count();
                let k: usize = rest[..n].parse().ok()?;
                Some(format!("kf{}{}", k.checked_sub(off)?, &rest[n..]))
            })
            .unwrap_or_else(|| m.trim_start_matches('$').to_string());
        let mut name = ns(ord, &local);
        while used.contains(&name) {
            name.push_str("_m");
        }
        used.push(name.clone());
        replace(ops, &m, &name);
    }
}

/// An error the concat met, as the error of the tx it falls in: that tx's `txId`, its own op
/// index (`opIndex - off`, in `details` and in each object naming the concat, such as a listed
/// conflict; an op index in any other object is another's and stays), and its own placeholder
/// names. `concat_id` is the concat's txId.
pub(crate) fn localize(e: CoreError, concat_id: &str, tx_id: &str, off: usize) -> CoreError {
    let Ok(mut v) = serde_json::to_value(&e) else {
        return e;
    };
    if let Value::Object(m) = &mut v {
        for (k, x) in m.iter_mut() {
            fix_value(x, concat_id, tx_id, off, k == "details");
        }
    }
    if let Some(msg) = v.get_mut("message")
        && let Value::String(m) = msg
    {
        *m = rewrite_message(m, concat_id, tx_id, off);
    }
    serde_json::from_value(v).unwrap_or(e)
}

/// `v` localized ([`localize`]); `top`: it is the error's `details`, the concat's own when it
/// names no tx.
fn fix_value(v: &mut Value, concat_id: &str, tx_id: &str, off: usize, top: bool) {
    match v {
        Value::Object(m) => {
            let ours = match m.get("txId").and_then(Value::as_str) {
                Some(t) if t == concat_id => {
                    m.insert("txId".into(), Value::from(tx_id));
                    true
                }
                Some(_) => false,
                None => top,
            };
            if ours && let Some(k) = m.get("opIndex").and_then(Value::as_u64) {
                let k = usize::try_from(k).unwrap_or(usize::MAX);
                m.insert("opIndex".into(), Value::from(k.saturating_sub(off)));
            }
            for (_, x) in m.iter_mut() {
                if !x.is_number() {
                    fix_value(x, concat_id, tx_id, off, false);
                }
            }
        }
        Value::Array(a) => a
            .iter_mut()
            .for_each(|x| fix_value(x, concat_id, tx_id, off, false)),
        Value::String(s) => *s = strip_all(s),
        _ => {}
    }
}

/// `s` with every namespace prefix in it stripped (`… $q3_x …` → `… $x …`).
fn strip_all(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find("$q") {
        out.push_str(&rest[..i]);
        match prefix_len(&rest[i..]) {
            Some(n) => {
                out.push('$');
                rest = &rest[i + n..];
            }
            None => {
                out.push_str("$q");
                rest = &rest[i + 2..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The engine's `op <k> of <txId>` with the tx's own index and id, then [`strip_all`].
fn rewrite_message(m: &str, concat_id: &str, tx_id: &str, off: usize) -> String {
    let needle = format!(" of {concat_id}");
    let mut out = m.to_string();
    if let Some(at) = m.find(&needle)
        && let Some(op_at) = m[..at].rfind("op ")
        && let Ok(k) = m[op_at + 3..at].parse::<usize>()
    {
        out = format!(
            "{}op {} of {tx_id}{}",
            &m[..op_at],
            k.saturating_sub(off),
            &m[at + needle.len()..]
        );
    }
    strip_all(&out)
}

/// `v` with every id in `renames` renamed, as a whole string or as one `.`, `#` or `/`
/// separated segment of one, in values and keys: a state predicted under the client's ids read
/// under the server's.
pub(crate) fn rename(v: Value, renames: &BTreeMap<&str, &str>) -> Value {
    match v {
        Value::String(x) => Value::String(rename_str(&x, renames)),
        Value::Array(a) => Value::Array(a.into_iter().map(|x| rename(x, renames)).collect()),
        Value::Object(m) => Value::Object(
            m.into_iter()
                .map(|(k, x)| (rename_str(&k, renames), rename(x, renames)))
                .collect(),
        ),
        other => other,
    }
}

fn rename_str(x: &str, renames: &BTreeMap<&str, &str>) -> String {
    if let Some(to) = renames.get(x) {
        return (*to).to_string();
    }
    let mut out = String::with_capacity(x.len());
    let mut start = 0;
    for (i, ch) in x.char_indices() {
        if matches!(ch, '.' | '#' | '/') {
            let seg = &x[start..i];
            out.push_str(renames.get(seg).copied().unwrap_or(seg));
            out.push(ch);
            start = i + ch.len_utf8();
        }
    }
    let seg = &x[start..];
    out.push_str(renames.get(seg).copied().unwrap_or(seg));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        assert_eq!(ns(3, "$x"), "$q3_x");
        assert_eq!(strip("$q3_x"), "$x");
        assert_eq!(strip("$q3x"), "$q3x");
        assert_eq!(strip("$qa_x"), "$qa_x");
        assert!(owned_by("$q3_x", 3) && !owned_by("$q31_x", 3));
        assert_eq!(strip_all("op of $q12_kf0 and $q x"), "op of $kf0 and $q x");
    }

    /// Another tx's names in a form, in id slots and path segments, once each (#623).
    #[test]
    fn foreign_names() {
        let o: Op = serde_json::from_value(serde_json::json!({"op": "keyframe.set",
            "item": "$q0_c", "path": "effects.$q0_f.radius", "key": "$q0_kf0",
            "value": 1.0, "interp": {"type": "linear"}}))
        .unwrap();
        let mine: Op = serde_json::from_value(serde_json::json!({"op": "effect.add",
            "item": "$q0_c", "id": "$q2_g", "kind": "blur"}))
        .unwrap();
        let mut got = foreign(&[o.clone(), mine.clone(), o], 2);
        got.sort();
        let want = [(0, "$q0_c"), (0, "$q0_f"), (0, "$q0_kf0")].map(|(k, n)| (k, n.to_string()));
        assert_eq!(got, want);
        assert!(foreign(&[mine], 0).iter().all(|(k, _)| *k == 2));
    }

    /// A namespaced placeholder stays one segment of a parameter path (#572).
    #[test]
    fn prefix_holds_no_dot() {
        for ord in [0, 7, u64::MAX] {
            let prefix = ns(ord, "$");
            assert!(!prefix.contains('.'), "{prefix}");
            assert_eq!(prefix_len(&prefix), Some(prefix.len()));
        }
    }

    #[test]
    fn rename_by_segment() {
        let r: BTreeMap<&str, &str> = [("fx2", "fx2_t"), ("c4", "c4_t")].into();
        assert_eq!(
            rename_str("effects.fx2.radius#kf1", &r),
            "effects.fx2_t.radius#kf1"
        );
        assert_eq!(rename_str("c4", &r), "c4_t");
        assert_eq!(rename_str("c44", &r), "c44");
    }

    /// Only the concat's own op indexes are its tx's: the error's `details` and each object
    /// naming the concat, not a nested object of another kind (a record's op, a conflict's own
    /// details) nor another tx's (#586).
    #[test]
    fn localize_moves_only_the_concats_op_indexes() {
        let details = serde_json::json!({
            "opIndex": 5,
            "nested": {"opIndex": 4},
            "conflicts": [
                {"txId": "p1", "opIndex": 5, "details": {"sides": [{"opIndex": 2}]}},
                {"txId": "f1", "opIndex": 1},
            ],
        });
        let e = CoreError::new("CONFLICT", "op 5 of p1 conflicts").with_details(details);
        let got = localize(e, "p1", "p3", 3).details;
        let want = serde_json::json!({
            "opIndex": 2,
            "nested": {"opIndex": 4},
            "conflicts": [
                {"txId": "p3", "opIndex": 2, "details": {"sides": [{"opIndex": 2}]}},
                {"txId": "f1", "opIndex": 1},
            ],
        });
        assert_eq!(got, want);
    }

    #[test]
    fn messages_name_the_tx() {
        assert_eq!(
            rewrite_message("op 4 of p1 conflicts with $q2_c", "p1", "p3", 3),
            "op 1 of p3 conflicts with $c"
        );
    }
}
