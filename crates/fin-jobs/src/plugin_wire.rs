//! Plugin protocol 1.0's wire (arch D46, #312): what a process of the `plugin` family sees of
//! the envelope.
//!
//! A plugin process speaks the envelope's framing and messages, with two differences the job
//! host applies (`fin-jobhost`):
//! - its `hello` names the plugin protocol it speaks ([`HelloPlugin`], `plugin: {protocol}`),
//!   which the host reads before anything else: no field is a pre-release plugin, another
//!   major is refused; `hello.v`/`minor` are the frozen constants [`PLUGIN_WIRE_V`] and
//!   [`PLUGIN_WIRE_MINOR`] of plugin major 1, so an envelope bump needs an adapter here;
//! - its `start` is [`PluginStart`], projected from the envelope's [`Start`]: no `dirs`,
//!   `helpers` or `diagnostics`, and each file named by a handle and a path relative to its
//!   root, never by a host path. The handles' roots come from the spawn environment
//!   (`FIN_PLUGIN_ROOT_<SCHEME>`), read only by the SDK.
//!
//! Every other message is the envelope's own.

use std::fmt;
use std::path::PathBuf;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::codec::{self, CodecError};
use crate::msg_host::{Dirs, FileGrant, FileMode, HostMsg, Limits, Start, StartJob};

/// The spawn family of every plugin process (plan 8B Decision 3), whose processes the job host
/// holds to this wire.
pub const PLUGIN_FAMILY: &str = "plugin";
/// The plugin protocol this tree speaks, `major.minor`.
pub const PLUGIN_PROTOCOL: &str = "1.0";
/// [`PLUGIN_PROTOCOL`]'s major.
pub const PLUGIN_PROTOCOL_MAJOR: u32 = 1;
/// [`PLUGIN_PROTOCOL`]'s minor.
pub const PLUGIN_PROTOCOL_MINOR: u32 = 0;
/// The longest path under a handle, in UTF-8 bytes: the SDKs' relative-path rule
/// (`fin_plugin_api::protocol::handles::MAX_PATH_BYTES`, which this crate may not depend on;
/// `fin-plugin-sdk`'s tests hold the two equal).
pub const PLUGIN_MAX_PATH_BYTES: usize = 1024;
/// The envelope `v` every plugin 1.x process sends in `hello` (frozen: an envelope bump keeps
/// plugins on this through an adapter).
pub const PLUGIN_WIRE_V: u32 = 1;
/// The envelope `minor` every plugin 1.x process sends in `hello` (frozen; leniency comes from
/// the plugin protocol's minor).
pub const PLUGIN_WIRE_MINOR: u32 = 0;

/// `major.minor` as two decimal numbers; `None` for anything else.
pub fn parse_protocol(s: &str) -> Option<(u32, u32)> {
    let (major, minor) = s.split_once('.')?;
    let num = |p: &str| {
        (!p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
            .then(|| p.parse().ok())
            .flatten()
    };
    Some((num(major)?, num(minor)?))
}

/// `hello.plugin`: the plugin protocol a plugin process speaks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HelloPlugin {
    /// `major.minor` ([`PLUGIN_PROTOCOL`]).
    pub protocol: String,
}

/// One file of a plugin job: its envelope `name`, the handle it lives under (`in` or `out`)
/// and its path relative to that handle's root (empty for a directory grant of the whole
/// root).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PluginFile {
    pub name: String,
    pub handle: String,
    pub path: String,
    pub mode: FileMode,
    /// The size the host created it at; absent for a file written by `prepare` and for
    /// directories.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "u64")]
    pub bytes: Option<u64>,
}

/// The plugin-facing `start`: the job (its `extra` the plugin context, opaque here), its
/// limits and its files by handle. Decodes leniently (a newer host's field is ignored).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PluginStart {
    pub job: StartJob,
    pub limits: Limits,
    #[serde(default)]
    pub files: Vec<PluginFile>,
}

/// Why an envelope `start` cannot go to a plugin process: a file outside `in/` and `out/`, or
/// one whose rest is not a plain relative path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectError {
    /// The file's envelope name.
    pub name: String,
}

impl fmt::Display for ProjectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the file {:?} is not under in/ or out/ as a relative path, so it cannot reach a plugin",
            self.name
        )
    }
}

impl std::error::Error for ProjectError {}

/// `name`'s handle and path: `in/<rest>` → (`in`, rest), `out/<rest>` → (`out`, rest), a
/// directory grant's trailing `/` dropped. The rest is at most [`PLUGIN_MAX_PATH_BYTES`] and
/// has no empty, `.` or `..` segment and no `\`, `:` or control character.
fn split(name: &str) -> Option<(&'static str, &str)> {
    let (handle, rest) = match name.strip_prefix("in/") {
        Some(rest) => ("in", rest),
        None => ("out", name.strip_prefix("out/")?),
    };
    let path = rest.strip_suffix('/').unwrap_or(rest);
    if path.is_empty() {
        return (rest.is_empty()).then_some((handle, path));
    }
    let plain = path.len() <= PLUGIN_MAX_PATH_BYTES
        && !path
            .chars()
            .any(|c| c == '\\' || c == ':' || c.is_control())
        && path.split('/').all(|s| !matches!(s, "" | "." | ".."));
    plain.then_some((handle, path))
}

impl PluginFile {
    fn project(g: &FileGrant) -> Result<PluginFile, ProjectError> {
        let (handle, path) = split(&g.name).ok_or_else(|| ProjectError {
            name: g.name.clone(),
        })?;
        Ok(PluginFile {
            name: g.name.clone(),
            handle: handle.to_owned(),
            path: path.to_owned(),
            mode: g.mode,
            bytes: g.bytes,
        })
    }
}

impl PluginStart {
    /// The plugin-facing `start` of `s` (pure): the job and limits as they are, each file by
    /// handle; `dirs`, `helpers` and `diagnostics` dropped. A file outside `in/` and `out/` is
    /// refused (the job host then fails the send).
    pub fn project(s: &Start) -> Result<PluginStart, ProjectError> {
        Ok(PluginStart {
            job: s.job.clone(),
            limits: s.limits.clone(),
            files: s
                .files
                .iter()
                .map(PluginFile::project)
                .collect::<Result<_, _>>()?,
        })
    }
}

impl PluginStart {
    /// The runtime's view (`fin_jobs::worker` in plugin mode): a [`Start`] with no files,
    /// helpers or directories (`JobCtx::dirs()` is empty), and the files by handle beside it
    /// (`JobCtx::plugin_files()`).
    pub fn into_start(self) -> (Start, Vec<PluginFile>) {
        let start = Start {
            job: self.job,
            limits: self.limits,
            files: Vec::new(),
            helpers: Vec::new(),
            dirs: Dirs {
                job: PathBuf::new(),
                tmp: PathBuf::new(),
            },
            diagnostics: false,
        };
        (start, self.files)
    }
}

/// A host line as a plugin process decodes it ([`codec::decode_plugin_host`]).
#[derive(Debug, Clone, PartialEq)]
pub enum PluginHostMsg {
    Start(PluginStart),
    /// Any other known type: the envelope's own.
    Host(HostMsg),
}

/// A plugin-facing host line: `start` only (every other message is the envelope's).
#[derive(Serialize)]
#[serde(tag = "t", rename_all = "camelCase")]
enum PluginLine<'a> {
    Start(&'a PluginStart),
}

/// `s` as one `start` line with `seq` ([`codec::encode`]'s rules).
pub fn encode_start(seq: u64, s: &PluginStart) -> Result<Vec<u8>, CodecError> {
    codec::encode(seq, &PluginLine::Start(s))
}
