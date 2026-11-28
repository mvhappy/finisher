//! The `plugin` and `registry` groups' answers (arch D54 outputs, #325 Task 4d): the server's
//! `plugin.*` and `registry.*` answers as [`super::plugin`] and [`super::registry`] pass them
//! on (`@finisher/contracts`, `plugins.ts` and `plugin-lifecycle.ts`), with what `fin` adds:
//! `plugin search` wraps the listings in `{plugins}`, `plugin ls` adds `REGISTRY_STALE`
//! warnings, and `plugin commands` is `fin`'s own view of `plugin.commands`
//! ([`crate::commands::plugin_cmd`]).
//!
//! What the Rust side computes (listings, package info, registry status, refresh reports) is
//! fin-registry's, mirrored here (fin does not depend on it); fin-plugin-api's types are used
//! as they are. `Value` is left only where the source accepts any value: a refresh warning's
//! `details` (fin-registry's `Warning.details`, a map), a failed refresh's `details`
//! (`FinError.details`, `unknown`).

use std::collections::BTreeMap;

use crate::registry_output::UnixMs;
use fin_plugin_api::{
    FeatureId, Incompatible, Lenient, NodeExcluded, Platform, PlatformExcluded, PluginKind,
    SchemaSubset,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// `fin plugin search`: the newest listing of each plugin the added registries list
/// (`plugin.search`'s `Listing[]`, wrapped).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchOutput {
    pub plugins: Vec<Listing>,
}

/// A plugin in search results: its newest version that is not yanked (fin-registry's
/// `Listing`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Listing {
    pub registry_id: String,
    pub id: String,
    pub latest: String,
    /// Versions offered to new installs (not yanked), oldest first.
    pub versions: Vec<String>,
    pub kind: Lenient<PluginKind>,
    pub license: String,
    /// Why this host would refuse `latest` (`PLUGIN_HOST_API`'s details).
    #[serde(default)]
    pub incompatible: Option<Incompatible>,
    /// Why this host's platform would refuse `latest` (`PLUGIN_PLATFORM`'s details).
    #[serde(default)]
    pub platform_excluded: Option<PlatformExcluded>,
    /// Why this host's Node would refuse `latest` (`PLUGIN_NODE_VERSION`'s details).
    #[serde(default)]
    pub node_excluded: Option<NodeExcluded>,
    /// Why this host cannot use `latest` at all (`PLUGIN_HOST_TOO_OLD`'s `keys`, #652).
    #[serde(default)]
    pub needs_newer_host: Option<NeedsNewerHost>,
}

/// The signed keys this host does not understand (fin-registry's `NeedsNewerHost`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NeedsNewerHost {
    pub keys: Vec<String>,
}

/// `fin plugin info`: what each registry signs about the plugin, and its installed row
/// (`PluginInfoResult`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InfoOutput {
    pub id: String,
    #[serde(default)]
    pub installed: Option<InstalledRow>,
    pub registries: Vec<PluginInfo>,
}

/// Everything one registry signs about a plugin (fin-registry's `PluginInfo`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginInfo {
    pub registry_id: String,
    pub id: String,
    /// Every version, yanked ones included, oldest first.
    pub versions: Vec<VersionInfo>,
    /// In-scope advisories that apply to at least one listed version.
    pub advisories: Vec<SignedAdvisory>,
}

/// One signed version of a plugin (fin-registry's `VersionInfo`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VersionInfo {
    pub version: String,
    pub yanked: bool,
    pub kind: Lenient<PluginKind>,
    pub host_api: String,
    pub platforms: Vec<Lenient<Platform>>,
    pub license: String,
    pub permissions_digest: String,
    pub manifest_sha256: String,
    pub bytes_unpacked: u64,
    /// The signed `requires`, absent for a legacy package.
    #[serde(default)]
    pub requires: Option<Vec<FeatureId>>,
    /// The signed Node range of a node plugin, absent for any other runtime.
    #[serde(default)]
    pub node: Option<String>,
    /// The target name, its signed length and SHA-256.
    pub target: String,
    pub length: u64,
    pub sha256: String,
    /// Set when this host cannot use the version (#652).
    #[serde(default)]
    pub needs_newer_host: Option<NeedsNewerHost>,
}

