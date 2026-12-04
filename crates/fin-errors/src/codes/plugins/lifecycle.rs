//! The details of the plugins feature's lifecycle and runtime codes (#323 Task 4d): plans,
//! installs, the plugin host's refusals to run a plugin, and the per-principal caps.
//!
//! The plugin's id is `id` where the lifecycle names the plugin a request asked for and `plugin`
//! where the host names the plugin a job or process runs; both are kept as raised. A plugin RPC's
//! error reaches a caller who may not see server locations without `path`, `dir`, `file` and any
//! path-like string (`plugins/scrub.ts`), so those keys are optional.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Details;

/// `PLUGIN_REVOKED` (8A Task 9b): a version a signed advisory revoked (`id`, `version`), or a
/// running plugin stopped for it (`plugin`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PluginRevoked {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

impl Details for PluginRevoked {
    const CODE: &'static str = "PLUGIN_REVOKED";
}

/// `PLUGIN_BUNDLED_MISMATCH` (8A Task 12c): a bundled plugin's files are not what the app was
/// built with (`reason: treeHash`, at staging), or the bundled `id`'s `version` was revoked for
/// it (a content read).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PluginBundledMismatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

impl Details for PluginBundledMismatch {
    const CODE: &'static str = "PLUGIN_BUNDLED_MISMATCH";
}

/// `COPYLEFT_NOT_ACCEPTED` (8A Task 9b): a plan approved without accepting its copyleft
/// licence (`spdx`): the manifest's own, or (plan 8H Task 27) the codec `backend` whose licence
/// made the plan copyleft.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CopyleftNotAccepted {
    pub spdx: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend: Option<String>,
}

impl Details for CopyleftNotAccepted {
    const CODE: &'static str = "COPYLEFT_NOT_ACCEPTED";
}

/// `THIRD_PARTY_CODE_NOT_ACCEPTED` (8A Task 9b): a plan of third-party code that runs
/// unconfined (`confined: false`) approved without accepting it.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ThirdPartyCodeNotAccepted {
    pub confined: bool,
}

impl Details for ThirdPartyCodeNotAccepted {
    const CODE: &'static str = "THIRD_PARTY_CODE_NOT_ACCEPTED";
}

/// `PLUGIN_NOT_FOUND`: no such plugin, version, command or package. A registry lists no `id`
/// (`version`) in `registryId`, or no trusted `target`; a request names no plugin (`reason`:
/// `noVia`, `noVersion`, `pluginId`, `notBundled`, or a plugin id's parse error); a plugin's
/// folder or store package is gone (`plugin`, `reason`: `devDir`, `storeDir`, `manifest`; `path`
/// for developer mode); a job names a `version` that is not the `installed` one; a command
/// `name` no enabled plugin serves (`fin` adds the commands or plugin ids `available`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PluginNotFound {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registry_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub available: Option<Vec<String>>,
    /// Relayed when a job ends with this code (its id, the asset it stood on, the fix).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for PluginNotFound {
    const CODE: &'static str = "PLUGIN_NOT_FOUND";
}

/// `PLUGIN_TX_INVALID` (sp8b Task 9): the transaction command `name` returned is refused, with
/// fin-core's refusals as `problems` (each an error: `{code, message, details}`); inside them,
/// fin-core's own `PLUGIN_TX_INVALID` names the `reason` (`absolutePath`, `readOnlyCommand`) and
/// the `op` index, never the path.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PluginTxInvalid {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problems: Option<Vec<TxProblem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub op: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

/// One of fin-core's refusals of a plugin's transaction: an error, `{code, message, details,
/// fix?, class?}` (`class`: the server's wire stamp, #323 Task 3b, which reaches nested errors).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TxProblem {
    pub code: String,
    pub message: String,
    #[serde(default)]
    pub details: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
}

impl Details for PluginTxInvalid {
    const CODE: &'static str = "PLUGIN_TX_INVALID";
}

