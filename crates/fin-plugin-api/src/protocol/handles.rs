//! Named handles (arch D46, #312; plugin protocol 1.0): how files, model folders and runtimes
//! reach a plugin without a host path on the wire.
//!
//! A handle is `<scheme>` or `<scheme>:<id>`: `pkg` (the installed package, read-only), `data`
//! (the caller's `pluginData`), `tmp` (the process's private temp), `in` / `out` (a cold job's
//! halves), `model:<id>` (a model folder, the manifest's model id) and `runtime:<name>` (a host
//! runtime such as `onnxruntime`). A file is a [`FileRef`] `{handle, path}`, `path` relative to
//! the handle's root ([`relative_path_ok`]).
//!
//! The host fixes every root at spawn in the environment variable [`root_env_name`] names
//! (owner decision 2026-11-21, option B), read only by the SDK; no path crosses the protocol.
//! The TypeScript SDK's twin is held to these rules by `tests/fixtures/handle-vectors.json`.

use std::borrow::Cow;
use std::fmt;
use std::str::FromStr;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The prefix of every root variable (`FIN_PLUGIN_ROOT_PKG`, …).
pub const ROOT_ENV: &str = "FIN_PLUGIN_ROOT_";
/// The longest id of a `model:` or `runtime:` handle, in bytes.
pub const MAX_ID_BYTES: usize = 128;
/// The longest relative path, in bytes.
pub const MAX_PATH_BYTES: usize = 1024;

/// A named handle, validated on construction; on the wire its text (`pkg`, `model:silero-vad`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Handle {
    Pkg,
    Data,
    Tmp,
    In,
    Out,
    Model(String),
    Runtime(String),
}

/// Why a string is not a handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandleError {
    /// Not one of the schemes, or a bare scheme with an id.
    Scheme,
    /// A `model:` or `runtime:` id outside `[a-z0-9._-]{1,128}`.
    Id,
}

impl fmt::Display for HandleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            HandleError::Scheme => {
                "a handle is pkg, data, tmp, in, out, model:<id> or runtime:<name>"
            }
            HandleError::Id => "a handle's id is 1 to 128 of [a-z0-9._-]",
        })
    }
}

impl std::error::Error for HandleError {}

/// A model id as a manifest names it, and a runtime's name: `[a-z0-9._-]{1,128}`.
pub fn id_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= MAX_ID_BYTES
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
}

impl FromStr for Handle {
    type Err = HandleError;

    fn from_str(s: &str) -> Result<Handle, HandleError> {
        let (scheme, id) = match s.split_once(':') {
            Some((scheme, id)) => (scheme, Some(id)),
            None => (s, None),
        };
        let bare = |h: Handle| id.is_none().then_some(h).ok_or(HandleError::Scheme);
        let named = |f: fn(String) -> Handle| match id {
            Some(id) if id_ok(id) => Ok(f(id.to_owned())),
            _ => Err(HandleError::Id),
        };
        match scheme {
            "pkg" => bare(Handle::Pkg),
            "data" => bare(Handle::Data),
            "tmp" => bare(Handle::Tmp),
            "in" => bare(Handle::In),
            "out" => bare(Handle::Out),
            "model" => named(Handle::Model),
            "runtime" => named(Handle::Runtime),
            _ => Err(HandleError::Scheme),
        }
    }
}

impl Handle {
    /// The scheme: `pkg`, `data`, `tmp`, `in`, `out`, `model` or `runtime`.
    pub fn scheme(&self) -> &'static str {
        match self {
            Handle::Pkg => "pkg",
            Handle::Data => "data",
            Handle::Tmp => "tmp",
            Handle::In => "in",
            Handle::Out => "out",
            Handle::Model(_) => "model",
            Handle::Runtime(_) => "runtime",
        }
    }

    /// The id of a `model:` or `runtime:` handle.
    pub fn id(&self) -> Option<&str> {
        match self {
            Handle::Model(id) | Handle::Runtime(id) => Some(id),
            _ => None,
        }
    }
}

