//! The details of the server feature's host codes (#323 Task 4e): its data folder, pipes and
//! sockets, secrets, settings, journal and fonts. `fin-node` raises most of them; a code it
//! raises without details (`CoreError::new`) sends `{}`, so a field it omits is optional.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Details;

/// `SERVER_DATA_UNSAFE`: the folder (`path`; the start checks name none for a symlink, a file
/// or another owner), an I/O `cause`, or the DACL's `problems` (Windows).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ServerDataUnsafe {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problems: Option<Vec<String>>,
}

impl Details for ServerDataUnsafe {
    const CODE: &'static str = "SERVER_DATA_UNSAFE";
}

/// `SERVER_DATA_NOT_LOCAL`: the folder, where it resolves, its filesystem, and the variable
/// that allows it anyway.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ServerDataNotLocal {
    pub path: String,
    pub resolved: String,
    pub filesystem: String,
    #[serde(rename = "override")]
    pub override_: String,
    /// The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for ServerDataNotLocal {
    const CODE: &'static str = "SERVER_DATA_NOT_LOCAL";
}

/// `ALREADY_EXISTS`: the path a file or link is already at (`problems`: fin-node's private file).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AlreadyExists {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problems: Option<Vec<String>>,
    /// The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for AlreadyExists {
    const CODE: &'static str = "ALREADY_EXISTS";
}

/// `SECRET_NOT_FOUND`: the key's id.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SecretNotFound {
    pub id: String,
}

impl Details for SecretNotFound {
    const CODE: &'static str = "SECRET_NOT_FOUND";
}

/// `SECRET_INVALID`: the field refused (`key`, `label`, `projectId`, `value`). Never the value.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SecretInvalid {
    pub field: String,
}

impl Details for SecretInvalid {
    const CODE: &'static str = "SECRET_INVALID";
}

/// `SECRET_CORRUPT`: the entry that does not open (`id`, `null` when it names none that is
/// text), a vault file's `name`, or `reason: identityNotAKey`; none for a store that does not
/// parse.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SecretCorrupt {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl Details for SecretCorrupt {
    const CODE: &'static str = "SECRET_CORRUPT";
}

/// `SECRET_STORE_UNSAFE`: `what` is not private (`dir`, `file`), with the DACL's `problems`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SecretStoreUnsafe {
    pub what: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problems: Option<Vec<String>>,
}

impl Details for SecretStoreUnsafe {
    const CODE: &'static str = "SECRET_STORE_UNSAFE";
}

/// `EVENT_KIND_UNKNOWN`: the kind and its version (`kv`) asked for.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct EventKindUnknown {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kv: Option<u64>,
    /// The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for EventKindUnknown {
    const CODE: &'static str = "EVENT_KIND_UNKNOWN";
}

/// `EVENT_INVALID`: the kind (`kv` its version), and the `source` it may not come from.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct EventInvalid {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kv: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for EventInvalid {
    const CODE: &'static str = "EVENT_INVALID";
}

/// `EVENT_TOO_LARGE`: the kind, and (the journal's) the payload's `bytes`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct EventTooLarge {
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
}

impl Details for EventTooLarge {
    const CODE: &'static str = "EVENT_TOO_LARGE";
}

/// `SERVER_RUNNING`: the lock file another server holds (none from the transport).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ServerRunning {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

impl Details for ServerRunning {
    const CODE: &'static str = "SERVER_RUNNING";
}

/// `SERVER_START_FAILED`: the lock file or pipe that could not be made, and the `cause` (an I/O
/// error kind, a Node error's code or name).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ServerStartFailed {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pipe: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
}

impl Details for ServerStartFailed {
    const CODE: &'static str = "SERVER_START_FAILED";
}

/// `CONTROL_DB_BUSY`: the lock's message (`cause`), or the agent session whose write waited.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ControlDbBusy {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}

impl Details for ControlDbBusy {
    const CODE: &'static str = "CONTROL_DB_BUSY";
}

/// `CONTROL_DB_TOO_NEW`: the migration chains this build cannot read, or a schema's `cause`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ControlDbTooNew {
    /// `[{chain, minReaderVersion, readerVersion}]` (`control/db.ts` `planMigrations`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chains: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
}

impl Details for ControlDbTooNew {
    const CODE: &'static str = "CONTROL_DB_TOO_NEW";
}

