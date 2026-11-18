//! The vocabulary check: a JSON value against the JSON Schema schemars derives for a type of
//! this build (the deserialize contract), as far as decoding depends on it. Only what serde
//! enforces is checked: `type`, `enum`, `const`, `required`, `properties`,
//! `additionalProperties` (a schema: a map's values), `items`, `prefixItems`, `$ref`, `allOf`,
//! `anyOf` and `oneOf` (either branch, as serde picks by tag). Keys the schema does not name are
//! ignored, as serde ignores them. Formats, bounds and patterns are not checked: a value they
//! refuse still fails the decode afterwards, so a gap here is an error, never a wrong value.

use std::borrow::Cow;

use serde_json::{Map, Value, json};

use super::SetAside;

/// Deeper than any model schema; past it a value counts as matching and decoding decides.
const MAX_DEPTH: usize = 128;

pub(super) struct Vocab {
    root: Value,
}

impl Vocab {
    pub(super) fn new(root: Value) -> Vocab {
        Vocab { root }
    }

    pub(super) fn root(&self) -> &Value {
        &self.root
    }

    fn resolve(&self, r: &str) -> Option<&Value> {
        self.root.pointer(r.strip_prefix('#')?)
    }

    /// Whether `v` is inside schema `s`.
    pub(super) fn matches(&self, v: &Value, s: &Value, depth: usize) -> bool {
        let Value::Object(s) = s else {
            return s.as_bool() != Some(false);
        };
        if depth > MAX_DEPTH {
            return true;
        }
        let d = depth + 1;
        if let Some(t) = s
            .get("$ref")
            .and_then(Value::as_str)
            .and_then(|r| self.resolve(r))
            && !self.matches(v, t, d)
        {
            return false;
        }
        if let Some(t) = s.get("type")
            && !admits(t, v)
        {
            return false;
        }
        if let Some(Value::Array(e)) = s.get("enum")
            && !e.contains(v)
        {
            return false;
        }
        if s.get("const").is_some_and(|c| c != v) {
            return false;
        }
        if let Some(Value::Array(all)) = s.get("allOf")
            && !all.iter().all(|b| self.matches(v, b, d))
        {
            return false;
        }
        for k in ["anyOf", "oneOf"] {
            if let Some(Value::Array(bs)) = s.get(k)
                && !bs.iter().any(|b| self.matches(v, b, d))
            {
                return false;
            }
        }
        match v {
            Value::Object(o) => {
                if let Some(Value::Array(req)) = s.get("required")
                    && !req
                        .iter()
                        .all(|k| k.as_str().is_some_and(|k| o.contains_key(k)))
                {
                    return false;
                }
                o.iter().all(|(k, x)| match child(s, k) {
                    Some(c) => self.matches(x, c, d),
                    None => true,
                })
            }
            Value::Array(a) => {
                let prefix = match s.get("prefixItems") {
                    Some(Value::Array(p)) => p.as_slice(),
                    _ => &[],
                };
                a.iter().enumerate().all(|(i, x)| match prefix.get(i) {
                    Some(p) => self.matches(x, p, d),
                    None => s.get("items").is_none_or(|it| self.matches(x, it, d)),
                })
            }
            _ => true,
        }
    }

