//! Duplicate object keys (plan 8H Task 27): JSON leaves them undefined and readers disagree (serde
//! keeps the last, others the first), so a manifest could show one reader a permissive licence
//! and another a copyleft one. A key twice in any object of the manifest is refused as
//! `PLUGIN_MANIFEST_INVALID {path, reason: duplicateKey}`, `path` the second key's pointer,
//! except inside the opaque payloads [`DUPLICATE_KEY_OPAQUE`] lists: there a v1 manifest keeps
//! the meaning it always had (the last value wins), so a params schema with `type` twice still
//! validates. Every typed field is guarded, so no field a later check reads can slip past.

use std::collections::BTreeSet;
use std::fmt;

use serde::de::{DeserializeSeed, Deserializer, Error, MapAccess, SeqAccess, Visitor};

/// The pointer of the first key repeated in an object of `text` outside an opaque payload, if
/// any (`None` too when the text is not JSON: the parse reports that).
pub(super) fn first_duplicate(text: &str) -> Option<String> {
    let mut de = serde_json::Deserializer::from_str(text);
    let mut found = None;
    let _ = Walk(String::new(), &mut found).deserialize(&mut de);
    found
}

/// The opaque payloads, as JSON pointers (`*` is any one segment): the value at each, and every
/// object under it, keeps the legacy last-value meaning. Each is a schema or a free value that no
/// trust or permission decision reads key by key; the key holding it is still guarded in its
/// parent, and everything not listed is guarded (review of 196194109: a menu's `action`, a
/// tool's `keybinding` and a button's `url` deep in a declarative tree are all read by checks).
/// - schemas: a command's and a file command's `args`, an analyzer's `params` and
///   `artifactSchema`, a slot's `schema`, the `state` of a status item, a pane and a card (by
///   name, so another or a later surface stays guarded);
/// - free values: an analyzer's `defaults`, a setting's `default`.
///
/// A profile's or suggestion's `values` are not opaque: a structured value there is read by
/// name (`defaults.provider.<capability>`'s `provider` and `model`).
pub const DUPLICATE_KEY_OPAQUE: &[&str] = &[
    "/contributes/commands/*/args",
    "/contributes/fileCommands/*/args",
    "/contributes/analyzers/*/params",
    "/contributes/analyzers/*/artifactSchema",
    "/contributes/analyzers/*/defaults",
    "/contributes/slots/*/schema",
    "/contributes/settings/*/default",
    "/contributes/ui/surfaces/statusItems/*/state",
    "/contributes/ui/surfaces/panes/*/state",
    "/contributes/ui/surfaces/cards/*/state",
];

/// Whether `at`'s segments start with `pattern`'s (`*` matching any one).
fn under(pattern: &str, at: &str) -> bool {
    let p: Vec<&str> = pattern.split('/').skip(1).collect();
    let a: Vec<&str> = at.split('/').skip(1).collect();
    a.len() >= p.len() && p.iter().zip(&a).all(|(p, a)| *p == "*" || p == a)
}

/// Whether the object at `at` is, or is inside, an opaque payload.
fn opaque(at: &str) -> bool {
    DUPLICATE_KEY_OPAQUE.iter().any(|p| under(p, at))
}

fn escape(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

/// The pointer of the value being read, and where the first duplicate's pointer goes (kept
/// whole, whatever the key spells, rather than parsed back out of the error text).
struct Walk<'a>(String, &'a mut Option<String>);

impl<'de> DeserializeSeed<'de> for Walk<'_> {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Walk<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("JSON")
    }

    fn visit_bool<E: Error>(self, _: bool) -> Result<(), E> {
        Ok(())
    }
    fn visit_i64<E: Error>(self, _: i64) -> Result<(), E> {
        Ok(())
    }
    fn visit_u64<E: Error>(self, _: u64) -> Result<(), E> {
        Ok(())
    }
    fn visit_f64<E: Error>(self, _: f64) -> Result<(), E> {
        Ok(())
    }
    fn visit_str<E: Error>(self, _: &str) -> Result<(), E> {
        Ok(())
    }
    fn visit_unit<E: Error>(self) -> Result<(), E> {
        Ok(())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<(), A::Error> {
        let mut i = 0usize;
        while a
            .next_element_seed(Walk(format!("{}/{i}", self.0), &mut *self.1))?
            .is_some()
        {
            i += 1;
        }
        Ok(())
    }

    fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<(), A::Error> {
        let mut seen = BTreeSet::new();
        while let Some(key) = a.next_key::<String>()? {
            let at = format!("{}/{}", self.0, escape(&key));
            if !seen.insert(key) && !opaque(&self.0) {
                *self.1 = Some(at);
                return Err(A::Error::custom("duplicate key"));
            }
            a.next_value_seed(Walk(at, &mut *self.1))?;
        }
        Ok(())
    }
}
