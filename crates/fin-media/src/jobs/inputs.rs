//! A media job's inputs by name (arch D38, #327; media spec §3.1, §4.2): what a job reads is
//! named, never placed.
//!
//! - **Names** ([`InputName`]): `<scheme>:<id>`, the D46 handle concept (not its type): `asset:`
//!   an original, `font:` a project font asset's file (both by asset id), `cache:` a media-cache
//!   entry directory (by key), `library:` a library root (by library id; the file below it is
//!   5D's raw chain in the params), and `fonts`, the server's font cache directory.
//! - **`in/inputs.json`** ([`JobInputs`], [`INPUTS_FILE`]) lists every input the job's documents
//!   name, with where the server takes it from ([`InputSource`]) and what it must be
//!   ([`InputIdentity`]). It names no path of the machine that wrote it: a location's path is
//!   relative to its root, and a `legacy` asset's schema-8 string stays in the host's model.
//! - **`in/inputs.local.json`** ([`InputBinding`], [`BINDING_FILE`]) is made where the worker
//!   runs, by the host's materialiser: each name's file or directory there, or why it is absent.
//!   It is the one file of a job directory that may hold a host path.
//!
//! A materialiser that moves an input off the machine must require `identity.contentHash` for
//! asset, font and library inputs (D40); the local one moves nothing and never asks for it.

use std::collections::BTreeMap;

use fin_core::{AssetLocation, AssetRoot, CoreError};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// `in/inputs.json`, relative to the job directory.
pub const INPUTS_FILE: &str = "in/inputs.json";
/// [`JobInputs::version`].
pub const INPUTS_VERSION: u32 = 1;
/// `in/inputs.local.json`, relative to the job directory.
pub const BINDING_FILE: &str = "in/inputs.local.json";
/// [`InputBinding::version`].
pub const BINDING_VERSION: u32 = 1;
/// The longest input name, in bytes.
pub const INPUT_NAME_MAX: usize = 256;

/// What an input is named after.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Scheme {
    /// An asset's original, by asset id (a file).
    Asset,
    /// A project font asset's file, by asset id (a file).
    Font,
    /// A media-cache entry, by key (a directory).
    Cache,
    /// A library's root, by library id (a directory; the file below it is named by the job).
    Library,
    /// The server's font cache (a directory; no id).
    Fonts,
}

impl Scheme {
    pub fn as_str(self) -> &'static str {
        match self {
            Scheme::Asset => "asset",
            Scheme::Font => "font",
            Scheme::Cache => "cache",
            Scheme::Library => "library",
            Scheme::Fonts => "fonts",
        }
    }

    fn parse(s: &str) -> Option<Scheme> {
        Some(match s {
            "asset" => Scheme::Asset,
            "font" => Scheme::Font,
            "cache" => Scheme::Cache,
            "library" => Scheme::Library,
            "fonts" => Scheme::Fonts,
            _ => return None,
        })
    }

    /// Whether an input of this scheme is a file or a directory.
    pub fn kind(self) -> InputKind {
        match self {
            Scheme::Asset | Scheme::Font => InputKind::File,
            Scheme::Cache | Scheme::Library | Scheme::Fonts => InputKind::Dir,
        }
    }
}

/// A file or a directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum InputKind {
    File,
    Dir,
}

/// An input's name: `<scheme>:<id>`, or `fonts` (module docs). The id is non-empty and holds no
/// `/`, `\`, NUL or control character (the path rules `fin-jobs` states for plugin handles);
/// the whole name is at most [`INPUT_NAME_MAX`] bytes.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, JsonSchema)]
#[serde(transparent)]
pub struct InputName(String);

fn bad_name(name: &str, why: &str) -> CoreError {
    CoreError::new("JOB_INPUT_INVALID", format!("input name {name:?}: {why}"))
        .with_details(json!({ "reason": "inputName" }))
}

