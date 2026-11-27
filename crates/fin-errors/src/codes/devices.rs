//! The devices feature's error codes (#323): seeded from the old exit tables, with the comments
//! they stood under there; details typed in Task 4e. The HTTP front's refusals (pairing, tokens,
//! tickets: `auth/*-http.ts`, `http/front.ts`) send these as they are made; an `auth.fail` audit
//! row beside one is not an error. Ten stay `Open`: `TICKET_INVALID` and `TLS_PIN_MISMATCH`
//! have no raise site here (a client's refusals, reserved with their HTTP statuses in
//! `@finisher/contracts`' `DEVICE_ERROR_CODES`), and every site of `PAIRING_REJECTED`,
//! `PAIRING_EXPIRED`, `PAIRING_USED`, `TOKEN_EXPIRED`, `HOST_REFUSED`, `ORIGIN_REFUSED`,
//! `DEVICE_REVOKED`, `ENV_MOVED` sends `{}` (the Effect generator has no form for an empty
//! closed object).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Class::*;
use crate::{Details, Entry};

const F: &str = "devices";

pub const CODES: &[Entry] = &[
    // Devices (5B Decision 33): the owner rejected a pairing; a device's proof, nonce, token or
    // ticket did not hold; a Host or Origin the listener does not serve; a revoked device; server
    // data copied or moved until the owner adopts or resets it; a client's pinned SPKI differs.
    Entry::open(F, "PAIRING_REJECTED", Denied),
    Entry::typed::<DpopInvalid>(F, Denied),
    Entry::typed::<DpopNonce>(F, Denied),
    Entry::open(F, "TOKEN_EXPIRED", Denied),
    Entry::open(F, "TICKET_INVALID", Denied),
    Entry::open(F, "ORIGIN_REFUSED", Denied),
    Entry::open(F, "HOST_REFUSED", Denied),
    Entry::open(F, "DEVICE_REVOKED", Denied),
    Entry::open(F, "ENV_MOVED", Denied),
    Entry::open(F, "TLS_PIN_MISMATCH", Denied),
    // Devices and remote access (5B Decision 33): an expired offer; a non-loopback listener
    // without TLS; certificate files that do not hold; the secrets of another server data; a
    // wrapped secret store whose key does not open it.
    Entry::open(F, "PAIRING_EXPIRED", Validation),
    Entry::typed::<ListenNeedsTls>(F, Validation),
    Entry::typed::<TlsFilesInvalid>(F, Validation),
    Entry::typed::<IdentityMismatch>(F, Validation),
    Entry::typed::<SecretsKeyInvalid>(F, Validation),
    // Devices (5B Decision 33): an offer someone already redeemed; 64 live devices (revoke some).
    Entry::open(F, "PAIRING_USED", Conflict),
    Entry::typed::<DeviceLimit>(F, Conflict),
    // Too many WebSocket tickets at once (5A, review of Task 6): wait and retry.
    Entry::typed::<TicketLimit>(F, Unavailable),
    // Devices (5B Decision 13): too many pairing or token requests; wait for `Retry-After`.
    Entry::typed::<PairingRateLimited>(F, Unavailable),
    Entry::typed::<TokenRateLimited>(F, Unavailable),
    // Raised before the catalogue knew them (#100, #669): rows at the class they had, `internal`
    // (exit 6); another class is a listed break (D39).
    Entry::typed::<DeviceTagCollision>(F, Internal),
];

/// `DPOP_INVALID`: why the proof did not hold (`missing`, `jkt`, `badSignature` …).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct DpopInvalid {
    pub reason: String,
}

impl Details for DpopInvalid {
    const CODE: &'static str = "DPOP_INVALID";
}

/// `DPOP_NONCE`: why the proof needs the server's current nonce.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct DpopNonce {
    pub reason: String,
}

impl Details for DpopNonce {
    const CODE: &'static str = "DPOP_NONCE";
}

/// `LISTEN_NEEDS_TLS`: the listener asked for (`nonLoopback`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ListenNeedsTls {
    pub listen: String,
}

impl Details for ListenNeedsTls {
    const CODE: &'static str = "LISTEN_NEEDS_TLS";
}

/// `TLS_FILES_INVALID`: why the certificate files cannot be used (`unreadable`, `expired`, the check's reason).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TlsFilesInvalid {
    pub reason: String,
}

impl Details for TlsFilesInvalid {
    const CODE: &'static str = "TLS_FILES_INVALID";
}

/// `IDENTITY_MISMATCH`: what differs (`spki`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct IdentityMismatch {
    pub reason: String,
}

impl Details for IdentityMismatch {
    const CODE: &'static str = "IDENTITY_MISMATCH";
}

/// `SECRETS_KEY_INVALID`: why the key does not open the secret files.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SecretsKeyInvalid {
    pub reason: String,
}

impl Details for SecretsKeyInvalid {
    const CODE: &'static str = "SECRETS_KEY_INVALID";
}

/// `DEVICE_LIMIT`: the most live devices a server pairs.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct DeviceLimit {
    pub limit: u64,
}

impl Details for DeviceLimit {
    const CODE: &'static str = "DEVICE_LIMIT";
}

/// `TICKET_LIMIT`: `rateLimited` or `full`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TicketLimit {
    pub reason: String,
}

impl Details for TicketLimit {
    const CODE: &'static str = "TICKET_LIMIT";
}

/// `PAIRING_RATE_LIMITED`: when to try again (`retryAfterS`, also the `Retry-After` header), or `reason: pendingFull`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PairingRateLimited {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after_s: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl Details for PairingRateLimited {
    const CODE: &'static str = "PAIRING_RATE_LIMITED";
}

/// `TOKEN_RATE_LIMITED`: when to try again (`retryAfterS`, also the `Retry-After` header).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TokenRateLimited {
    pub retry_after_s: u64,
}

impl Details for TokenRateLimited {
    const CODE: &'static str = "TOKEN_RATE_LIMITED";
}

/// `DEVICE_TAG_COLLISION`: the id `tag` two devices claimed, and their hashes (a `project.status` warning).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct DeviceTagCollision {
    pub devices: Vec<String>,
    pub tag: String,
    /// The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for DeviceTagCollision {
    const CODE: &'static str = "DEVICE_TAG_COLLISION";
}