    /// The schemas that apply to `v`'s keys or elements under `s`, through `$ref` and
    /// `allOf`, and the one `anyOf`/`oneOf` branch `v` selects by its type and tags. False when
    /// no branch, or more than one, does: `v` cannot be looked into then.
    fn applicable<'a>(
        &'a self,
        v: &Value,
        s: &'a Value,
        depth: usize,
        acc: &mut Vec<&'a Value>,
    ) -> bool {
        let Value::Object(o) = s else { return true };
        if depth > MAX_DEPTH {
            return false;
        }
        acc.push(s);
        let d = depth + 1;
        if let Some(t) = o
            .get("$ref")
            .and_then(Value::as_str)
            .and_then(|r| self.resolve(r))
            && !self.applicable(v, t, d, acc)
        {
            return false;
        }
        if let Some(Value::Array(all)) = o.get("allOf") {
            for b in all {
                if !self.applicable(v, b, d, acc) {
                    return false;
                }
            }
        }
        for k in ["anyOf", "oneOf"] {
            if let Some(Value::Array(bs)) = o.get(k) {
                let mut picked = bs.iter().filter(|b| self.selects(v, b, d));
                match (picked.next(), picked.next()) {
                    (Some(b), None) => {
                        if !self.applicable(v, b, d, acc) {
                            return false;
                        }
                    }
                    _ => return false,
                }
            }
        }
        true
    }

    /// Whether branch `b` is the one for `v`: its type admits `v`, and every tag it fixes
    /// (a property with a `const`) has that value in `v`.
    fn selects(&self, v: &Value, b: &Value, depth: usize) -> bool {
        let Value::Object(o) = b else {
            return b.as_bool() != Some(false);
        };
        if depth > MAX_DEPTH {
            return false;
        }
        let d = depth + 1;
        if let Some(t) = o
            .get("$ref")
            .and_then(Value::as_str)
            .and_then(|r| self.resolve(r))
            && !self.selects(v, t, d)
        {
            return false;
        }
        if o.get("type").is_some_and(|t| !admits(t, v)) {
            return false;
        }
        if !v.is_object() && !v.is_array() {
            return self.matches(v, b, d);
        }
        if let Some(Value::Array(all)) = o.get("allOf")
            && !all.iter().all(|x| self.selects(v, x, d))
        {
            return false;
        }
        let Some(Value::Object(props)) = o.get("properties") else {
            return true;
        };
        props.iter().all(|(k, p)| match p.get("const") {
            Some(c) => v.get(k) == Some(c),
            None => true,
        })
    }

    /// Sets aside, from every list or map in `v`, each entry that does not match its schema
    /// even after its own lists and maps are pruned. `ptr` is `v`'s pointer in the value as
    /// sent: entries are named before any of their neighbours is removed.
    pub(super) fn prune(
        &self,
        v: &mut Value,
        s: &Value,
        ptr: &str,
        out: &mut Vec<SetAside>,
        depth: usize,
    ) {
        if depth > MAX_DEPTH || self.matches(v, s, depth) {
            return;
        }
        let mut schemas = Vec::new();
        if !self.applicable(v, s, depth, &mut schemas) {
            return;
        }
        let d = depth + 1;
        match v {
            Value::Array(a) => {
                // A tuple's positions mean something: it is not a list to remove from.
                if schemas.iter().any(|s| s.get("prefixItems").is_some()) {
                    return;
                }
                let Some(item) = combine(schemas.iter().filter_map(|s| s.get("items"))) else {
                    return;
                };
                let mut keep = Vec::with_capacity(a.len());
                for (i, x) in a.iter_mut().enumerate() {
                    let aside = self.entry(x, &item, &format!("{ptr}/{i}"), out, d);
                    keep.push(aside.is_none());
                    out.extend(aside);
                }
                let mut keep = keep.into_iter();
                a.retain(|_| keep.next().unwrap_or(true));
            }
            Value::Object(o) => {
                let mut keys: Vec<String> = o.keys().cloned().collect();
                keys.sort();
                let mut drop = Vec::new();
                for k in keys {
                    let at = format!("{ptr}/{}", escape(&k));
                    let Some(x) = o.get_mut(&k) else { continue };
                    let props = schemas.iter().filter_map(|s| s.get("properties")?.get(&k));
                    if let Some(p) = combine(props) {
                        // A field: pruned inside, never removed (it is not an entry).
                        self.prune(x, &p, &at, out, d);
                        continue;
                    }
                    let values = schemas
                        .iter()
                        .filter_map(|s| s.get("additionalProperties"))
                        .filter(|a| a.is_object());
                    if let Some(p) = combine(values) {
                        let aside = self.entry(x, &p, &at, out, d);
                        if aside.is_some() {
                            drop.push(k);
                        }
                        out.extend(aside);
                    }
                }
                for k in drop {
                    o.remove(&k);
                }
            }
            _ => {}
        }
    }

    /// A list or map entry: pruned inside, then set aside whole (its own set-asides dropped)
    /// if it still does not match.
    fn entry(
        &self,
        x: &mut Value,
        s: &Value,
        ptr: &str,
        out: &mut Vec<SetAside>,
        depth: usize,
    ) -> Option<SetAside> {
        if self.matches(x, s, depth) {
            return None;
        }
        let sent = x.clone();
        let before = out.len();
        self.prune(x, s, ptr, out, depth);
        if self.matches(x, s, depth) {
            return None;
        }
        out.truncate(before);
        Some(SetAside {
            pointer: ptr.to_string(),
            value: sent,
        })
    }

    /// The innermost value of `v` that does not match, with its pointer.
    pub(super) fn first_mismatch(
        &self,
        v: &Value,
        s: &Value,
        ptr: &str,
        depth: usize,
    ) -> Option<(String, Value)> {
        if self.matches(v, s, depth) {
            return None;
        }
        let mut schemas = Vec::new();
        if depth <= MAX_DEPTH && self.applicable(v, s, depth, &mut schemas) {
            let d = depth + 1;
            match v {
                Value::Object(o) => {
                    let mut keys: Vec<&String> = o.keys().collect();
                    keys.sort();
                    for k in keys {
                        let props = schemas.iter().filter_map(|s| s.get("properties")?.get(k));
                        let values = schemas
                            .iter()
                            .filter_map(|s| s.get("additionalProperties"))
                            .filter(|a| a.is_object());
                        let Some(c) = combine(props).or_else(|| combine(values)) else {
                            continue;
                        };
                        let at = format!("{ptr}/{}", escape(k));
                        if let Some(found) = self.first_mismatch(&o[k], &c, &at, d) {
                            return Some(found);
                        }
                    }
                }
                Value::Array(a) => {
                    let items = combine(schemas.iter().filter_map(|s| s.get("items")));
                    for (i, x) in a.iter().enumerate() {
                        let Some(c) = &items else { break };
                        if let Some(found) = self.first_mismatch(x, c, &format!("{ptr}/{i}"), d) {
                            return Some(found);
                        }
                    }
                }
                _ => {}
            }
        }
        Some((ptr.to_string(), v.clone()))
    }
}

