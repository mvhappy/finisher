//! `ArtifactRef` (`ar:<kind>:<hex16>`) and `ArtifactKind` (plan 8C Decision 1).

use std::borrow::Cow;
use std::fmt;
use std::str::FromStr;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::json;

use crate::error::CoreError;

/// What an artifact is. A closed enum: `transcript` is made in 8C; the others are reserved by
/// name for 8D–8F (they parse, and the host refuses them `ANALYZER_NOT_FOUND` until their batch).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum ArtifactKind {
    Transcript,
    Scenes,
    Loudness,
    AudioClasses,
    Beats,
    Tracks,
    CropPath,
}

impl ArtifactKind {
    /// Every kind, in declaration order.
    pub const ALL: [ArtifactKind; 7] = [
        ArtifactKind::Transcript,
        ArtifactKind::Scenes,
        ArtifactKind::Loudness,
        ArtifactKind::AudioClasses,
        ArtifactKind::Beats,
        ArtifactKind::Tracks,
        ArtifactKind::CropPath,
    ];

    /// The wire name (`transcript`, `audioClasses`, …).
    pub fn as_str(self) -> &'static str {
        match self {
            ArtifactKind::Transcript => "transcript",
            ArtifactKind::Scenes => "scenes",
            ArtifactKind::Loudness => "loudness",
            ArtifactKind::AudioClasses => "audioClasses",
            ArtifactKind::Beats => "beats",
            ArtifactKind::Tracks => "tracks",
            ArtifactKind::CropPath => "cropPath",
        }
    }

    /// The kind of a wire name, exactly (case-sensitive).
    pub fn from_name(s: &str) -> Option<ArtifactKind> {
        ArtifactKind::ALL.into_iter().find(|k| k.as_str() == s)
    }

    /// Named but not produced yet (every kind but `transcript` in 8C).
    pub fn is_reserved(self) -> bool {
        self != ArtifactKind::Transcript
    }
}

impl fmt::Display for ArtifactKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// An artifact's id: its kind and the first 16 lower-case hex digits of its recipe's BLAKE3
/// ([`super::Recipe::artifact_ref`]). Written `ar:<kind>:<hex16>`; serialised as that string.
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
    pub fn new(kind: ArtifactKind, hex16: impl Into<String>) -> Result<ArtifactRef, CoreError> {
        let hex16 = hex16.into();
        if !is_hex16(&hex16) {
            return Err(invalid(&format!("ar:{kind}:{hex16}"), "grammar"));
        }
        Ok(ArtifactRef { kind, hex16 })
    }

    /// Parses `ar:<kind>:<hex16>` exactly: `INVALID_REQUEST {artifact, reason: grammar|kind}`.
    pub fn parse(s: &str) -> Result<ArtifactRef, CoreError> {
        let mut parts = s.split(':');
        let (Some("ar"), Some(kind), Some(hex), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(invalid(s, "grammar"));
        };
        if !is_hex16(hex) {
            return Err(invalid(s, "grammar"));
        }
        let kind = ArtifactKind::from_name(kind).ok_or_else(|| invalid(s, "kind"))?;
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
            "pattern": "^ar:(transcript|scenes|loudness|audioClasses|beats|tracks|cropPath):[0-9a-f]{16}$",
            "description": "An analysis artifact: `ar:<kind>:<hex16>`, the hex being the first 16 lower-case hex digits of BLAKE3 over the recipe's canonical JSON."
        })
    }
}