/// An advisory with the role that signed it (fin-registry's `SignedAdvisory`, which answers
/// as its `AdvisoryAnswer`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SignedAdvisory {
    /// `targets` for registry-wide advisories, else the publisher.
    pub signed_by: String,
    pub id: String,
    pub plugin: String,
    /// A semver range of affected versions.
    pub version_range: String,
    pub severity: Severity,
    pub action: AdvisoryAction,
    pub summary: String,
    #[serde(default)]
    pub url: Option<String>,
}

/// An advisory's severity (fin-registry's `Severity`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Severity {
    Low,
    Medium,
    High,
    Critical,
}

/// What an advisory does (fin-registry's `AdvisoryAction`): `warn` shows it, `disable` revokes
/// the versions on refresh.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum AdvisoryAction {
    Warn,
    Disable,
}

/// `fin plugin ls`: `plugin.list`'s answer (`PluginListSuccess`), and a `REGISTRY_STALE`
/// warning for each installed plugin whose registry's metadata is past its expiry.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LsOutput {
    pub plugins: Vec<InstalledRow>,
    #[serde(default)]
    pub bundled: Option<Bundled>,
    #[serde(default)]
    pub problems: Option<Vec<InstalledProblem>>,
    /// `fin`'s, present when some plugin is stale.
    #[serde(default)]
    pub warnings: Option<Vec<StaleWarning>>,
}

/// An installed plugin (`InstalledRowSchema`, a `plugins` row).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InstalledRow {
    pub id: String,
    pub version: String,
    pub source: PluginSource,
    #[serde(default)]
    pub registry_id: Option<String>,
    pub kind: PluginKind,
    pub enabled: bool,
    pub state: PluginState,
    pub auto_update: bool,
    pub installed_by: String,
    /// Milliseconds since the Unix epoch.
    pub installed_at: UnixMs,
    /// Whole days its registry's metadata is past its expiry; absent while fresh.
    #[serde(default)]
    pub registry_stale_days: Option<u16>,
    /// Why a code plugin does not run (`PLUGIN_CRASH_LOOP`, …).
    #[serde(default)]
    pub problem: Option<String>,
    /// Code plugins in `plugin.list`: whether its processes start confined.
    #[serde(default)]
    pub confined: Option<bool>,
    /// `plugin.list` and `plugin.info`: its crash loops in one project or one library (8J Task
    /// 1); the server-wide one is `state: crashLoop`.
    #[serde(default)]
    pub problems: Option<Vec<CrashLoopProblem>>,
}

/// A crash loop in one project (`projectId`: `plugin enable <id> --project <projectId>` ends
/// it) or one library (`libraryId`: only the server-wide `plugin enable <id>` ends it, and
/// every other loop of the plugin with it) (`CrashLoopProblemSchema`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CrashLoopProblem {
    pub code: CrashLoopCode,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub library_id: Option<String>,
    /// When the loop began, milliseconds since the Unix epoch.
    pub started_at: UnixMs,
}

/// A crash loop's code: `PLUGIN_CRASH_LOOP` alone.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub enum CrashLoopCode {
    #[serde(rename = "PLUGIN_CRASH_LOOP")]
    PluginCrashLoop,
}

/// Where an installed plugin came from (`PluginSourceSchema`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PluginSource {
    Bundled,
    Registry,
    Dev,
}

/// An installed plugin's state (`PluginStateSchema`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PluginState {
    Active,
    Disabled,
    Revoked,
    CrashLoop,
}

/// The plugins that come with the app and how far their integrity is trusted.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Bundled {
    pub integrity: Integrity,
    pub plugins: Vec<BundledPlugin>,
}

/// `hashesOnly` until the app's code signature is verified (`signed`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Integrity {
    HashesOnly,
    Signed,
}

/// A bundled plugin: whether its files match the hashes built into the app (else `code:
/// PLUGIN_BUNDLED_MISMATCH`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BundledPlugin {
    pub id: String,
    pub version: String,
    pub ok: bool,
    #[serde(default)]
    pub code: Option<String>,
}

/// An installed plugin whose contributions are not in use, and why.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InstalledProblem {
    pub id: String,
    pub version: String,
    pub reason: ProblemReason,
    #[serde(default)]
    pub code: Option<String>,
}

