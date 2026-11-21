//! Device-tagged ids (spec 4 §4.9.1) for tests that name minted ids: every id the store mints
//! is `<prefix><n>_<tag>`, the tag random per (project, server). A test learns the tag from the
//! first id an output gives it and spells the rest with it.
#![allow(dead_code)]

use serde_json::Value;

/// The device tag of a minted id (`a1_7kq3` → `7kq3`). Panics on a bare id.
pub fn tag_of(id: &Value) -> String {
    let id = id.as_str().unwrap_or_else(|| panic!("not an id: {id}"));
    let (_, tag) = id
        .rsplit_once('_')
        .unwrap_or_else(|| panic!("{id} carries no device tag"));
    assert_eq!(tag.len(), 4, "{id}");
    tag.to_string()
}

/// A project's device tag, read from a document that names minted ids.
#[derive(Clone, Debug)]
pub struct Tag(pub String);

impl Tag {
    pub fn of(id: &Value) -> Tag {
        Tag(tag_of(id))
    }

    /// `base` (`c1`, `try-1`) under this tag: `c1_7kq3`.
    pub fn id(&self, base: &str) -> String {
        format!("{base}_{}", self.0)
    }

    /// `value` with every whole-word occurrence of each of `bases` tagged, in every string and
    /// object key. A word is a run of `[A-Za-z0-9_-]`, so `a1` in `a1_7kq3` or `ta1` is left.
    pub fn json(&self, value: Value, bases: &[&str]) -> Value {
        match value {
            Value::String(s) => Value::String(self.text(&s, bases)),
            Value::Array(items) => {
                Value::Array(items.into_iter().map(|v| self.json(v, bases)).collect())
            }
            Value::Object(map) => Value::Object(
                map.into_iter()
                    .map(|(k, v)| (self.text(&k, bases), self.json(v, bases)))
                    .collect(),
            ),
            other => other,
        }
    }

    /// `text` with every whole-word occurrence of each of `bases` tagged (see [`Tag::json`]).
    pub fn text(&self, text: &str, bases: &[&str]) -> String {
        let word = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(start) = rest.find(word) {
            out.push_str(&rest[..start]);
            let tail = &rest[start..];
            let end = tail.find(|c: char| !word(c)).unwrap_or(tail.len());
            let w = &tail[..end];
            if bases.contains(&w) {
                out.push_str(&self.id(w));
            } else {
                out.push_str(w);
            }
            rest = &tail[end..];
        }
        out.push_str(rest);
        out
    }
}