/// `PLAN_EXPIRED` (8A Task 9b): `reason` `missing` (gone, used or never made), `expired` (at
/// `expiresAt`, Unix ms) or `beforeStart` (made before the server started).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PlanExpired {
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<i64>,
}

impl Details for PlanExpired {
    const CODE: &'static str = "PLAN_EXPIRED";
}

/// `PLUGIN_NOT_INSTALLED` (8A Task 9b): nothing installed under `id`, or a removal or content
/// read whose `reason` (`id`, `version`, `dir`) does not name an installed package.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PluginNotInstalled {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl Details for PluginNotInstalled {
    const CODE: &'static str = "PLUGIN_NOT_INSTALLED";
}

/// `PLUGIN_ALREADY_INSTALLED` (8A Task 9b): the plan's `version` is the `installed` one, or an
/// update was not asked for; a bundled `id` installed from elsewhere; a refill whose registry
/// package changed (`reason: treeChanged`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PluginAlreadyInstalled {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl Details for PluginAlreadyInstalled {
    const CODE: &'static str = "PLUGIN_ALREADY_INSTALLED";
}

/// `PLUGIN_DOWNGRADE_REFUSED` (8A Task 9b): `version` is older than the `installed` one and
/// the downgrade was not allowed for that exact version; a downgrade of `id` that names no
/// version (`reason: noVersion`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PluginDowngradeRefused {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl Details for PluginDowngradeRefused {
    const CODE: &'static str = "PLUGIN_DOWNGRADE_REFUSED";
}

/// `PLUGIN_BUNDLED` (8A Task 9b): bundled plugin `id` updates with the app and cannot be
/// removed.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PluginBundled {
    pub id: String,
}

impl Details for PluginBundled {
    const CODE: &'static str = "PLUGIN_BUNDLED";
}

/// `PLUGIN_DISABLED`: plugin `id` (a content read) or `plugin` (a run) is disabled.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PluginDisabled {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
}

impl Details for PluginDisabled {
    const CODE: &'static str = "PLUGIN_DISABLED";
}

/// Which term of per-project enablement (fc §4.6) keeps plugin `plugin` out of a project, in the
/// order they are checked: the server's switch, `managed`, the active profile's lists,
/// `finisher.customise.json`, the person's own `plugin.project.set`.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum PluginNotEnabledBy {
    Server,
    Managed,
    Profile,
    ProjectFile,
    Person,
}

/// `PLUGIN_NOT_ENABLED_FOR_PROJECT` (fc §4.6, 8I Task 4): a call to a command, surface or content
/// of `plugin` in project `projectId`, where `by` does not enable it (the first term, in the
/// order of [`PluginNotEnabledBy`], that narrows it out); pins and renders are untouched. A call
/// that names no project has no `projectId`: only `managed` narrows it (8I Task 11b). `kind`: the
/// contribution kind `managed` forbids, served from no pack (8I Task 11c).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PluginNotEnabledForProject {
    pub plugin: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    pub by: PluginNotEnabledBy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

impl Details for PluginNotEnabledForProject {
    const CODE: &'static str = "PLUGIN_NOT_ENABLED_FOR_PROJECT";
}

/// `PLUGIN_RUNTIME_UNAVAILABLE`: no runtime for this plugin here. A code plugin (`id`, `kind:
/// code`) on a server without one; a plugin that is not a code plugin or names a `runtime` this
/// host does not run (`plugin`, `reason: notCode`); a folder `path` Node's permission flags
/// cannot take (`reason: pathCharacter`, `runtime: node`); a retired process holding its
/// temporary directory (`reason: tmpInUse`); a server that serves no plugin calls (`method`) or
/// commands (`{}`). `fin-plugin test` adds why it cannot start one (`reason`, `need`, `exec`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PluginRuntimeUnavailable {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The manifest's runtime type; `null` when it names none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub need: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exec: Option<String>,
    /// Relayed when a job ends with this code (its id, the asset it stood on, the fix).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for PluginRuntimeUnavailable {
    const CODE: &'static str = "PLUGIN_RUNTIME_UNAVAILABLE";
}

