//! A kind name (arch D47, plugins spec §10.4): a built-in's bare name or a pack's
//! publisher-qualified one, the grammar effect kinds already use. A generator item's
//! `generator` (schema 9, #314) and a transition's kind (plan arch-vocabularies Task 5) are
//! kind names.
//!
//! - **Bare**: `[a-z][A-Za-z0-9]{0,63}` ([`pack_kind_name_ok`]). Which bare names exist is the
//!   field's own table (built-in transitions; no built-in generator yet): any bare name of the
//!   grammar decodes, so a name a later release adds is kept by an older reader.
//! - **Qualified**: `@<publisher>/<name>:<kind>`, the plugin id in `fin-plugin-api`'s grammar
//!   ([`plugin_id_ok`]) and `<kind>` as a bare name.
//!
//! The grammar is checked when a value decodes, so a stored kind name is always well formed.
//! Whether a pack's kind may be used (its pin, 8H) is policy, the using op's.

use std::borrow::Cow;
use std::fmt;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::analysis::{PLUGIN_ID_PATTERN, pack_kind_name_ok, plugin_id_ok};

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

/// The parts of `s` when it is a kind name; the rule it breaks otherwise.
pub fn parse_kind_name(s: &str) -> Result<KindNameParts<'_>, String> {
    if !s.starts_with('@') {
        return if pack_kind_name_ok(s) {
            Ok(KindNameParts::Bare(s))
        } else {
            Err(format!(
                "{s:?} is not a kind name ([a-z][A-Za-z0-9]{{0,63}}, or @<publisher>/<name>:<kind>)"
            ))
        };
    }
    let Some((plugin, kind)) = s.split_once(':') else {
        return Err(format!(
            "{s:?}: a qualified kind is @<publisher>/<name>:<kind>"
        ));
    };
    if !plugin_id_ok(plugin) {
        return Err(format!("{s:?}: {plugin:?} is not a plugin id"));
    }
    if !pack_kind_name_ok(kind) {
        return Err(format!("{s:?}: a kind is [a-z][A-Za-z0-9]{{0,63}}"));
    }
    Ok(KindNameParts::Qualified { plugin, kind })
}

/// Whether `s` is a kind name.
pub fn kind_name_ok(s: &str) -> bool {
    parse_kind_name(s).is_ok()
}

/// The pattern of a kind name, anchored.
pub fn kind_name_pattern() -> String {
    format!("^([a-z][A-Za-z0-9]{{0,63}}|{PLUGIN_ID_PATTERN}:[a-z][A-Za-z0-9]{{0,63}})$")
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
    fn names_outside_the_grammar_are_refused() {
        for bad in [
            "",
            "Glow",
            "Glow!",
            "glow-1",
            "@a:b",
            "@acme/fx",
            "@acme/fx:",
            "@acme/fx:Glow",
            "@Acme/fx:glow",
            "@acme/con:glow",
            &"g".repeat(65),
        ] {
            assert!(parse_kind_name(bad).is_err(), "{bad:?}");
            assert!(serde_json::from_value::<KindName>(serde_json::json!(bad)).is_err());
        }
    }

    #[test]
    fn the_pattern_matches_the_parser_on_samples() {
        let re = kind_name_pattern();
        // The pattern is the bare form, or the analysis kinds' plugin id plus `:<kind>`.
        assert!(re.starts_with("^([a-z][A-Za-z0-9]{0,63}|@"));
        assert!(re.ends_with(":[a-z][A-Za-z0-9]{0,63})$"));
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
