//! The plan's types (spec §5.4), generated into `@finisher/core-types` by `export_schema`.

use fin_plugin_api::{
    Invalid, LicenceClass, Manifest, Permission, PermissionDiff, PluginKind, Risk,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// What a person approves: made by [`super::make_plan`], kept in `staging/<planId>/plan.json`
/// beside the staged tree, committed by [`crate::store::Store::commit`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InstallPlan {
    pub plan_id: String,
    /// BLAKE3 (hex) of the plan's canonical JSON with `digest` empty ([`super::plan_digest`]):
    /// it binds the permissions, risks, licence and the staged tree hash.
    pub digest: String,
    pub plugin: PlanPlugin,
    pub source: PlanSource,
    pub action: PlanAction,
    /// The installed version an update or downgrade replaces.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// Every permission of the new version with its risk, in manifest order.
    pub permissions: Vec<PlannedPermission>,
    // Against the installed version's grants (everything is `added` for a first install).
    // Not a doc comment: it would become `PermissionDiff`'s description in TypeScript.
    pub diff: PermissionDiff,
    pub risk: Risk,
    pub licence: PlanLicence,
    /// Unpacked bytes.
    pub bytes: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<PlanModel>,
    /// `thirdPartyCode` first when present (spec §3.1), then the others.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<PlanWarning>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registry_stale_days: Option<u16>,
    /// The package contributes agent-facing content (spec §4.2): an update of it never
    /// installs without a person's approval (§5.3).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub agent_facing: bool,
    /// The package contributes behaviour-changing content (fc §4.7 rule 1: profiles,
    /// suggestions, ui.keymaps, qaProfiles, workflows): an update of it never installs
    /// without a person's approval, as for [`Self::agent_facing`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub behaviour_changing: bool,
    /// Workflows added, changed or removed compared with the installed version (fc §3.9,
    /// §4.7): absent when there is no workflow difference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow_diff: Option<WorkflowDiff>,
    /// "Agents may call this plugin unasked" (8J Task 2): present when the new version holds
    /// `net` or `secrets`. Not part of the digest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_access: Option<super::AgentAccess>,
    /// What the package's roles, saved prompts and skills say and let an agent do (8J Task 14),
    /// with the text diff of every agent-facing file on an update. Absent when the package
    /// contributes none and an update removes none. Part of the digest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_content: Option<super::AgentContent>,
    /// `package::tree_hash` of the staged tree; re-checked at commit.
    pub tree_hash: String,
    /// The signed target's SHA-256, for registry plans.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_sha256: Option<String>,
    /// Unix ms.
    pub expires_at: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlanPlugin {
    pub id: String,
    pub version: String,
    pub kind: PluginKind,
    /// The id's name until manifests carry a display name.
    pub display_name: String,
    /// The manifest's publisher name (shown to people, never journaled).
    pub publisher: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum SourceKind {
    Bundled,
    Registry,
    Dev,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlanSource {
    pub kind: SourceKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registry_id: Option<String>,
    /// The pinned root (SHA-256) of the registry a plan with a copyleft codec backend came
    /// from (plan 8H Task 27): the commit installs only while that same registry is added under
    /// `registryId`, not one removed since or another added under the id. Absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registry_root_sha256: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PlanAction {
    Install,
    Update,
    Downgrade,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlannedPermission {
    pub permission: Permission,
    /// Within the whole set (combinations count, spec §4.3).
    pub risk: Risk,
}

/// Workflows added, changed or removed compared with the installed version (fc §3.9, §4.7;
/// plan 8L Task 11): each list holds sorted workflow names, and `installed_unknown` is true when
/// the installed manifest could not be read to compare against (fail closed).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowDiff {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub added: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changed: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<String>,
    /// True when the installed manifest could not be read to compare workflows (fail closed:
    /// holds auto-update and warns in the rendered plan).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub installed_unknown: bool,
}

impl WorkflowDiff {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty()
            && self.changed.is_empty()
            && self.removed.is_empty()
            && !self.installed_unknown
    }
}

/// The manifest's licence, and its codec backends' own (plan 8H Task 27). `class` is the
/// manifest's, raised to `copyleft` when a backend's licence is held to the copyleft rules
/// (`fin_plugin_api::licence::codec_needs_copyleft_rules`), so approving needs the copyleft
/// acknowledgement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlanLicence {
    pub spdx: String,
    pub class: LicenceClass,
    /// Each codec backend's licence, in manifest order; absent when there is none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub backends: Vec<PlanBackendLicence>,
}

/// A codec backend's licence, classed by its worst term (`classify_worst`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlanBackendLicence {
    pub id: String,
    pub spdx: String,
    pub class: LicenceClass,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlanModel {
    pub id: String,
    pub bytes: u64,
    pub licence: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<String>,
}

/// A warning shown with the plan: `thirdPartyCode {confined}`, `yanked`, `advisory` (from the
/// registry), `lookalikeId {similar}`, `copyleft {spdx, class, backends?}` (`backends`: the codec
/// backends held to the copyleft rules, each `{id, spdx, class}`, 8H Task 27), `licenceUnknown {spdx}`,
/// `modelLicence {model, license}` (a model off pl §18.2's list),
/// `registryStale {days}`, `commandsRemoved {names}` (a command spelling the installed version
/// runs that the planned one neither names nor lists as an alias, #550), `commandsRetired
/// {names}` (one the planned version lists as a retired alias: it stops running), `previewApi
/// {kinds}` (the preview contribution kinds it contributes, which the host may change in a
/// minor, fc §3.14), `lowContrast {theme, roles, pairs}` (a theme whose resolved tokens fall
/// below WCAG AA, fc §5.6; `pairs` lists each failing `{role, against, ratio, required}`),
/// `uiOnlySole {command}` (a `ui`-only command when the manifest exposes no
/// analyzer, slot or agent-callable read command, fc §5.15), `blockingHooks {handlers}` (each
/// handler that can refuse an action, `[{event, handler, onTimeout}]`, with the policy a failure
/// follows: `block` or `allow`, fc §4.6, §9) and `addsAgentContext {events}` (the events whose
/// handlers may answer `context`, which the host puts in front of an agent, fc §6.3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlanWarning {
    pub code: String,
    #[serde(default)]
    pub details: Map<String, Value>,
}