/// `PLUGIN_CRASH_LOOP` (sp8b Tasks 4, 5; 8J Task 1): `plugin` crashed three times in ten
/// minutes and is stopped until a person enables it: on the whole server, or, when the error
/// names one, in the project `projectId` or for the library `libraryId` alone.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PluginCrashLoop {
    pub plugin: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library_id: Option<String>,
}

impl Details for PluginCrashLoop {
    const CODE: &'static str = "PLUGIN_CRASH_LOOP";
}

/// `PLUGIN_AUTHORITY_RETIRED` (sp8b Task 7): always `retryable: true`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PluginAuthorityRetired {
    pub retryable: bool,
}

impl Details for PluginAuthorityRetired {
    const CODE: &'static str = "PLUGIN_AUTHORITY_RETIRED";
}

/// `TOO_MANY_PLANS` (8A Task 9b): the principal's kind may hold `limit` open plans.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TooManyPlans {
    pub limit: u64,
}

impl Details for TooManyPlans {
    const CODE: &'static str = "TOO_MANY_PLANS";
}

/// `TOO_MANY_SUGGESTIONS` (8A Task 12a): the principal's kind may hold `limit` suggestions per
/// project.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TooManySuggestions {
    pub limit: u64,
}

impl Details for TooManySuggestions {
    const CODE: &'static str = "TOO_MANY_SUGGESTIONS";
}

/// `PLAN_MISMATCH`: what was planned is not what is there now. Raised by two families:
///
/// - **Plugins** (8A Task 9b): the plan's `digest` or `registry`, or the `installed` version
///   or grants (a font catalog id taken since: `field: catalogIds`, its `rule`, the `entry`),
///   changed since the plan (`fin-registry`'s `plan` and tree checks too).
/// - **Media** (host and worker disagree): a plan sample's `hash` or `malformed` hash, or none
///   (`noSample`, `extraSample`) at `at` / output `frame` (`want` the host's, `got` the
///   worker's; `what: audio` for an export's audio plan; `what: factsDigest` for an export's
///   facts); a cache `cacheKey` (`expected` the host's `key`, the worker's `decoderClass`,
///   `layout`, `audio`, `audioDecoder`, `audioClass`; `key` and `got` at a commit) or
///   `cacheEntry` (`file`); a frame feed's `frames` (`planned` against the sample `table`'s
///   count) or `display`, thumbnails' `sprites` (`expected` and `found`); a render manifest's
///   `proxyInRender` (`assets`); `encoderQuality` (`backend`, `checkVersion`,
///   `workerCheckVersion`, `stale`; or `pool: hwenc`); a caption's `glyphs` (`layout: null`, the
///   `words` counts `{layout, shaped, plan}`, a `word`'s `plan` and `shaped` boxes `{line, x,
///   width}`, or a `font` file's SHA-256 and `face`); an export file's `exportReport` (`what`
///   differs: `expected`, `actual`; a container over the check's sample limit copies
///   `MEDIA_LIMIT`'s `limit`, `max`, `value`).
///
/// `expected`, `actual` and `found` are JSON values: their type is the fact's (`what` or
/// `reason` says which): a key, a digest or a class as text, a count as a number, a size as
/// `{width, height}`, an export fact as its report gives it. `audio` is the proxy's source
/// audio (`none`, `unavailable` or `{decoded: <class>}`). The relays: a worker's `fix`
/// (`job_error`), `retryable: true` from a preview frame's re-plan (`media/preview-frames.ts`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PlanMismatch {
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub what: Option<String>,
    /// A rational time, as text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub want: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub got: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assets: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub found: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decoder_class: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_decoder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_class: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check_version: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worker_check_version: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stale: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pool: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planned: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub word: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shaped: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retryable: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
}

impl Details for PlanMismatch {
    const CODE: &'static str = "PLAN_MISMATCH";
}
