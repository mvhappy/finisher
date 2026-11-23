//! `ArtifactRef` (`ar:<kind>:<hex16>`; plan 8C Decision 1, #313 Decision 2).

use std::borrow::Cow;
use std::fmt;
use std::str::FromStr;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::json;

use super::kind::{ArtifactKind, kind_pattern};
use crate::error::CoreError;

/// An artifact's id: its kind and the first 16 lower-case hex digits of its recipe's BLAKE3
/// ([`super::Recipe::artifact_ref`]). Written `ar:<kind>:<hex16>`; serialised as that string.
/// A pack kind's ref is `ar:@acme/vision:faces:<hex16>`: parsed from both ends, so a built-in
/// kind's ref is byte-identical to the closed enum's. The longest is 190 bytes.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ArtifactRef {
    pub kind: ArtifactKind,
    pub hex16: String,
}

fn invalid(s: &str, reason: &str) -> CoreError {
    CoreError::new(
        "INVALID_REQUEST",
        format!("{s:?} is not an artifact ref (ar:<kind>:<16 lower-case hex digits>)"),
    )
    .with_details(json!({"artifact": s, "reason": reason}))
}

fn is_hex16(h: &str) -> bool {
    h.len() == 16
        && h.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl ArtifactRef {
    /// A ref from its parts; refuses anything but 16 lower-case hex digits.
    pub fn new(
        kind: impl Into<ArtifactKind>,
        hex16: impl Into<String>,
    ) -> Result<ArtifactRef, CoreError> {
        let kind = kind.into();
        let hex16 = hex16.into();
        if !is_hex16(&hex16) {
            return Err(invalid(&format!("ar:{kind}:{hex16}"), "grammar"));
        }
        Ok(ArtifactRef { kind, hex16 })
    }

    /// Parses `ar:<kind>:<hex16>` exactly: the prefix `ar:`, the hex after the last `:`, the
    /// kind between ([`ArtifactKind::parse`]). `INVALID_REQUEST {artifact, reason: grammar|kind}`.
    pub fn parse(s: &str) -> Result<ArtifactRef, CoreError> {
        let Some((kind, hex)) = s.strip_prefix("ar:").and_then(|r| r.rsplit_once(':')) else {
            return Err(invalid(s, "grammar"));
        };
        if !is_hex16(hex) {
            return Err(invalid(s, "grammar"));
        }
        let kind = ArtifactKind::parse(kind).map_err(|_| invalid(s, "kind"))?;
        Ok(ArtifactRef {
            kind,
            hex16: hex.to_string(),
        })
    }
}

impl fmt::Display for ArtifactRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ar:{}:{}", self.kind, self.hex16)
    }
}

impl FromStr for ArtifactRef {
    type Err = CoreError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        ArtifactRef::parse(s)
    }
}

impl Serialize for ArtifactRef {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for ArtifactRef {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = Cow::<str>::deserialize(d)?;
        ArtifactRef::parse(&s).map_err(|e| serde::de::Error::custom(e.message))
    }
}

impl JsonSchema for ArtifactRef {
    fn schema_name() -> Cow<'static, str> {
        "ArtifactRef".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "pattern": format!("^ar:({}):[0-9a-f]{{16}}$", kind_pattern()),
            "description": "An analysis artifact: `ar:<kind>:<hex16>`, the hex being the first 16 lower-case hex digits of BLAKE3 over the recipe's canonical JSON."
        })
    }
}
