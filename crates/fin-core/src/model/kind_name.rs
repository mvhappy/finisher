//! A kind name (arch D47, plugins spec §10.4): a built-in's bare name or a pack's
//! publisher-qualified one. A generator item's `generator` (schema 9, #314) and a transition's
//! kind (plan arch-vocabularies Task 5) are kind names.
//!
//! Readers decode a **wider** grammar than manifests mint, so a name a later release (or a
//! pack's manifest rule) allows is kept by an older reader instead of failing the record:
//!
//! - **Bare**: a kind segment, `[A-Za-z][A-Za-z0-9_-]{0,63}`. Which bare names exist is the
//!   field's own table (built-in transitions; no built-in generator yet).
//! - **Qualified**: `@<publisher>/<name>:<kind>`, the publisher `[a-z0-9][a-z0-9-]{0,38}`, the
//!   name `[a-z0-9][a-z0-9-]{0,63}` and `<kind>` a kind segment.
//!
//! [`kind_name_strict`] is the rule names are minted under: a bare `<kind>` of the effect and
//! artifact kinds' grammar ([`pack_kind_name_ok`]) and a plugin id of `fin-plugin-api`'s
//! ([`plugin_id_ok`]). 8H's manifest and pin validation uses it; nothing that decodes does.
//!
//! The wide grammar is checked when a value decodes, so a stored kind name is always well
//! formed. Whether a pack's kind may be used (its pin, 8H) is policy, the using op's.

use std::borrow::Cow;
use std::fmt;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::analysis::{pack_kind_name_ok, plugin_id_ok};

/// The longest kind name, in bytes: a qualified one at its longest (`@` 39 `/` 64 `:` 64).
pub const MAX_KIND_NAME_BYTES: usize = 1 + 39 + 1 + 64 + 1 + 64;

/// The two forms of a kind name, borrowed from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KindNameParts<'a> {
    /// A built-in's (`crossfade`).
    Bare(&'a str),
    /// A pack's: `plugin` its plugin id (`@acme/fx`), `kind` the name within it (`glow`).
    Qualified { plugin: &'a str, kind: &'a str },
}

/// The longest kind segment (a bare name, or the `<kind>` of a qualified one), in bytes.
const MAX_SEGMENT_BYTES: usize = 64;

