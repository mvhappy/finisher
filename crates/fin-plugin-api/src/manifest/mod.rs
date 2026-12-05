//! The manifest, `finisher-plugin.json` at a package's root (spec §4.1, 8A Decisions 1–3).
//! Every struct refuses unknown fields, so a typo never drops a permission.

mod analyzers;
mod contributes;
mod customise;
mod file_commands;
mod id;
pub mod media;
mod runtime;
mod slots;
pub mod ui;
mod workflows;

use schemars::JsonSchema;
use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};

pub use analyzers::{
    AnalyzerContribution, AnalyzerInputs, AnalyzerResources, AppliesTo, MAX_ANALYZER_MEMORY_MIB,
    MAX_ANALYZER_THREADS, MediaKind, StageDecl,
};
pub use contributes::{
    COMMAND_CATEGORIES, CaptionStyleContribution, CommandAlias, CommandAliasState, CommandAudience,
    CommandContribution, CommandInput, Contributes, FontCatalogContribution,
    FormatTemplateContribution, HookContribution, MAX_COMMAND_ALIASES, is_command_category,
};
pub use customise::{
    CustomiseNames, CustomiseValues, PluginFilter, ProfileContribution, SettingContribution,
    SettingScope, SettingType, SuggestionContribution,
};
pub use file_commands::{
    DEFAULT_FILE_COMMAND_TIMEOUT_S, FileCommandContribution, FileDirection,
    MAX_FILE_COMMAND_TIMEOUT_S, MAX_MEDIA_TYPES,
};
pub use id::{
    DEV_PUBLISHER, IdError, LOCAL_PUBLISHER, LOCAL_SERVER_PACK, LOCAL_USER_PACK, PluginId,
    RESERVED_DEVICE_NAMES, RESERVED_PUBLISHERS,
};
pub use media::{CodecBackendCaps, CodecBackendContribution, CodecChroma, SeekCost};
pub use runtime::{Platform, Runtime};
pub use slots::{MAX_SLOT_BYTES, SlotContribution, SlotOn};
pub use ui::{UiContributions, UiOverlays, UiSurfaces};
pub use workflows::{
    CommandOutput, MAX_COMMAND_OUTPUTS, MAX_WORKFLOW_STEPS, WorkflowContribution,
    WorkflowFailPolicy, WorkflowStep, WorkflowStepOn, WorkflowTrigger, WorkflowTriggerBase,
};

use crate::contribution::ContributionKind;
use crate::features::FeatureId;
use crate::permission::Permission;

/// The manifest's file name at the package root.
pub const MANIFEST_FILE: &str = "finisher-plugin.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PluginKind {
    /// Data only, validated in Rust by the batch that consumes it.
    Content,
    /// OS processes under the `plugin` sandbox profile (8B).
    Code,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Publisher {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// A model a code plugin needs (spec §8.2); never inside the package. One file (`url`) or a
/// file set (`files`), exactly one of them (plan 8C Decision 10): for a set, `sha256` is
/// `validate::models::set_digest` of its files and `bytes` their total, so a recipe's model
/// hashes cover every file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelRef {
    pub id: String,
    /// One file's HTTPS URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// A file set: an ONNX graph beside its external data, vocabularies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<ModelFile>>,
    pub sha256: String,
    pub bytes: u64,
    pub license: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<String>,
    /// A message key in the `en` catalogue.
    pub purpose: String,
    /// The content languages it serves (plan 8C Task 29): BCP 47 tags in fin-core's canonical
    /// form, each once, at least one, within each naming analyzer's `appliesTo.languages` when
    /// that list is non-empty. Absent: every language its analyzers cover. An analysis in a
    /// language runs on the models that serve it (`field:models[].languages`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub languages: Option<Vec<String>>,
}

