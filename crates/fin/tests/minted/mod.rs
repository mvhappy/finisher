//! Device-tagged ids in CLI tests (spec 4 §4.9.1). Every id the store mints carries the
//! minting device's tag (`a1_7kq3`, `br1_7kq3`); only the genesis ids (`t1`, `t2`, `tl1`)
//! are bare. The tag is per (project, server), so a test reads it once from an id the
//! server answered and spells the rest with it.

#![allow(dead_code)]

use serde_json::Value;

/// A project's device tag, read from an id the server minted.
#[derive(Clone, Debug)]
pub struct Tag(pub String);

impl Tag {
    /// The tag of a minted id (`a1_7kq3` → `7kq3`). Panics on a bare id.
    pub fn of(id: &str) -> Tag {
        let (_, tag) = id
            .rsplit_once('_')
            .unwrap_or_else(|| panic!("{id:?} carries no device tag"));
        assert_eq!(tag.len(), 4, "{id:?}");
        Tag(tag.to_string())
    }

    /// The tag of the first `<prefix><digits>_<tag>` id anywhere in `v` (an answer's
    /// bindings, a view, a create's document). Panics when there is none.
    pub fn find(v: &Value, prefix: &str) -> Tag {
        first(v, prefix)
            .map(|id| Tag::of(&id))
            .unwrap_or_else(|| panic!("no tagged {prefix}<n> id in {v}"))
    }

    /// `base` in this namespace (`c1` → `c1_7kq3`, `try-1` → `try-1_7kq3`).
    pub fn id(&self, base: &str) -> String {
        format!("{base}_{}", self.0)
    }

    /// `bases` in this namespace.
    pub fn ids(&self, bases: &[&str]) -> Vec<String> {
        bases.iter().map(|b| self.id(b)).collect()
    }
}

/// The first minted id of kind `prefix` in `v`, depth first.
pub fn first(v: &Value, prefix: &str) -> Option<String> {
    match v {
        Value::String(s) if is_minted(s, prefix) => Some(s.clone()),
        Value::Array(a) => a.iter().find_map(|x| first(x, prefix)),
        Value::Object(o) => o.values().find_map(|x| first(x, prefix)),
        _ => None,
    }
}

/// `<prefix><digits>_<tag>`, the tag four lowercase Crockford base-32 characters.
pub fn is_minted(s: &str, prefix: &str) -> bool {
    let Some(rest) = s.strip_prefix(prefix) else {
        return false;
    };
    let Some((n, tag)) = rest.split_once('_') else {
        return false;
    };
    !n.is_empty()
        && n.bytes().all(|b| b.is_ascii_digit())
        && tag.len() == 4
        && tag
            .bytes()
            .all(|b| b.is_ascii_digit() || (b.is_ascii_lowercase() && !b"ilou".contains(&b)))
}
