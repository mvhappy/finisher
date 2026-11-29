//! The auth feature's error codes (#323): seeded from the old exit tables, with the comments
//! they stood under there; details typed in Task 4e. The chain's refusals (`chain/fixes.ts`)
//! name the RPC `tag`; a store guard's (`fin-store` `guard.rs`) and `fin`'s own name no tag.
//! No row carries a secret: a credential is named by its id (`kind:id`), never its key.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Class::*;
use crate::{Details, Entry};

const F: &str = "auth";

pub const CODES: &[Entry] = &[
    Entry::typed::<Unauthenticated>(F, Denied),
    Entry::typed::<ServerUntrusted>(F, Denied),
    Entry::typed::<ScopeDenied>(F, Denied),
    Entry::typed::<HumanOnly>(F, Denied),
    Entry::typed::<PathNotAllowed>(F, Denied),
    Entry::typed::<BranchProtected>(F, Denied),
    Entry::typed::<BranchNotAllowed>(F, Denied),
    Entry::typed::<CredentialRevoked>(F, Denied),
    // A credential that expired (review of 5A Tasks 8–9, L4): the server proved itself, then
    // refused it; only the owner can mint a new one.
    Entry::typed::<CredentialExpired>(F, Denied),
    Entry::typed::<ApprovalRequired>(F, Denied),
    // The server holds all the live agent and MCP credentials it keeps (5A Task 9, L4): a
    // conflict of the server's state, not exit 5; revoke some, then mint again.
    Entry::typed::<CredentialLimit>(F, Conflict),
    Entry::typed::<ConsentUiOnly>(F, Usage),
];

/// `UNAUTHENTICATED`: why (`reason`: the handshake's `noProof`, `badProof` …; the console's
/// `noCredential`; `fin`'s `noCredential` and `credentialUnusable` with the `endpoint`, or
/// `credentialUnsafe` with the file's `path`, its `problem` and its `mode` (Unix) or the
/// DACL's `acl` problems (Windows)).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Unauthenticated {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// The DACL's problems, as SIDs (Windows).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acl: Option<Value>,
}

impl Details for Unauthenticated {
    const CODE: &'static str = "UNAUTHENTICATED";
}

/// `SERVER_UNTRUSTED`: why the server's proof did not hold, and (from `fin`) the endpoint.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ServerUntrusted {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
}

impl Details for ServerUntrusted {
    const CODE: &'static str = "SERVER_UNTRUSTED";
}

/// `SCOPE_DENIED`: the RPC `tag`, the `scopes` it needed that the credential lacks (empty when
/// the refusal is not a missing scope), the `principal` kind, and `reason` (`principalKind`
/// with the kinds `allowed`, `reach`, `evalTag`, `noSession`, `agentSession`, a rollback's or
/// resume's own reasons, a resume's `statusReason`, `serverDefaultKey`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ScopeDenied {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scopes: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub principal: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_reason: Option<String>,
}

impl Details for ScopeDenied {
    const CODE: &'static str = "SCOPE_DENIED";
}

/// `HUMAN_ONLY`: the RPC `tag`, the human-only `scope` it needed, the `principal` kind, `where`
/// a person does it, and `reason` (`agentProcess` with the agent `session` or the `cause` it
/// could not be cleared; a plugin plan's `downgrade`, `approver`, `planMaker`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct HumanOnly {
    pub tag: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    pub principal: String,
    #[serde(rename = "where")]
    pub where_: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
}

impl Details for HumanOnly {
    const CODE: &'static str = "HUMAN_ONLY";
}

/// `PATH_NOT_ALLOWED`: the `path` as sent (never where a link leads; dropped for a plugin
/// caller, `plugins/scrub.ts`), the folder it had to be in (`root`, `null` when none), the RPC
/// `tag`, and `reason` (`linkOutside`, `symlink`, `notAFolder`, `projectReplaced`,
/// `workspaceLink`, `noFreeName` with the names `tried`, `stream`, `trailingDot`, the session
/// workspace's host-written `plugin-data/` folder's `hostWritten` …; the ACL broker's
/// `aclProtected` with `why`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PathNotAllowed {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tried: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    /// `fin`'s batch and apply relays (`builder.rs` `at_line`, `apply.rs` `at_edit`): the batch line or spec edit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<u64>,
}

impl Details for PathNotAllowed {
    const CODE: &'static str = "PATH_NOT_ALLOWED";
}

/// `BRANCH_PROTECTED`: the branch (its id; the store's guard adds its `name`), and the chain's
/// RPC `tag`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct BranchProtected {
    pub branch: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    /// The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for BranchProtected {
    const CODE: &'static str = "BRANCH_PROTECTED";
}

/// `BRANCH_NOT_ALLOWED`: as `BRANCH_PROTECTED`, for a branch outside the credential's list.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct BranchNotAllowed {
    pub branch: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    /// The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for BranchNotAllowed {
    const CODE: &'static str = "BRANCH_NOT_ALLOWED";
}

/// `CREDENTIAL_REVOKED`: the credential's `id`, or a job's caller as `kind:id` (`credential`),
/// or the `principal` kind a plugin acts for; none from the store's guard or the handshake.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CredentialRevoked {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub principal: Option<String>,
    /// The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for CredentialRevoked {
    const CODE: &'static str = "CREDENTIAL_REVOKED";
}

/// `CREDENTIAL_EXPIRED`: the credential's (or agent session's) `id`; none from the handshake.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CredentialExpired {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

impl Details for CredentialExpired {
    const CODE: &'static str = "CREDENTIAL_EXPIRED";
}

/// `APPROVAL_REQUIRED`: the RPC `tag`, the approval a person answers, and why it is asked.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ApprovalRequired {
    pub tag: String,
    pub approval_id: String,
    pub reason: String,
}

impl Details for ApprovalRequired {
    const CODE: &'static str = "APPROVAL_REQUIRED";
}

/// `CREDENTIAL_LIMIT`: the most live credentials the server keeps.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CredentialLimit {
    pub max: u64,
}

impl Details for CredentialLimit {
    const CODE: &'static str = "CREDENTIAL_LIMIT";
}

/// `CONSENT_UI_ONLY`: the RPC `tag`, the consent `purpose` and `value` refused, the `principal`
/// kind and `where` a person answers it (`app`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ConsentUiOnly {
    pub tag: String,
    pub purpose: String,
    pub value: String,
    pub principal: String,
    #[serde(rename = "where")]
    pub where_: String,
}

impl Details for ConsentUiOnly {
    const CODE: &'static str = "CONSENT_UI_ONLY";
}