/// Why an installed plugin's contributions are left out.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ProblemReason {
    StoreMissing,
    ContentInvalid,
    FontCatalogRejected,
}

/// `REGISTRY_STALE` in the one warning shape (#571): `details` names the plugin, its registry
/// and how many days that registry's metadata is past its expiry.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StaleWarning {
    pub code: String,
    pub message: String,
    pub details: StaleDetails,
    pub fix: String,
}

/// A `REGISTRY_STALE` warning's details.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StaleDetails {
    pub plugin: String,
    #[serde(default)]
    pub registry: Option<String>,
    /// The plugin's `registryStaleDays`.
    pub days: u16,
}

/// `fin plugin suggest`: the recorded suggestion (`PluginSuggestSuccess`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SuggestOutput {
    pub suggestion_id: String,
}

/// `fin plugin install|update`, a person's only: what was done and the row
/// (`PluginInstallSuccess`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InstallOutput {
    pub action: InstallAction,
    pub installed: InstalledRow,
}

/// What an install did (`PluginInstallSuccess.action`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum InstallAction {
    Install,
    Update,
    Downgrade,
}

/// `fin plugin rm` and `fin registry rm`, a person's only (`PluginRemoveSuccess`; `registry.remove`
/// answers the same).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RemoveOutput {
    pub removed: bool,
}

/// `fin plugin enable|disable`, a person's only: the row after the change
/// (`PluginStateSuccess`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StateOutput {
    pub installed: InstalledRow,
}

/// `fin plugin commands [<id>]`: the plugin commands this principal can run, from the server or
/// (offline) the cached list; `plugin` when one plugin's were asked for. `fin help
/// @<pub>/<name>` answers the same entries (`meta_out::PluginHelp`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CommandsOutput {
    pub digest: String,
    pub source: CommandsSource,
    pub commands: Vec<CommandEntry>,
    #[serde(default)]
    pub plugin: Option<String>,
}

/// Where the list came from: the server, or the cache when it is unreachable.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum CommandsSource {
    Server,
    Cache,
}

/// One plugin command as `fin` shows it: fin-plugin-api's `PluginCommandInfo` and the usage
/// line `fin <id> <command> --<arg> <v>…`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CommandEntry {
    /// The registry name, `plugin:<id>/<command>`.
    pub name: String,
    /// The id of the enabled plugin that serves it (`@<pub>/<name>`), and its `version`.
    pub plugin: String,
    pub version: String,
    pub command: String,
    /// Its usage line (`synopsis`, #571).
    pub synopsis: String,
    /// A message key in the plugin's `en` catalogue.
    pub title: String,
    pub writes: bool,
    pub timeout_s: u16,
    pub args: ArgsSchema,
}

/// A plugin command's argument schema: fin-plugin-api's [`SchemaSubset`] (its schema, `type:
/// object`), but refusing a value that is not a JSON object, as that schema says (#571).
/// fin-plugin-api's own type takes any value so its validator can report it.
#[derive(Debug, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ArgsSchema(pub serde_json::Map<String, Value>);

impl JsonSchema for ArgsSchema {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        SchemaSubset::schema_name()
    }
    fn schema_id() -> std::borrow::Cow<'static, str> {
        SchemaSubset::schema_id()
    }
    fn json_schema(g: &mut schemars::SchemaGenerator) -> schemars::Schema {
        SchemaSubset::json_schema(g)
    }
}

/// `fin registry ls`: the added registries and the ones that could not be opened
/// (`RegistryListResult`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RegistryLsOutput {
    pub registries: Vec<RegistryEntry>,
    pub problems: Vec<RegistryProblem>,
}

/// A registry that could not be opened (fin-registry's `RegistryProblem`; the message
/// scrubbed of paths for anyone but a person).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RegistryProblem {
    pub id: String,
    pub code: String,
    pub message: String,
    /// The class the server stamps on the wire from its catalogue (`FinError.class`, #323 Task 3b).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
}