impl InputName {
    /// `name` when it obeys the grammar.
    pub fn parse(name: &str) -> Result<InputName, CoreError> {
        if name.len() > INPUT_NAME_MAX {
            return Err(bad_name(name, "too long"));
        }
        if name == Scheme::Fonts.as_str() {
            return Ok(InputName(name.to_owned()));
        }
        let Some((scheme, id)) = name.split_once(':') else {
            return Err(bad_name(name, "no scheme"));
        };
        match Scheme::parse(scheme) {
            None | Some(Scheme::Fonts) => return Err(bad_name(name, "unknown scheme")),
            Some(_) => {}
        }
        if id.is_empty() {
            return Err(bad_name(name, "empty id"));
        }
        if id
            .chars()
            .any(|c| c == '/' || c == '\\' || c == '\0' || c.is_control())
        {
            return Err(bad_name(
                name,
                "the id holds a separator or a control character",
            ));
        }
        Ok(InputName(name.to_owned()))
    }

    fn of(scheme: Scheme, id: &str) -> Result<InputName, CoreError> {
        InputName::parse(&format!("{}:{id}", scheme.as_str()))
    }

    /// The original of asset `id`.
    pub fn asset(id: &str) -> Result<InputName, CoreError> {
        InputName::of(Scheme::Asset, id)
    }

    /// The file of font asset `id`.
    pub fn font(id: &str) -> Result<InputName, CoreError> {
        InputName::of(Scheme::Font, id)
    }

    /// The media-cache entry `key`.
    pub fn cache(key: &str) -> Result<InputName, CoreError> {
        InputName::of(Scheme::Cache, key)
    }

    /// The root of library `id`.
    pub fn library(id: &str) -> Result<InputName, CoreError> {
        InputName::of(Scheme::Library, id)
    }

    /// The server's font cache.
    pub fn fonts() -> InputName {
        InputName(Scheme::Fonts.as_str().to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn scheme(&self) -> Scheme {
        let scheme = self.0.split_once(':').map_or(self.0.as_str(), |(s, _)| s);
        Scheme::parse(scheme).expect("a parsed name")
    }

    /// The id after the scheme (empty for `fonts`).
    pub fn id(&self) -> &str {
        self.0.split_once(':').map_or("", |(_, id)| id)
    }

    pub fn kind(&self) -> InputKind {
        self.scheme().kind()
    }
}

impl std::fmt::Display for InputName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for InputName {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<InputName, D::Error> {
        let s = String::deserialize(d)?;
        InputName::parse(&s).map_err(|e| serde::de::Error::custom(e.message))
    }
}

/// `in/inputs.json` (module docs).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct JobInputs {
    /// [`INPUTS_VERSION`].
    pub version: u32,
    /// Once each, in name order.
    pub inputs: Vec<JobInput>,
}

impl JobInputs {
    pub fn new(mut inputs: Vec<JobInput>) -> JobInputs {
        inputs.sort_by(|a, b| a.name.cmp(&b.name));
        inputs.dedup_by(|a, b| a.name == b.name);
        JobInputs {
            version: INPUTS_VERSION,
            inputs,
        }
    }

    pub fn get(&self, name: &InputName) -> Option<&JobInput> {
        self.inputs.iter().find(|i| &i.name == name)
    }

    /// Adds `input` unless an input of its name is listed; keeps name order.
    pub fn add(&mut self, input: JobInput) {
        if let Err(at) = self.inputs.binary_search_by(|i| i.name.cmp(&input.name)) {
            self.inputs.insert(at, input);
        }
    }

    /// The version is this build's, each name is listed once and its kind is its scheme's.
    pub fn check(&self) -> Result<(), CoreError> {
        if self.version != INPUTS_VERSION {
            return Err(input_invalid(format!(
                "inputs.json is version {}, this worker reads {INPUTS_VERSION}",
                self.version
            )));
        }
        for (i, input) in self.inputs.iter().enumerate() {
            if input.kind != input.name.kind() {
                return Err(input_invalid(format!("{}: the wrong kind", input.name)));
            }
            if self.inputs[..i].iter().any(|o| o.name == input.name) {
                return Err(input_invalid(format!("{} is listed twice", input.name)));
            }
        }
        Ok(())
    }
}

fn input_invalid(message: String) -> CoreError {
    CoreError::new("JOB_INPUT_INVALID", message)
}

/// One input of a job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct JobInput {
    pub name: InputName,
    pub kind: InputKind,
    pub source: InputSource,
    /// What the file must be, for the two file sources.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<InputIdentity>,
}