/// A kind segment: `[A-Za-z][A-Za-z0-9_-]{0,63}`.
fn segment_ok(s: &str) -> bool {
    let mut b = s.bytes();
    s.len() <= MAX_SEGMENT_BYTES
        && b.next().is_some_and(|c| c.is_ascii_alphabetic())
        && b.all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

/// A lowercase plugin-id part, `[a-z0-9][a-z0-9-]{0,max-1}`.
fn id_part_ok(s: &str, max: usize) -> bool {
    let mut b = s.bytes();
    s.len() <= max
        && b.next()
            .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && b.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

/// The parts of `s` when it is a kind name (the wide grammar, module docs); the rule it
/// breaks otherwise.
pub fn parse_kind_name(s: &str) -> Result<KindNameParts<'_>, String> {
    if s.len() > MAX_KIND_NAME_BYTES {
        return Err(format!(
            "a kind name is at most {MAX_KIND_NAME_BYTES} bytes, not {}",
            s.len()
        ));
    }
    let Some(qualified) = s.strip_prefix('@') else {
        return if segment_ok(s) {
            Ok(KindNameParts::Bare(s))
        } else {
            Err(format!(
                "{s:?} is not a kind name ([A-Za-z][A-Za-z0-9_-]{{0,63}}, or \
                 @<publisher>/<name>:<kind>)"
            ))
        };
    };
    let Some((plugin, kind)) = s.split_once(':') else {
        return Err(format!(
            "{s:?}: a qualified kind is @<publisher>/<name>:<kind>"
        ));
    };
    let id_ok = qualified
        .split_once(':')
        .and_then(|(id, _)| id.split_once('/'))
        .is_some_and(|(publisher, name)| id_part_ok(publisher, 39) && id_part_ok(name, 64));
    if !id_ok {
        return Err(format!("{s:?}: {plugin:?} is not @<publisher>/<name>"));
    }
    if !segment_ok(kind) {
        return Err(format!("{s:?}: a kind is [A-Za-z][A-Za-z0-9_-]{{0,63}}"));
    }
    Ok(KindNameParts::Qualified { plugin, kind })
}

/// Whether `s` is a kind name (the wide grammar readers decode).
pub fn kind_name_ok(s: &str) -> bool {
    parse_kind_name(s).is_ok()
}

/// Whether `s` is a kind name in the strict form names are minted under: a bare
/// `[a-z][A-Za-z0-9]{0,63}` ([`pack_kind_name_ok`]), or a plugin id ([`plugin_id_ok`]) and a
/// bare `<kind>`. 8H's manifest and pin validation uses it; readers use [`parse_kind_name`].
pub fn kind_name_strict(s: &str) -> bool {
    match s.split_once(':') {
        None => pack_kind_name_ok(s),
        Some((plugin, kind)) => plugin_id_ok(plugin) && pack_kind_name_ok(kind),
    }
}

/// The pattern of a kind name (the wide grammar), anchored.
pub fn kind_name_pattern() -> String {
    "^([A-Za-z][A-Za-z0-9_-]{0,63}|@[a-z0-9][a-z0-9-]{0,38}/[a-z0-9][a-z0-9-]{0,63}:[A-Za-z][A-Za-z0-9_-]{0,63})$"
        .to_string()
}

/// A kind name (module docs), checked when made or decoded; on the wire its string.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct KindName(String);

impl KindName {
    /// `s` when it is a kind name; the rule it breaks otherwise.
    pub fn parse(s: &str) -> Result<KindName, String> {
        parse_kind_name(s)?;
        Ok(KindName(s.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Its parts.
    pub fn parts(&self) -> KindNameParts<'_> {
        parse_kind_name(&self.0).unwrap_or(KindNameParts::Bare(&self.0))
    }

    /// The plugin id of a qualified name; `None` for a bare one.
    pub fn plugin(&self) -> Option<&str> {
        match self.parts() {
            KindNameParts::Qualified { plugin, .. } => Some(plugin),
            KindNameParts::Bare(_) => None,
        }
    }
}

impl fmt::Display for KindName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl PartialEq<str> for KindName {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

impl PartialEq<&str> for KindName {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

impl Serialize for KindName {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for KindName {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = Cow::<str>::deserialize(d)?;
        KindName::parse(&s).map_err(serde::de::Error::custom)
    }
}

impl JsonSchema for KindName {
    fn schema_name() -> Cow<'static, str> {
        "KindName".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "pattern": kind_name_pattern(),
            "description": "A kind name: a built-in's bare name or a pack's `@<publisher>/<name>:<kind>`."
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bare_and_qualified_names_parse() {
        assert_eq!(parse_kind_name("noise"), Ok(KindNameParts::Bare("noise")));
        assert_eq!(
            parse_kind_name("@acme/fx:softGlow"),
            Ok(KindNameParts::Qualified {
                plugin: "@acme/fx",
                kind: "softGlow"
            })
        );
        let longest = format!("@{}/{}:{}", "p".repeat(39), "n".repeat(64), "k".repeat(64));
        assert_eq!(longest.len(), MAX_KIND_NAME_BYTES);
        assert!(kind_name_ok(&longest));
    }

    #[test]
    fn the_wide_grammar_decodes_and_round_trips() {
        for good in [
            "@acme/fx:Glow",
            "Glow",
            "glow_2",
            "@acme/con:x",
            "a-b",
            "@0/0:Z",
        ] {
            let k: KindName = serde_json::from_value(serde_json::json!(good))
                .unwrap_or_else(|e| panic!("{good:?}: {e}"));
            assert_eq!(serde_json::to_string(&k).unwrap(), format!("{good:?}"));
        }
    }

    #[test]
    fn names_outside_the_grammar_are_refused() {
        let long_segment = "g".repeat(65);
        let too_long = format!("@{}/{}:{}", "p".repeat(39), "n".repeat(64), "k".repeat(65));
        assert_eq!(too_long.len(), MAX_KIND_NAME_BYTES + 1);
        for bad in [
            "",
            "9x",
            "a.b",
            "a:b",
            "a/b",
            "a@b",
            "_a",
            "Glow!",
            "@a:b",
            "@acme/fx",
            "@acme/fx:",
            "@Acme/fx:glow",
            "@acme/fx:a.b",
            "@acme/fx:a:b",
            "@-x/fx:glow",
            "@acme/fx/y:glow",
            &long_segment,
            &too_long,
        ] {
            assert!(parse_kind_name(bad).is_err(), "{bad:?}");
            assert!(serde_json::from_value::<KindName>(serde_json::json!(bad)).is_err());
        }
    }

    #[test]
    fn the_strict_form_is_the_minting_rule() {
        assert!(kind_name_strict("noise"));
        assert!(kind_name_strict("@acme/fx:softGlow"));
        for wide in ["Glow", "glow_2", "@acme/con:x", "@acme/fx:Glow"] {
            assert!(kind_name_ok(wide), "{wide:?}");
            assert!(!kind_name_strict(wide), "{wide:?}");
        }
    }

    #[test]
    fn the_pattern_is_the_wide_grammar() {
        // The two alternatives `parse_kind_name` checks: a kind segment, or a plugin id's
        // lowercase parts and `:<kind segment>`.
        assert_eq!(
            kind_name_pattern(),
            "^([A-Za-z][A-Za-z0-9_-]{0,63}|@[a-z0-9][a-z0-9-]{0,38}/[a-z0-9][a-z0-9-]{0,63}:\
             [A-Za-z][A-Za-z0-9_-]{0,63})$"
        );
    }

    #[test]
    fn wire_form_is_the_string() {
        let k = KindName::parse("@acme/fx:glow").unwrap();
        assert_eq!(
            serde_json::to_value(&k).unwrap(),
            serde_json::json!("@acme/fx:glow")
        );
        assert_eq!(k.plugin(), Some("@acme/fx"));
        assert_eq!(KindName::parse("noise").unwrap().plugin(), None);
    }
}
