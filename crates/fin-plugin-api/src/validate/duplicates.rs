//! Duplicate object keys (plan 8H Task 27): JSON leaves them undefined and readers disagree (serde
//! keeps the last, others the first), so a manifest could show one reader a permissive licence
//! and another a copyleft one. A key twice in an object a trust decision reads is refused as
//! `PLUGIN_MANIFEST_INVALID {path, reason: duplicateKey}`, `path` the second key's pointer: the
//! objects [`DUPLICATE_KEY_GUARDED`] lists, and a listed key repeated in its parent. Everywhere else a v1 manifest keeps the meaning it
//! always had (the last value wins), so no manifest accepted before this rule is refused for
//! a duplicate outside a trust key (a params schema with `type` twice still validates).

use std::collections::BTreeSet;
use std::fmt;

use serde::de::{DeserializeSeed, Deserializer, Error, MapAccess, SeqAccess, Visitor};

/// The pointer of the first key repeated in an object of `text`, if any (`None` too when the
/// text is not JSON: the parse reports that).
pub(super) fn first_duplicate(text: &str) -> Option<String> {
    let mut de = serde_json::Deserializer::from_str(text);
    match Walk(String::new()).deserialize(&mut de) {
        Err(e) => e
            .to_string()
            .strip_prefix(MARK)
            .map(|rest| rest.split(" at line ").next().unwrap_or(rest).to_string()),
        Ok(()) => None,
    }
}

const MARK: &str = "duplicate key at ";

/// Where keys may not repeat, as JSON pointers (`*` is any one segment): a `Tree` covers the
/// object at its pointer and every object under it; an `Object` covers that object's own keys
/// only, so the opaque payloads under it (a command's `args`, a slot's `schema`, an analyzer's
/// `params`, a setting's `default`) keep the legacy meaning (the last value wins). Each entry is
/// something a trust or permission decision reads (plan 8H Task 27 and its review):
/// - the manifest itself (`license`, `id`, `kind`, …), `permissions`, `models` (licences,
///   digests), `runtime` (what runs), `requires`, `publisher`;
/// - `contributes` and `contributes.ui` (which kinds and surfaces are there at all);
/// - hooks, whole: the event gated, the handler, the timeout and `onTimeout` (block or allow);
/// - a command's own keys (`writes` is `project:write` for the invoker, `timeoutS`) and its
///   aliases (a live alias lifts an allow rule) and audience; a file command's own keys
///   (`direction` decides its permissions);
/// - an analyzer's own keys (`models`), `resources`, `inputs`, `stage`, `appliesTo`;
/// - a slot's own keys (`on`, `maxBytes`); a setting's own keys (`agentVisible`, `scope`);
/// - a keybinding's or keymap binding's keys (chord, reserved chords, command), a keymap's own
///   keys, a panel's own keys (`uses`: its bridge methods, `commands`);
/// - all of `contributes.codecBackends` (new with Task 27, so no compatibility cost).
pub const DUPLICATE_KEY_GUARDED: &[Guard] = &[
    Guard::Object(""),
    Guard::Tree("/permissions"),
    Guard::Tree("/models"),
    Guard::Tree("/runtime"),
    Guard::Tree("/requires"),
    Guard::Tree("/publisher"),
    Guard::Object("/contributes"),
    Guard::Object("/contributes/ui"),
    Guard::Tree("/contributes/hooks"),
    Guard::Object("/contributes/commands/*"),
    Guard::Tree("/contributes/commands/*/aliases"),
    Guard::Tree("/contributes/commands/*/audience"),
    Guard::Object("/contributes/fileCommands/*"),
    Guard::Object("/contributes/analyzers/*"),
    Guard::Tree("/contributes/analyzers/*/resources"),
    Guard::Tree("/contributes/analyzers/*/inputs"),
    Guard::Tree("/contributes/analyzers/*/stage"),
    Guard::Tree("/contributes/analyzers/*/appliesTo"),
    Guard::Object("/contributes/slots/*"),
    Guard::Object("/contributes/settings/*"),
    Guard::Object("/contributes/ui/keybindings/*"),
    Guard::Object("/contributes/ui/keymaps/*"),
    Guard::Object("/contributes/ui/keymaps/*/bindings/*"),
    Guard::Object("/contributes/ui/panels/*"),
    Guard::Tree("/contributes/codecBackends"),
];

/// One entry of [`DUPLICATE_KEY_GUARDED`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Guard {
    /// The object at the pointer and every object under it.
    Tree(&'static str),
    /// The object at the pointer only.
    Object(&'static str),
}

/// Whether `at`'s segments start with `pattern`'s (`*` matching any one), and how many of
/// `at`'s segments are left over.
fn rest_after(pattern: &str, at: &str) -> Option<usize> {
    let p: Vec<&str> = pattern.split('/').skip(1).collect();
    let a: Vec<&str> = at.split('/').skip(1).collect();
    if a.len() < p.len() || !p.iter().zip(&a).all(|(p, a)| *p == "*" || p == a) {
        return None;
    }
    Some(a.len() - p.len())
}

/// Whether the object at `at` is one [`DUPLICATE_KEY_GUARDED`] covers.
fn guarded(at: &str) -> bool {
    DUPLICATE_KEY_GUARDED.iter().any(|g| match g {
        Guard::Tree(p) => rest_after(p, at).is_some(),
        Guard::Object(p) => rest_after(p, at) == Some(0),
    })
}

fn escape(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

struct Walk(String);

impl<'de> DeserializeSeed<'de> for Walk {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Walk {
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
            .next_element_seed(Walk(format!("{}/{i}", self.0)))?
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
            if !seen.insert(key) && (guarded(&self.0) || guarded(&at)) {
                return Err(A::Error::custom(format!("{MARK}{at}")));
            }
            a.next_value_seed(Walk(at))?;
        }
        Ok(())
    }
}
