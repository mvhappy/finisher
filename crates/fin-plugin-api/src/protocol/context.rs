//! The per-job context a plugin process receives in `start.extra` (Decision 2; spec §3.4's
//! `initialize`).
//!
//! Host → plugin payloads decode leniently: a field from a newer host is ignored (forward
//! compatibility), so none of these types denies unknown fields.

use schemars::JsonSchema;
use semver::Version;
use serde::{Deserialize, Serialize};

use crate::features::FeatureId;
use crate::manifest::PluginId;
use crate::permission::Permission;

/// A plugin at one version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PluginRefFull {
    pub id: PluginId,
    #[schemars(with = "String")]
    pub version: Version,
}

/// Directories the plugin may use, as absolute paths on the host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PluginDirs {
    /// The installed package (read-only).
    pub plugin: String,
    /// The caller's `pluginData` directory, only when `fs pluginData` is granted (spec §5.1):
    /// `plugins/pdata/@pub/name/<projectId|_>/<holder>/`, the holder being the server's owner
    /// (people and host work), the caller's agent session tree, or its credential (arch D53).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
    /// The process's private temporary directory.
    pub tmp: String,
    /// A cold job's `in/` (read-only): host-written inputs such as `media.pcm` copies (8C).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<String>,
    /// A cold job's `out/`: the files its result names, copied and validated by the host after
    /// the process exits (8C).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
}

/// The host's ONNX Runtime (plan 8C Decision 12): one pinned shared library, granted read-only
/// to any job of a plugin whose manifest declares `models`, loaded by absolute path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OnnxRuntime {
    /// The library's absolute path.
    pub lib: String,
    /// Its version (part of every recipe's runtime class).
    pub version: String,
}

/// The limits of this job's calls and results.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CallLimits {
    /// The job's timeout in seconds (a command's own, at most 60).
    pub timeout_s: u16,
    /// The largest envelope line, in bytes.
    pub message_bytes: u32,
    /// The largest page of a paged reply, in bytes before base64.
    pub page_bytes: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PluginContext {
    /// The host API the running host implements.
    #[schemars(with = "String")]
    pub host_api: Version,
    pub plugin: PluginRefFull,
    /// The permissions granted to this plugin (the job's rights are the invoker's
    /// intersected with these, checked by the host on every call).
    pub grants: Vec<Permission>,
    pub dirs: PluginDirs,
    /// The invoker's locale (a BCP 47 tag) for plugin-facing text.
    pub locale: String,
    pub limits: CallLimits,
    /// The host's ONNX Runtime, for a plugin that declares `models` (8C).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub onnx: Option<OnnxRuntime>,
    /// The host-API feature ids this host has (arch D39, #300), sorted; none from a host built
    /// before them. A plugin asks with the SDKs' `has_feature` / `hasFeature`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub features: Vec<FeatureId>,
}

impl PluginContext {
    /// Whether the host announced feature `id` (`call:media.pcm`); never for an older host.
    pub fn has_feature(&self, id: &str) -> bool {
        self.features.iter().any(|f| f == id)
    }
}
