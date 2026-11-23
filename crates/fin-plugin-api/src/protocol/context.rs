//! The per-job context a plugin process receives in `start.extra` (Decision 2; spec §3.4's
//! `initialize`).
//!
//! Host → plugin payloads decode leniently: a field from a newer host is ignored (forward
//! compatibility), so none of these types denies unknown fields.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use semver::Version;
use serde::{Deserialize, Serialize};

use crate::features::FeatureId;
use crate::manifest::PluginId;
use crate::permission::Permission;
use crate::protocol::handles::HandleInfo;

/// A plugin at one version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PluginRefFull {
    pub id: PluginId,
    #[schemars(with = "String")]
    pub version: Version,
}

/// A host runtime a job may load (`PluginContext.runtimes`; its root is the handle
/// `runtime:<name>`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeInfo {
    /// Its version (part of every recipe's runtime class for ONNX Runtime).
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
    /// The handles this job may use (a subset of the process's roots), by their text
    /// (`pkg`, `tmp`, `data` with `fs pluginData`, `model:<id>`, …): arch D46, #312. A file is
    /// `{handle, path}`; no host path reaches a plugin.
    pub handles: BTreeMap<String, HandleInfo>,
    /// The invoker's locale (a BCP 47 tag) for plugin-facing text.
    pub locale: String,
    pub limits: CallLimits,
    /// The host runtimes this job may load, by name (`onnxruntime`); none until 8C serves
    /// analyzers.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub runtimes: BTreeMap<String, RuntimeInfo>,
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
