//! The details of the plugins feature's package and manifest codes (#323 Task 4d): what
//! `fin-plugin-api`'s `validate` (its `Invalid`s), `fin-registry`'s package reader and plan
//! checks, `fin-node` and the server's plugin host raise when a package or manifest does not fit.
//!
//! The validator's codes share four keys their relays add: `errors` (the plan's
//! `fin-registry::plan::checks::invalid`: every violation when there are several), `plugin` (the
//! server's manifest check at enable and at a command's run), `dir` and `problems` (developer
//! mode's load: the folder and every violation). A caller who may not see server locations gets
//! them without `path`, `dir`, `file` and any path-like string (`plugins/scrub.ts`), so those
//! keys are optional everywhere.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Details;

/// One violation of a validation report (`fin-plugin-api::Invalid`), carried in `errors` or
/// `problems`: its code, message and that code's details; `class` is the server's wire stamp
/// (#323 Task 3b), which reaches nested errors.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ManifestProblem {
    pub code: String,
    pub message: String,
    pub details: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
}

/// `PLUGIN_MANIFEST_INVALID` (8A Tasks 2–3): a manifest or package that breaks a rule, at JSON
/// pointer `path` for `reason` (8H's pack shaders add `stageAbi`, `stageSource`,
/// `stageBinding`, `stagePasses`, `stageTextures`, `stageUniform` and `stageBounds`, and its
/// media files `fileUnreadable`); the rest name what the rule is about. Every key is optional: the
/// host's own refusals (a command's args schema that does not compile, a store folder's manifest
/// gone) carry only some, `fin-node`'s args compile carries none when the schema is not JSON.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PluginManifestInvalid {
    /// A JSON pointer into the manifest (`""`: the manifest itself).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// A package file the rule is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u64>,
    /// A template, alias, command or file command name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The pointer of the name an alias (`aliasCollision`) or a file command (`nameTaken`)
    /// collides with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook: Option<String>,
    /// A message key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// An args or artifact schema's problem: where in the schema (`at`) and which (`problem`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    /// The licence's class (`fin-plugin-api::LicenceClass`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    /// An analyzer's artifact kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feature: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub features: Option<Vec<String>>,
    /// `previewUndeclared`, `previewUnused`, `duplicatePreview`: the contribution kinds (plan 8K).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kinds: Option<Vec<String>>,
    /// A file command's media type that is not in the host's table (`mediaType`) or is listed
    /// twice (`duplicateMediaType`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    /// `hostApiTooLow`: the host API the features need (the lowest one the range admits is
    /// `admits`); a file command's `permissionMissing`: the permission its direction needs
    /// (`project:write`, `project:read` or `net`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub admits: Option<String>,
    /// A font catalog that does not merge: the catalog's rule and the entry it is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<String>,
    /// `metadataMismatch`: the signed field the package disagrees with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    /// `versionMismatch`: the version asked for; the host's refusal: the plugin's version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// The UI contributions' keys (plan 8K Tasks 2–3): the command a binding or tool names
    /// (`commandUnknown`, `argUnknown`, `argPointer`, `fieldKind`, `fieldRange`, `toolGeometry`)
    /// and the argument `pointer`; a live `source` (`liveSource`, `liveSourceUnknown`: as
    /// written, any JSON); a host-context path `value` (`contextPath`); a link's allowed
    /// `origins`; a kernel `param` (`kernelParamTitle`, `kernelParamInput`); a `surface` id
    /// (`surfaceUnknown`); a handle's `shape` (`handleParts`, `shapeTarget`); a `slot` path
    /// (`slotUndeclared`, `foreignSlot`); a tool's `geometry` argument (`toolGeometry`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pointer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origins: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub param: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geometry: Option<String>,
    /// 8K Task 6: a panel's bridge method (`panelMethod`, `panelDoc`), an editor's target
    /// (`editorTarget`) and a panel's or pane's dock zone (`panelPlacement`, `duplicateZone`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone: Option<String>,
    /// A pack shader's problem (8H Task 3: `stageSource`, `stageBinding`) at a 1-based `line`
    /// and `column` of its WGSL `file`, as `naga` reports it; a stage pass's `entry`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<u64>,
    /// Developer mode's `devPublisherRequired`: the id the manifest gives.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problems: Option<Vec<ManifestProblem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub errors: Option<Vec<ManifestProblem>>,
}

