//! A transition's kind (arch D47, #314; plan arch-vocabularies Task 5): a [`KindName`] (the
//! wider grammar readers decode, as for generator items; manifests mint the strict form), in
//! one of three readings.
//!
//! - **Built-in**: `crossfade` or `dissolve`, the closed [`TransitionKind`] this build draws.
//! - **Pack**: a qualified `@publisher/name:kind`, drawn through the stage ABI once 8H pins its
//!   pack (plugins spec §10.4).
//! - **Other**: any other bare name of the grammar: a built-in a later release adds. It is kept,
//!   so an older reader never drops the transition (or the track a restore embeds it in).
//!
//! On the wire the kind is its string, so every transition written before schema 9 keeps its
//! bytes. Parameters are policy-only until 8H pins the pack whose `ParamSpec`s validate them:
//! structurally a transition holds at most [`MAX_TRANSITION_PARAMS_STRUCTURAL`] with names of
//! 1 to 64 bytes without `.`, `#` or control characters and finite floats (`transition.set` and the
//! track check, every mode); a client's `transition.set` takes none on a built-in and at most
//! [`MAX_TRANSITION_PARAMS`], and is refused `INVALID_OP {reason: "notYet"}` for any kind but
//! a built-in. A built-in with parameters (a later release's, or an internal apply's) draws
//! as the built-in and ignores them.

use std::borrow::Cow;
use std::fmt;
use std::str::FromStr;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::model::kind_name::{KindName, KindNameParts, kind_name_pattern};
use crate::model::timeline::TransitionKind;

/// The most parameters a client's `transition.set` gives a transition (policy, until 8H).
pub const MAX_TRANSITION_PARAMS: usize = 64;
/// The most parameters a transition holds in any mode (structural): the one cap of every
/// kind-named entity's params (`ops::util::kind_params`).
pub const MAX_TRANSITION_PARAMS_STRUCTURAL: usize = crate::ops::util::kind_params::MAX_KIND_PARAMS;

/// A transition's kind (module docs); on the wire its string.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum TransitionKindName {
    /// A kind this build draws.
    Builtin(TransitionKind),
    /// A pack's qualified kind.
    Pack(KindName),
    /// A bare kind this build does not know.
    Other(KindName),
}

impl TransitionKindName {
    /// `s` when it is a kind name, read as a built-in, a pack kind or another bare name; the
    /// rule it breaks otherwise.
    pub fn parse(s: &str) -> Result<TransitionKindName, String> {
        let name = KindName::parse(s)?;
        Ok(match name.parts() {
            KindNameParts::Qualified { .. } => TransitionKindName::Pack(name),
            KindNameParts::Bare("crossfade") => {
                TransitionKindName::Builtin(TransitionKind::Crossfade)
            }
            KindNameParts::Bare("dissolve") => {
                TransitionKindName::Builtin(TransitionKind::Dissolve)
            }
            KindNameParts::Bare(_) => TransitionKindName::Other(name),
        })
    }

    pub fn as_str(&self) -> &str {
        match self {
            TransitionKindName::Builtin(k) => k.name(),
            TransitionKindName::Pack(n) | TransitionKindName::Other(n) => n.as_str(),
        }
    }

    /// The built-in it names; `None` for a pack kind or another bare name.
    pub fn builtin(&self) -> Option<TransitionKind> {
        match self {
            TransitionKindName::Builtin(k) => Some(*k),
            _ => None,
        }
    }
}

impl TransitionKind {
    /// Its wire name.
    pub fn name(self) -> &'static str {
        match self {
            TransitionKind::Crossfade => "crossfade",
            TransitionKind::Dissolve => "dissolve",
        }
    }
}

impl From<TransitionKind> for TransitionKindName {
    fn from(k: TransitionKind) -> Self {
        TransitionKindName::Builtin(k)
    }
}

impl PartialEq<TransitionKind> for TransitionKindName {
    fn eq(&self, other: &TransitionKind) -> bool {
        self.builtin() == Some(*other)
    }
}

impl FromStr for TransitionKindName {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        TransitionKindName::parse(s)
    }
}

impl fmt::Display for TransitionKindName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for TransitionKindName {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for TransitionKindName {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = Cow::<str>::deserialize(d)?;
        TransitionKindName::parse(&s).map_err(serde::de::Error::custom)
    }
}

impl JsonSchema for TransitionKindName {
    fn schema_name() -> Cow<'static, str> {
        "TransitionKindName".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "pattern": kind_name_pattern(),
            "description": "A transition's kind: a built-in (`crossfade`, `dissolve`) or a pack's \
                            `@<publisher>/<name>:<kind>`; any other bare name is a later \
                            release's built-in, kept."
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_three_readings() {
        assert_eq!(
            TransitionKindName::parse("dissolve"),
            Ok(TransitionKind::Dissolve.into())
        );
        assert_eq!(
            TransitionKindName::parse("crossfade").unwrap(),
            TransitionKind::Crossfade
        );
        assert!(matches!(
            TransitionKindName::parse("@acme/fx:wipe"),
            Ok(TransitionKindName::Pack(_))
        ));
        assert!(matches!(
            TransitionKindName::parse("swirl"),
            Ok(TransitionKindName::Other(_))
        ));
        // The wide grammar keeps any well-formed bare name as another kind.
        assert!(matches!(
            TransitionKindName::parse("Dissolve"),
            Ok(TransitionKindName::Other(_))
        ));
        for bad in ["9x", "@a:b", "wipe!", "", "a.b"] {
            assert!(TransitionKindName::parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn the_wire_form_is_the_string() {
        for s in ["crossfade", "dissolve", "@acme/fx:wipe", "swirl"] {
            let k: TransitionKindName = serde_json::from_value(serde_json::json!(s)).unwrap();
            assert_eq!(serde_json::to_value(&k).unwrap(), serde_json::json!(s));
            assert_eq!(k.to_string(), s);
        }
        // The built-ins' names are the closed enum's serde names.
        for k in [TransitionKind::Crossfade, TransitionKind::Dissolve] {
            assert_eq!(
                serde_json::to_value(k).unwrap(),
                serde_json::json!(k.name())
            );
        }
    }
}