impl fmt::Display for Handle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.id() {
            Some(id) => write!(f, "{}:{id}", self.scheme()),
            None => f.write_str(self.scheme()),
        }
    }
}

impl Serialize for Handle {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Handle {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Handle, D::Error> {
        let s = Cow::<str>::deserialize(d)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

impl JsonSchema for Handle {
    fn schema_name() -> Cow<'static, str> {
        "Handle".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "pattern": "^(pkg|data|tmp|in|out|(model|runtime):[a-z0-9._-]{1,128})$",
        })
    }
}

/// The spawn variable naming `h`'s root: `FIN_PLUGIN_ROOT_<SCHEME>`, and for a `model:` or
/// `runtime:` handle `_<HEX>` after it, the upper-case hex of the id's UTF-8 (one-to-one for
/// every id, and safe where variable names ignore case).
pub fn root_env_name(h: &Handle) -> String {
    let mut name = format!("{ROOT_ENV}{}", h.scheme().to_ascii_uppercase());
    if let Some(id) = h.id() {
        name.push('_');
        for b in id.bytes() {
            name.push_str(&format!("{b:02X}"));
        }
    }
    name
}

/// What a handle is: a directory or a single file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum HandleKind {
    Dir,
    File,
}

/// What a job may do under a handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum HandleAccess {
    Read,
    ReadWrite,
}

/// One handle a job may use (`PluginContext.handles`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HandleInfo {
    pub kind: HandleKind,
    pub access: HandleAccess,
}

/// A file under a handle: `path` relative to its root (the relative-path rule,
/// [`relative_path_ok`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FileRef {
    pub handle: Handle,
    pub path: String,
}

/// Why a path is not a relative path under a handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathError {
    /// Over [`MAX_PATH_BYTES`].
    Long,
    /// A `\` (a Windows separator).
    Backslash,
    /// A `:` (a drive, a stream).
    Colon,
    /// NUL or another control character.
    Control,
    /// An empty segment: the empty path, a leading `/` (absolute), a trailing or doubled `/`.
    Empty,
    /// A `.` or `..` segment.
    Dot,
}

impl PathError {
    /// The refusal's name (`PLUGIN_PROTOCOL {reason: path, why}` in the SDKs; the vectors).
    pub fn reason(self) -> &'static str {
        match self {
            PathError::Long => "long",
            PathError::Backslash => "backslash",
            PathError::Colon => "colon",
            PathError::Control => "control",
            PathError::Empty => "empty",
            PathError::Dot => "dot",
        }
    }
}

impl fmt::Display for PathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            PathError::Long => "the path passes 1024 bytes",
            PathError::Backslash => "the path has a `\\`",
            PathError::Colon => "the path has a `:`",
            PathError::Control => "the path has a control character",
            PathError::Empty => "the path is absolute or has an empty segment",
            PathError::Dot => "the path has a `.` or `..` segment",
        })
    }
}

impl std::error::Error for PathError {}

/// A path relative to a handle's root: `/`-separated, at most [`MAX_PATH_BYTES`] bytes, no
/// `\`, `:`, NUL or control character, and no empty, `.` or `..` segment (so never absolute and
/// never outside the root). Checked in this order, the first refusal answered.
pub fn relative_path_ok(path: &str) -> Result<(), PathError> {
    if path.len() > MAX_PATH_BYTES {
        return Err(PathError::Long);
    }
    for c in path.chars() {
        match c {
            '\\' => return Err(PathError::Backslash),
            ':' => return Err(PathError::Colon),
            c if c.is_control() => return Err(PathError::Control),
            _ => {}
        }
    }
    for segment in path.split('/') {
        match segment {
            "" => return Err(PathError::Empty),
            "." | ".." => return Err(PathError::Dot),
            _ => {}
        }
    }
    Ok(())
}