impl Details for PluginManifestInvalid {
    const CODE: &'static str = "PLUGIN_MANIFEST_INVALID";
}

/// `PLUGIN_CONTRIBUTION_UNSUPPORTED` (8A Task 3): a contribution `kind` this host does not
/// consume (`hostApi`, and the `feature` id that would), or a code plugin's `models` in
/// developer mode (`plugin`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PluginContributionUnsupported {
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_api: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feature: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problems: Option<Vec<ManifestProblem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub errors: Option<Vec<ManifestProblem>>,
}

impl Details for PluginContributionUnsupported {
    const CODE: &'static str = "PLUGIN_CONTRIBUTION_UNSUPPORTED";
}

/// `PLUGIN_HOST_API` (#428, #742): the package's `hostApi` range (`wanted`) does not admit this
/// `host`'s API, or it requires feature ids the host lacks (`missing`, sorted). Exactly
/// `fin-plugin-api::Incompatible`, with the validator's relay keys.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PluginHostApi {
    pub wanted: String,
    pub host: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problems: Option<Vec<ManifestProblem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub errors: Option<Vec<ManifestProblem>>,
}

impl Details for PluginHostApi {
    const CODE: &'static str = "PLUGIN_HOST_API";
}

/// `PLUGIN_PLATFORM` (#481): the package's `platforms` (sorted, once each; a registry's may hold
/// one this host does not know) do not include this host's `platform`; the host's run of a code
/// plugin with no executable for it names the `plugin` instead of `platforms`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PluginPlatform {
    pub platform: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platforms: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problems: Option<Vec<ManifestProblem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub errors: Option<Vec<ManifestProblem>>,
}

impl Details for PluginPlatform {
    const CODE: &'static str = "PLUGIN_PLATFORM";
}

/// `PLUGIN_NODE_VERSION` (#535): the plugin's Node range (`wanted`) does not admit the `node`
/// this host runs plugins on (`fin-plugin-api::NodeExcluded`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PluginNodeVersion {
    pub wanted: String,
    pub node: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problems: Option<Vec<ManifestProblem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub errors: Option<Vec<ManifestProblem>>,
}

impl Details for PluginNodeVersion {
    const CODE: &'static str = "PLUGIN_NODE_VERSION";
}

/// `MANIFEST_TOO_LARGE` (8A): the manifest is `bytes` long, over `max` (256 KiB).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ManifestTooLarge {
    pub bytes: u64,
    pub max: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problems: Option<Vec<ManifestProblem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub errors: Option<Vec<ManifestProblem>>,
}

impl Details for ManifestTooLarge {
    const CODE: &'static str = "MANIFEST_TOO_LARGE";
}

/// `MODEL_LICENCE_REFUSED` (8C Decision 9): a bundled plugin's `model` is licensed `license`,
/// which is not on the model licence list; `path` points at it in the manifest.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ModelLicenceRefused {
    pub model: String,
    pub license: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problems: Option<Vec<ManifestProblem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub errors: Option<Vec<ManifestProblem>>,
}

impl Details for ModelLicenceRefused {
    const CODE: &'static str = "MODEL_LICENCE_REFUSED";
}

/// `PACKAGE_UNSAFE` (8A Task 2): archive `entry` is unsafe for `reason` (a link, an absolute or
/// escaping name, a device). The entry name can look like a path, so a caller who may not see
/// locations gets it without.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PackageUnsafe {
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<String>,
}

impl Details for PackageUnsafe {
    const CODE: &'static str = "PACKAGE_UNSAFE";
}

/// `PACKAGE_TOO_LARGE` (8A Task 2): the package has `got` of `reason` (bytes, files, …), over
/// its `limit`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PackageTooLarge {
    pub reason: String,
    pub limit: u64,
    pub got: u64,
}

impl Details for PackageTooLarge {
    const CODE: &'static str = "PACKAGE_TOO_LARGE";
}