/// The schema of key `k` of an object under `s`: its property, else `additionalProperties`
/// when that is a schema.
fn child<'a>(s: &'a Map<String, Value>, k: &str) -> Option<&'a Value> {
    if let Some(p) = s.get("properties").and_then(|p| p.get(k)) {
        return Some(p);
    }
    s.get("additionalProperties").filter(|a| a.is_object())
}

/// Several schemas that all apply, as one.
fn combine<'a>(mut it: impl Iterator<Item = &'a Value>) -> Option<Cow<'a, Value>> {
    let first = it.next()?;
    let rest: Vec<&Value> = it.collect();
    if rest.is_empty() {
        return Some(Cow::Borrowed(first));
    }
    let all: Vec<Value> = std::iter::once(first).chain(rest).cloned().collect();
    Some(Cow::Owned(json!({ "allOf": all })))
}

/// Whether JSON Schema `type` (a name or a list of names) admits `v`, as serde decodes it.
fn admits(t: &Value, v: &Value) -> bool {
    let one = |t: &str| match t {
        "null" => v.is_null(),
        "boolean" => v.is_boolean(),
        "object" => v.is_object(),
        "array" => v.is_array(),
        "string" => v.is_string(),
        "number" => v.is_number(),
        "integer" => v.is_i64() || v.is_u64(),
        _ => true,
    };
    match t {
        Value::String(t) => one(t),
        Value::Array(ts) => ts.iter().any(|t| t.as_str().is_none_or(one)),
        _ => true,
    }
}

/// A key as a JSON pointer token (RFC 6901).
fn escape(k: &str) -> String {
    k.replace('~', "~0").replace('/', "~1")
}