/// Where the server takes an input from. An asset's location is given for the `project`,
/// `library` and `folder` roots; a `legacy` asset says only `legacy` (its stored schema-8 string,
/// often absolute, stays in the host's model, which the host looks up).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum InputSource {
    Asset {
        asset: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        location: Option<AssetLocation>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        legacy: bool,
    },
    Font {
        asset: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        location: Option<AssetLocation>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        legacy: bool,
        /// The SHA-256 the font asset pins.
        sha256: String,
    },
    Cache {
        key: String,
        entry: CacheEntry,
    },
    Library {
        library: String,
        /// `fin-library`'s `RawRel`: `{components: [<base64>]}`.
        rel: Value,
    },
    Fonts {},
}

/// `location` as an input source carries it: `None` and `legacy` for a `legacy` root.
pub fn portable_location(location: &AssetLocation) -> (Option<AssetLocation>, bool) {
    match location.root {
        AssetRoot::Legacy => (None, true),
        _ => (Some(location.clone()), false),
    }
}

/// A media-cache entry's recipe family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum CacheEntry {
    Proxy,
    Pcm48,
}

/// What a file input must be.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct InputIdentity {
    /// The asset's fingerprint in the model.
    pub fingerprint: String,
    /// The whole file's BLAKE3 (`blake3:<hex>`), once the asset is hashed (schema 9).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
}

/// `in/inputs.local.json` (module docs): each name's place where the worker runs.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct InputBinding {
    /// [`BINDING_VERSION`].
    pub version: u32,
    pub inputs: BTreeMap<InputName, Bound>,
}

impl InputBinding {
    pub fn new() -> InputBinding {
        InputBinding {
            version: BINDING_VERSION,
            inputs: BTreeMap::new(),
        }
    }
}

/// Where one input is, here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Bound {
    /// A file, with what it looked like when it was bound.
    Present(BoundFile),
    /// A directory.
    PresentDir { dir: String },
    /// A library's file: its canonical root, and the facts `fin-library`'s opener checks for the
    /// file the job names below it.
    LibraryFile {
        root: String,
        /// `fin-library`'s `Expect`: `{size, mtimeNs, fileId?, dev?}`.
        expect: Value,
        /// The library hydrates cloud-only files when read.
        #[serde(default)]
        hydrate: bool,
    },
    /// Not here: missing, or refused by the host (`reason`: `escapes`, `link`, `changed`,
    /// `cloudOnly`, `unmapped`, `io`; absent: not found).
    Absent {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
}

impl Bound {
    pub fn absent(reason: Option<&str>) -> Bound {
        Bound::Absent {
            reason: reason.map(str::to_owned),
        }
    }
}

/// A file a worker opens, with what it looked like when it was bound.
///
/// `path` may be absolute anywhere on the machine (a `legacy` asset's stored path) and the
/// directories above the file may be links: **by design** only the file itself is opened
/// no-follow and checked against these facts. The binding is the host's, written from the
/// project's own model, never from anything a worker or a client sent in the job; `--replay`
/// never trusts it (it binds from the job directory). The worker opens it through
/// `fin-library`'s no-follow opener, which refuses it once its size, mtime or file id changed
/// (`ORIGINALS_MISSING {reason: changed}`); `mtimeNs` and `fileId` are encoded as
/// `fin-library`'s `Expect` encodes them (a decimal string; standard base64).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BoundFile {
    /// Absolute.
    pub path: String,
    pub size: u64,
    pub mtime_ns: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    pub file_id: Option<String>,
}

#[cfg(test)]
#[path = "inputs_tests.rs"]
mod tests;