/// `FONT_FETCH_FAILED`: why (`reason`), the font (`key`, catalog `entry` and `style`), the file's
/// `sha256` (a mismatch's `got`), and when a retry is due (`retryAt`, unix ms).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct FontFetchFailed {
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub got: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_at: Option<i64>,
    /// The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for FontFetchFailed {
    const CODE: &'static str = "FONT_FETCH_FAILED";
}

/// `FONTS_DAMAGED`: the error that made the cache or catalog unusable, whole.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct FontsDamaged {
    pub error: Value,
}

impl Details for FontsDamaged {
    const CODE: &'static str = "FONTS_DAMAGED";
}

/// `JOURNAL_UNAVAILABLE`: `fin diagnostics`' suspended journal (`reason` its code, the status
/// `report`); none from the journal itself, but a purge's relay adds its `stores` and `failed`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct JournalUnavailable {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<Value>,
    /// The diagnostics purge's relay (`diagnostics-purge.ts`): each store's outcome and the
    /// stores that failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stores: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<Vec<String>>,
}

impl Details for JournalUnavailable {
    const CODE: &'static str = "JOURNAL_UNAVAILABLE";
}

/// `JOURNAL_TIMEOUT`: the journal writer did not answer; none from the journal itself, but a
/// purge's relay adds its `stores` and `failed`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct JournalTimeout {
    /// The diagnostics purge's relay (`diagnostics-purge.ts`): each store's outcome and the
    /// stores that failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stores: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<Vec<String>>,
}

impl Details for JournalTimeout {
    const CODE: &'static str = "JOURNAL_TIMEOUT";
}

/// `SETTINGS_INVALID`: why, the settings `key` and the `file`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SettingsInvalid {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}

impl Details for SettingsInvalid {
    const CODE: &'static str = "SETTINGS_INVALID";
}

/// `SETTINGS_WRITE_FAILED`: the file and the write's `cause`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SettingsWriteFailed {
    pub file: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
}

impl Details for SettingsWriteFailed {
    const CODE: &'static str = "SETTINGS_WRITE_FAILED";
}

/// `INVALID_ARGS`: a host call's argument fin-node refuses: `collect`'s value, a decode's
/// `reason`, the ACL broker's `reason: aclInvalid` with its `problem`; none from the journal.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct InvalidArgs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collect: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    /// The diagnostics purge's relay (`diagnostics-purge.ts`): each store's outcome and the
    /// stores that failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stores: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<Vec<String>>,
}

impl Details for InvalidArgs {
    const CODE: &'static str = "INVALID_ARGS";
}

/// `KEY_FILE_INVALID`: the key file that does not hold a key.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct KeyFileInvalid {
    pub path: String,
}

impl Details for KeyFileInvalid {
    const CODE: &'static str = "KEY_FILE_INVALID";
}

/// `PIPE_SQUATTED`: the pipe another process holds, and (fin-node's) the OS error.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PipeSquatted {
    pub pipe: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
}

impl Details for PipeSquatted {
    const CODE: &'static str = "PIPE_SQUATTED";
}

/// `PIPE_UNSUPPORTED`: the pipe asked for off Windows.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PipeUnsupported {
    pub pipe: String,
}

impl Details for PipeUnsupported {
    const CODE: &'static str = "PIPE_UNSUPPORTED";
}

/// `SECRETS_FILE_STORE` (a `server.status` warning): why the secrets are in files, and whether
/// a key wraps them.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SecretsFileStore {
    pub reason: String,
    pub wrapped: bool,
}

impl Details for SecretsFileStore {
    const CODE: &'static str = "SECRETS_FILE_STORE";
}

/// `SECRETS_KEYCHAIN_UNAVAILABLE` (a `server.status` warning): the vault's reason.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SecretsKeychainUnavailable {
    pub reason: String,
}

impl Details for SecretsKeychainUnavailable {
    const CODE: &'static str = "SECRETS_KEYCHAIN_UNAVAILABLE";
}

/// `SOCKET_PATH_TOO_LONG`: the socket path, its length in bytes and the platform's most.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SocketPathTooLong {
    pub path: String,
    pub bytes: u64,
    pub max: u64,
}

impl Details for SocketPathTooLong {
    const CODE: &'static str = "SOCKET_PATH_TOO_LONG";
}

/// `PRIVATE_FILE_UNSAFE`: the file and what lets another account read it.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PrivateFileUnsafe {
    pub path: String,
    pub problems: Vec<String>,
}

impl Details for PrivateFileUnsafe {
    const CODE: &'static str = "PRIVATE_FILE_UNSAFE";
}