impl PlanWarning {
    pub fn new(code: &str, details: Value) -> PlanWarning {
        let details = match details {
            Value::Object(m) => m,
            _ => Map::new(),
        };
        PlanWarning {
            code: code.into(),
            details,
        }
    }
}

/// The installed version a plan is made against (from `control.db` in `finisherd`), and what a
/// commit returns.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InstalledPlugin {
    pub id: String,
    pub version: String,
    pub kind: PluginKind,
    pub source: SourceKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registry_id: Option<String>,
    /// The granted permissions.
    #[serde(default)]
    pub permissions: Vec<Permission>,
    pub tree_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_sha256: Option<String>,
    /// The package directory, relative to `<server-data>/plugins` (`/`-separated).
    pub dir: String,
    /// The installed version's command spellings that run today, its current names and live
    /// aliases (#550), bare (`tidy`, not `plugin:<id>/tidy`): a plan's `commandsRemoved` names
    /// those the planned version lacks and `commandsRetired` those it retires. Empty in what a commit
    /// returns.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<String>,
    /// Whether the commit that returned it created its store directory: `false` when a
    /// verified copy of the same tree was already there (a reinstall, a refill, a tree kept
    /// for a pin), which a rollback of that commit must leave. `false` outside a commit.
    #[serde(default)]
    pub created: bool,
}

/// What a person accepted with an approval, beyond the permissions (spec §5.3).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Accept {
    #[serde(default)]
    pub copyleft: bool,
    #[serde(default)]
    pub third_party_code: bool,
}

/// `validateManifest`: the manifest when valid, else every violation.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ValidationReport {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub manifest: Option<Manifest>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<Invalid>,
}
