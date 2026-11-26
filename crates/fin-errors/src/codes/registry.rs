//! The registry feature's error codes (#323): seeded from the old exit tables, with the comments
//! they stood under there; details typed in Task 4d.
//!
//! Most are `fin-registry`'s `TufError`s and `RegistryError`s, relayed unchanged by `fin-node` and
//! the server. A caller who may not see server locations gets them without `path` and any
//! path-like string (`plugins/scrub.ts`), so `path` is optional everywhere.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Class::*;
use crate::{Details, Entry};

const F: &str = "registry";

pub const CODES: &[Entry] = &[
    // Plugin registries (sub-project 8A Task 9a, spec §13): a person must look. The root is not
    // the pinned one, or signed metadata did not verify (`TUF_*`: signatures, thresholds,
    // rollback, expiry beyond `maxStaleDays`, delegations, a target that is not what was signed).
    Entry::typed::<RegistryUntrusted>(F, Denied),
    Entry::typed::<TufSignature>(F, Denied),
    Entry::typed::<TufThreshold>(F, Denied),
    Entry::typed::<TufRollback>(F, Denied),
    Entry::typed::<TufExpired>(F, Denied),
    Entry::typed::<TufDelegation>(F, Denied),
    Entry::typed::<TufTargetMismatch>(F, Denied),
    // Registries and plugins (sub-project 8A Task 9a): no such registry or plugin; a registry
    // whose metadata does not parse, breaks a size cap or the layout (`details.reason`).
    Entry::typed::<RegistryNotFound>(F, Validation),
    Entry::typed::<RegistryInvalid>(F, Validation),
    // A registry with this id exists (8A Task 9a).
    Entry::typed::<RegistryExists>(F, Conflict),
    Entry::typed::<RegistryAmbiguous>(F, Usage),
    // A registry folder that cannot be read; the clock is more than a day before the last
    // refresh (`fix`: set the clock, then refresh) (8A Task 9a). `REGISTRY_STALE` is a warning.
    Entry::typed::<RegistryUnreachable>(F, Unavailable),
    // `REGISTRY_STALE` (a warning in `plugin ls`); a disabled plugin; a code plugin with no
    // runtime yet; too many open plans or suggestions for this principal (8A Tasks 9b, 12a):
    // wait, then retry.
    Entry::typed::<RegistryStale>(F, Unavailable),
];

/// `REGISTRY_UNTRUSTED`: the root's SHA-256 is `got`, not the pinned `expected`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RegistryUntrusted {
    pub expected: String,
    pub got: String,
}

impl Details for RegistryUntrusted {
    const CODE: &'static str = "REGISTRY_UNTRUSTED";
}

/// `TUF_SIGNATURE`: `role`'s metadata has no valid signature.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TufSignature {
    pub role: String,
}

impl Details for TufSignature {
    const CODE: &'static str = "TUF_SIGNATURE";
}

/// `TUF_THRESHOLD`: `role` has `valid` valid signatures, `threshold` needed.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TufThreshold {
    pub role: String,
    pub threshold: u64,
    pub valid: u64,
}

impl Details for TufThreshold {
    const CODE: &'static str = "TUF_THRESHOLD";
}

/// `TUF_ROLLBACK`: `role`'s version `got` is older than the `trusted` one, or not the one its
/// parent names (`reason: mixAndMatch`); a role the snapshot no longer lists (`reason:
/// roleMissing`, no versions).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TufRollback {
    pub role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trusted: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub got: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl Details for TufRollback {
    const CODE: &'static str = "TUF_ROLLBACK";
}

/// `TUF_EXPIRED`: `role`'s metadata expired; past the freshness policy, `days` ago (and
/// `maxStaleDays`, the relaxed policy's allowance).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TufExpired {
    pub role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub days: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_stale_days: Option<u64>,
}

impl Details for TufExpired {
    const CODE: &'static str = "TUF_EXPIRED";
}

/// `TUF_DELEGATION`: delegated `role` breaks the registry's delegation rules, or lists `target`
/// outside its path.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TufDelegation {
    pub role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
}

impl Details for TufDelegation {
    const CODE: &'static str = "TUF_DELEGATION";
}

/// `TUF_TARGET_MISMATCH`: `target` (a metadata file of `role` when the transport found it)
/// does not match its signed `reason` (`hash`, `length`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TufTargetMismatch {
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
}

impl Details for TufTargetMismatch {
    const CODE: &'static str = "TUF_TARGET_MISMATCH";
}

/// `REGISTRY_NOT_FOUND`: no registry `id`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RegistryNotFound {
    pub id: String,
}

impl Details for RegistryNotFound {
    const CODE: &'static str = "REGISTRY_NOT_FOUND";
}

/// `REGISTRY_INVALID`: a registry whose metadata or files break a rule, by `reason` (`parse`
/// of `role`, `tooLarge` over `max` at `path`, `tooManyRoots`, `tooManyDelegations`, `badPath`,
/// `layout`, `custom` and `package` of `target`, `advisories` of `target` and its `field`,
/// `config`, `freshness`, `id`, `noRoot`, `rootSha256`, `trustStore`, `inUse` by registry `id`,
/// …). Every key is optional: `registry.list` names a registry it cannot open with
/// `{id, code, message}` only, which reads as `{}`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RegistryInvalid {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// The advisory's field; `null` when the file does not parse.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

impl Details for RegistryInvalid {
    const CODE: &'static str = "REGISTRY_INVALID";
}

/// `REGISTRY_EXISTS`: a registry `id` is added already; the editor's folder holds one (`{}`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RegistryExists {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

impl Details for RegistryExists {
    const CODE: &'static str = "REGISTRY_EXISTS";
}

/// `REGISTRY_AMBIGUOUS`: several `registries` list plugin `id`, or the `registry` it was
/// installed from has another root now (`reason: rootChanged`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RegistryAmbiguous {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registries: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registry: Option<String>,
}

impl Details for RegistryAmbiguous {
    const CODE: &'static str = "REGISTRY_AMBIGUOUS";
}

/// `REGISTRY_UNREACHABLE`: the registry's file `path` is missing (`reason: notFound`) or
/// cannot be read (`reason`: the transport's words).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RegistryUnreachable {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The role being fetched, when a transport error is wrapped in a TUF one
    /// (`fin-registry` `tuf/error.rs` adds it to whatever the inner error maps to).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl Details for RegistryUnreachable {
    const CODE: &'static str = "REGISTRY_UNREACHABLE";
}

/// `REGISTRY_STALE` (a warning): `role`'s metadata expired `days` ago, within the relaxed
/// policy's `maxStaleDays`; in `fin plugin ls`, `plugin`'s `registry` is `days` past its expiry.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RegistryStale {
    pub days: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_stale_days: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registry: Option<String>,
}

impl Details for RegistryStale {
    const CODE: &'static str = "REGISTRY_STALE";
}
