//! `ArtifactKind`: a built-in kind's bare name or a pack's publisher-qualified one (arch D47,
//! #313 Decisions 1 and 3).
//!
//! Built-in kinds stay bare and reserved (`transcript` … `cropPath`): a closed enum,
//! [`BuiltinArtifactKind`]. A pack's kind is `@<publisher>/<name>:<kind>`, the plugin id in
//! `fin-plugin-api`'s grammar ([`plugin_id_ok`], held equal to `PluginId::parse` by a test
//! there, since fin-core does not depend on it) and `<kind>` `[a-z][A-Za-z0-9]{0,63}`. Which
//! plugin may produce or read which kind, and the device-name and case rules on `<kind>`, are
//! manifest validation's (`fin-plugin-api`).
//!
//! A pack kind's cache directory is `@<publisher>/<name>/<kind dir>/`
//! ([`ArtifactKind::dir_segments`]), `<kind dir>` being `<kind>` with each ASCII uppercase `X`
//! written `_x` (#460; [`encode_pack_kind_dir`]): `<kind>` carries case and two spellings
//! (`faces`, `fAces`) are two kinds, but a case-insensitive file system would make them one
//! directory. `_` is outside the kind grammar, so the map is one-to-one and every directory name
//! is lowercase (at most 127 bytes); a lowercase kind is its own directory name.
//! [`decode_pack_kind_dir`] takes back only a name the encoding makes, for the cache's adoption.

use std::borrow::Cow;
use std::fmt;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A built-in artifact kind. `transcript` is made in 8C; the others are reserved by name for
/// 8D–8F (they parse, and the host refuses them `ANALYZER_NOT_FOUND` until their batch).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum BuiltinArtifactKind {
    Transcript,
    Scenes,
    Loudness,
    AudioClasses,
    Beats,
    Tracks,
    CropPath,
}

impl BuiltinArtifactKind {
    /// Every built-in kind, in declaration order.
    pub const ALL: [BuiltinArtifactKind; 7] = [
        BuiltinArtifactKind::Transcript,
        BuiltinArtifactKind::Scenes,
        BuiltinArtifactKind::Loudness,
        BuiltinArtifactKind::AudioClasses,
        BuiltinArtifactKind::Beats,
        BuiltinArtifactKind::Tracks,
        BuiltinArtifactKind::CropPath,
    ];

    /// The wire name (`transcript`, `audioClasses`, …).
    pub fn as_str(self) -> &'static str {
        match self {
            BuiltinArtifactKind::Transcript => "transcript",
            BuiltinArtifactKind::Scenes => "scenes",
            BuiltinArtifactKind::Loudness => "loudness",
            BuiltinArtifactKind::AudioClasses => "audioClasses",
            BuiltinArtifactKind::Beats => "beats",
            BuiltinArtifactKind::Tracks => "tracks",
            BuiltinArtifactKind::CropPath => "cropPath",
        }
    }

    /// The kind of a wire name, exactly (case-sensitive).
    pub fn from_name(s: &str) -> Option<BuiltinArtifactKind> {
        BuiltinArtifactKind::ALL
            .into_iter()
            .find(|k| k.as_str() == s)
    }

    /// Named but not produced yet (every kind but `transcript` in 8C).
    pub fn is_reserved(self) -> bool {
        self != BuiltinArtifactKind::Transcript
    }
}