/// `fin registry status` (and `registry add`, a person's only): one registry (`RegistryEntry`:
/// fin-registry's `RegistryStatus` and what the server's database knows of it). `path` is
/// shown to people only.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RegistryEntry {
    pub id: String,
    /// `local`: a folder.
    pub kind: String,
    #[serde(default)]
    pub path: Option<String>,
    pub root_sha256: String,
    /// `relaxed` or `strict`.
    pub freshness: String,
    pub trusted: TrustedVersions,
    pub plugins_total: u32,
    pub advisories_total: u32,
    #[serde(default)]
    pub stale_days: Option<u16>,
    pub max_stale_days: u16,
    /// Seconds since the epoch of the last successful refresh.
    #[serde(default)]
    pub last_refresh_at: Option<UnixMs>,
    pub added_by: String,
    /// Milliseconds since the Unix epoch (0 when unknown).
    pub added_at: UnixMs,
    /// The last refresh this server made of it, whoever asked.
    #[serde(default)]
    pub last_refresh: Option<LastRefresh>,
}

/// The versions of the trusted metadata roles (fin-registry's `TrustedVersions`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TrustedVersions {
    pub root_version: u64,
    #[serde(default)]
    pub timestamp_version: Option<u64>,
    #[serde(default)]
    pub snapshot_version: Option<u64>,
    #[serde(default)]
    pub targets_version: Option<u64>,
}

/// A registry's last refresh by this server (`RegistryEntry.lastRefresh`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LastRefresh {
    /// When it ended, milliseconds since the Unix epoch.
    pub ended_at: UnixMs,
    pub by: String,
    pub by_human: bool,
    pub ok: bool,
    #[serde(default)]
    pub code: Option<String>,
}

/// `fin registry refresh`: each registry's refresh and what it changed in the installed
/// plugins (`RegistryRefreshResult`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RefreshOutput {
    /// A person asked: only then may anything install from what was found.
    pub by_human: bool,
    pub results: Vec<RefreshResult>,
    pub applied: RefreshApplied,
}

/// One registry's refresh, tagged by `kind` (#571 item 31): the registry now and what the
/// refresh found, or why it failed.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum RefreshResult {
    Refreshed(Box<RefreshOk>),
    Failed(RefreshFailed),
}

/// A refresh that verified: the registry's view now (`registryView`: `registry` names a
/// registry by its id elsewhere, #571).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RefreshOk {
    pub id: String,
    pub registry_view: RegistryEntry,
    pub report: RefreshReport,
}

/// A refresh that failed, the error scrubbed of paths for anyone but a person.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RefreshFailed {
    pub id: String,
    pub error: RefreshError,
}

/// Why a refresh failed: an error's `{code, message, details, fix?, class?}`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RefreshError {
    pub code: String,
    pub message: String,
    /// The error's details (`FinError.details`, `unknown`: each code's own).
    #[serde(default)]
    pub details: Option<crate::registry_output::Object>,
    #[serde(default)]
    pub fix: Option<String>,
    /// The class the server stamps on the wire from its catalogue (`FinError.class`, #323 Task 3b).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
}

/// What a refresh found (fin-registry's `RefreshReport`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RefreshReport {
    pub root_version: u64,
    pub timestamp_version: u64,
    pub snapshot_version: u64,
    pub targets_version: u64,
    /// Roots newly trusted by this refresh.
    pub roots_added: u64,
    /// Whether the trusted set changed.
    pub changed: bool,
    #[serde(default)]
    pub stale_days: Option<u16>,
    pub warnings: Vec<RefreshWarning>,
}

/// A refresh warning `{code, message, details}`, e.g. `REGISTRY_STALE {days, maxStaleDays,
/// role}` (fin-registry's `Warning`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RefreshWarning {
    pub code: String,
    pub message: String,
    /// `Warning.details` is a map of any values: each code's own.
    pub details: BTreeMap<String, Value>,
}

/// What the refreshes changed in the installed plugins (`RefreshApplied`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RefreshApplied {
    /// Versions a signed `disable` advisory revoked (#571: `revoked` is a yes/no elsewhere).
    pub revocations: Vec<Revoked>,
    /// Content packs updated automatically (a person's refresh only).
    pub updates: Vec<Updated>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Revoked {
    pub id: String,
    pub version: String,
    pub advisory: String,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Updated {
    pub id: String,
    pub from: String,
    pub to: String,
}

/// `fin registry forget`, a person's only (`registry.forget`'s answer).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ForgetOutput {
    pub forgotten: bool,
}

#[cfg(test)]
#[path = "plugin_out_tests.rs"]
mod tests;