/// One file of a model's file set, stored at `name` in the model's directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelFile {
    /// A plain name, `[A-Za-z0-9][A-Za-z0-9._-]{0,127}`, unique in the set: the name the
    /// graph references.
    pub name: String,
    pub url: String,
    pub sha256: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Manifest {
    /// Always 1.
    pub manifest_version: u16,
    pub id: PluginId,
    /// Semver 2.0 without build metadata, immutable once published.
    #[schemars(with = "String")]
    pub version: Version,
    pub kind: PluginKind,
    /// The host API range this plugin works with (`^1.0`).
    #[schemars(with = "String")]
    pub host_api: VersionReq,
    /// The host-API feature ids this plugin requires (arch D39, #300): every contribution kind it
    /// contributes and every later field it sets (`kind:captionStyles`,
    /// `field:hooks[].onTimeout`), plus any host method, model or wire feature it relies on
    /// (`call:media.pcm`). Absent: a legacy 1.x manifest, checked by `hostApi` alone; present,
    /// even empty: checked by ids, and refused by a host that lacks one (`PLUGIN_HOST_API
    /// {missing}`). Hosts built before this key refuse it as an unknown field.
    /// An explicit `null` is refused (a schema error), never read as absent: that would pick
    /// legacy validation silently.
    #[serde(
        default,
        deserialize_with = "present_list",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<FeatureId>")]
    pub requires: Option<Vec<FeatureId>>,
    /// The `preview` contribution kinds it contributes (fc §3.14's stability marks; every
    /// `ui.*` kind), each once: exactly those, else `PLUGIN_MANIFEST_INVALID {path: /preview,
    /// reason: previewUndeclared | previewUnused, kinds}`. The install plan warns `previewApi
    /// {kinds}`, since the host may change such a kind in a minor. Host feature
    /// `field:preview`; an explicit `null` is refused, as for `requires`.
    #[serde(
        default,
        deserialize_with = "present_kinds",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<ContributionKind>")]
    pub preview: Option<Vec<ContributionKind>>,
    /// An SPDX expression.
    pub license: String,
    pub publisher: Publisher,
    /// The package directory holding `<locale>.json` ICU catalogues.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub messages: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub locales: Vec<String>,
    /// Code plugins only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub platforms: Vec<Platform>,
    /// Code plugins only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime: Option<Runtime>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub permissions: Vec<Permission>,
    #[serde(default, skip_serializing_if = "Contributes::is_empty")]
    pub contributes: Contributes,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<ModelRef>,
}

/// A key that, when present, is a list: `Some` of it (absence is `default`'s `None`); `null` is
/// the error `null`.
pub(super) fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
    null: &str,
) -> Result<Option<Vec<T>>, D::Error> {
    Option::<Vec<T>>::deserialize(d)?
        .map(Some)
        .ok_or_else(|| serde::de::Error::custom(null))
}

fn present_list<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<Vec<FeatureId>>, D::Error> {
    present(
        d,
        "requires: null is not a list of feature ids (leave the key out for a legacy manifest)",
    )
}

fn present_kinds<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<Vec<ContributionKind>>, D::Error> {
    present(
        d,
        "preview: null is not a list of contribution kinds (leave the key out)",
    )
}

impl Manifest {
    /// The package paths that get mode 0755 when unpacked: a native runtime's executables.
    pub fn executables(&self) -> Vec<String> {
        let mut v: Vec<String> = match &self.runtime {
            Some(Runtime::Native { exec }) => exec.values().cloned().collect(),
            _ => Vec::new(),
        };
        v.sort();
        v.dedup();
        v
    }

    /// Whether any contribution steers agents (spec §4.2 medium risk; never auto-updated).
    pub fn agent_facing(&self) -> bool {
        self.contributes.kinds().iter().any(|k| k.agent_facing())
    }

    /// Whether any contribution is behaviour-changing content (fc §4.7 rule 1: profiles,
    /// suggestions, ui.keymaps, qaProfiles, workflows; never auto-updated).
    pub fn behaviour_changing(&self) -> bool {
        self.contributes
            .kinds()
            .iter()
            .any(|k| k.behaviour_changing())
            || self
                .contributes
                .unsupported()
                .iter()
                .any(|k| crate::contribution::behaviour_changing_key(k))
    }
}