impl fmt::Display for BuiltinArtifactKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Windows device names: a directory called this cannot be created on Windows, in any case.
/// A plugin id's publisher and name never is one; nor is a pack kind's `<kind>` in a valid
/// manifest (`artifactKindReserved`), since each becomes a cache directory.
pub const RESERVED_DEVICE_NAMES: &[&str] = &[
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// Whether `s` is a [`RESERVED_DEVICE_NAMES`] entry under ASCII case folding.
pub fn is_device_name(s: &str) -> bool {
    RESERVED_DEVICE_NAMES
        .iter()
        .any(|d| d.eq_ignore_ascii_case(s))
}

/// `[a-z0-9]` then `max_rest` or fewer of `[a-z0-9-]` (at least one), no `--`, no trailing `-`,
/// not a device name.
fn id_segment_ok(s: &str, max_rest: usize) -> bool {
    let b = s.as_bytes();
    let ok_char = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit();
    b.len() >= 2
        && b.len() <= max_rest + 1
        && ok_char(b[0])
        && b.iter().all(|&c| ok_char(c) || c == b'-')
        && !s.contains("--")
        && !s.ends_with('-')
        && !is_device_name(s)
}

/// Whether `s` is a plugin id: `@<publisher>/<name>`, publisher `[a-z0-9][a-z0-9-]{1,38}`, name
/// `[a-z0-9][a-z0-9-]{1,63}`, no `--`, no trailing `-`, neither a device name (8A Decision 2;
/// `fin_plugin_api::manifest::PluginId::parse` accepts exactly these).
pub fn plugin_id_ok(s: &str) -> bool {
    let Some((publisher, name)) = s.strip_prefix('@').and_then(|r| r.split_once('/')) else {
        return false;
    };
    id_segment_ok(publisher, 38) && id_segment_ok(name, 63)
}

/// A pack kind's `<kind>`: `[a-z][A-Za-z0-9]{0,63}`.
pub fn pack_kind_name_ok(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= 64
        && b[0].is_ascii_lowercase()
        && b.iter().all(u8::is_ascii_alphanumeric)
}

/// The directory name of a pack kind's `<kind>` (module docs): each ASCII uppercase `X` becomes
/// `_x` (`fAces` → `f_aces`); a name without uppercase is itself.
pub fn encode_pack_kind_dir(kind: &str) -> Cow<'_, str> {
    if !kind.bytes().any(|b| b.is_ascii_uppercase()) {
        return Cow::Borrowed(kind);
    }
    let mut out = String::with_capacity(kind.len() * 2);
    for c in kind.chars() {
        if c.is_ascii_uppercase() {
            out.push('_');
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    Cow::Owned(out)
}

/// The `<kind>` whose directory name is `dir`, only for a name [`encode_pack_kind_dir`] makes
/// of a valid kind: no uppercase, each `_` before a lowercase letter, and the decoded name a
/// pack kind (`f_aces` → `fAces`; `fAces`, `f_`, `f__a`, `_a`, `f_1` are none).
pub fn decode_pack_kind_dir(dir: &str) -> Option<String> {
    let mut out = String::with_capacity(dir.len());
    let mut bytes = dir.bytes();
    while let Some(b) = bytes.next() {
        match b {
            b'_' => match bytes.next() {
                Some(l) if l.is_ascii_lowercase() => out.push(char::from(l.to_ascii_uppercase())),
                _ => return None,
            },
            b'a'..=b'z' | b'0'..=b'9' => out.push(char::from(b)),
            _ => return None,
        }
    }
    (pack_kind_name_ok(&out) && encode_pack_kind_dir(&out) == dir).then_some(out)
}

/// The plugin id's pattern (shared with [`crate::model::KindName`]).
pub(crate) const PLUGIN_ID_PATTERN: &str = "@[a-z0-9][a-z0-9-]{1,38}/[a-z0-9][a-z0-9-]{1,63}";

/// A kind's pattern, unanchored: `(<built-ins>)|@<plugin id>:<kind>`.
pub(super) fn kind_pattern() -> String {
    let names: Vec<&str> = BuiltinArtifactKind::ALL
        .iter()
        .map(|k| k.as_str())
        .collect();
    format!(
        "({})|{PLUGIN_ID_PATTERN}:[a-z][A-Za-z0-9]{{0,63}}",
        names.join("|")
    )
}

/// What an artifact is: a built-in kind (bare) or a pack's (`@<publisher>/<name>:<kind>`).
/// Serialised as its name.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ArtifactKind {
    Builtin(BuiltinArtifactKind),
    /// `plugin` is the plugin id (`@acme/vision`), `name` the kind within it (`faces`).
    Pack {
        plugin: String,
        name: String,
    },
}

impl ArtifactKind {
    /// Parses a kind name exactly: a built-in's bare name or `@<plugin id>:<kind>`. `Err` says
    /// which rule the name breaks.
    pub fn parse(s: &str) -> Result<ArtifactKind, String> {
        if let Some(b) = BuiltinArtifactKind::from_name(s) {
            return Ok(ArtifactKind::Builtin(b));
        }
        let Some((plugin, name)) = s.split_once(':').filter(|_| s.starts_with('@')) else {
            return Err(format!(
                "{s:?} is not an artifact kind (a built-in name or @<publisher>/<name>:<kind>)"
            ));
        };
        if !plugin_id_ok(plugin) {
            return Err(format!("{s:?}: {plugin:?} is not a plugin id"));
        }
        if !pack_kind_name_ok(name) {
            return Err(format!("{s:?}: a pack kind is [a-z][A-Za-z0-9]{{0,63}}"));
        }
        Ok(ArtifactKind::Pack {
            plugin: plugin.to_string(),
            name: name.to_string(),
        })
    }

    /// The wire name: `transcript`, `@acme/vision:faces`.
    pub fn as_str(&self) -> Cow<'_, str> {
        match self {
            ArtifactKind::Builtin(b) => Cow::Borrowed(b.as_str()),
            ArtifactKind::Pack { plugin, name } => Cow::Owned(format!("{plugin}:{name}")),
        }
    }

    /// The built-in kind, if this is one.
    pub fn builtin(&self) -> Option<BuiltinArtifactKind> {
        match self {
            ArtifactKind::Builtin(b) => Some(*b),
            ArtifactKind::Pack { .. } => None,
        }
    }

    /// `(plugin id, kind)` of a pack's kind.
    pub fn pack(&self) -> Option<(&str, &str)> {
        match self {
            ArtifactKind::Builtin(_) => None,
            ArtifactKind::Pack { plugin, name } => Some((plugin, name)),
        }
    }

    /// Named but not produced yet: the reserved built-ins (a pack's kind is not reserved).
    pub fn is_reserved(&self) -> bool {
        self.builtin().is_some_and(BuiltinArtifactKind::is_reserved)
    }

    /// The cache directories the kind's entries live under (#313 Decision 4): a built-in's
    /// name (`transcript`), or `@<publisher>`, `<name>`, `<kind>` for a pack's, `<kind>`
    /// encoded by [`encode_pack_kind_dir`] (#460: `fAces` is `f_aces`, so two spellings are two
    /// directories on every file system). No `:` in any segment; no collision, since a
    /// built-in name never starts with `@`.
    pub fn dir_segments(&self) -> Vec<Cow<'_, str>> {
        match self {
            ArtifactKind::Builtin(b) => vec![Cow::Borrowed(b.as_str())],
            ArtifactKind::Pack { plugin, name } => {
                let (publisher, pname) = plugin.split_once('/').unwrap_or((plugin, ""));
                vec![
                    Cow::Borrowed(publisher),
                    Cow::Borrowed(pname),
                    encode_pack_kind_dir(name),
                ]
            }
        }
    }
}

impl From<BuiltinArtifactKind> for ArtifactKind {
    fn from(b: BuiltinArtifactKind) -> ArtifactKind {
        ArtifactKind::Builtin(b)
    }
}

impl PartialEq<BuiltinArtifactKind> for ArtifactKind {
    fn eq(&self, other: &BuiltinArtifactKind) -> bool {
        self.builtin() == Some(*other)
    }
}

impl fmt::Display for ArtifactKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ArtifactKind::Builtin(b) => f.write_str(b.as_str()),
            ArtifactKind::Pack { plugin, name } => write!(f, "{plugin}:{name}"),
        }
    }
}

impl Serialize for ArtifactKind {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for ArtifactKind {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = Cow::<str>::deserialize(d)?;
        ArtifactKind::parse(&s).map_err(serde::de::Error::custom)
    }
}

impl JsonSchema for ArtifactKind {
    fn schema_name() -> Cow<'static, str> {
        "ArtifactKind".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "pattern": format!("^({})$", kind_pattern()),
            "description": "An artifact kind: a built-in's bare name (`BuiltinArtifactKind`) or a pack's `@<publisher>/<name>:<kind>`."
        })
    }
}
