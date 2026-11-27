//! The details of the server feature's call codes (#323 Task 4e): a request's key, frame,
//! reachability, engine and streams. `fin`'s client adds the request's `txId` to the codes after
//! which a commit may have landed (`client.rs` `in_flight`: `SERVER_TIMEOUT`,
//! `SERVER_UNAVAILABLE`, `CANCELLED`), and keeps details that are not an object as `detail`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Details;

/// `IDEM_KEY_REUSED`: the key (`txId`, a create's `idemKey`) already did something else: the
/// record's `rev`, `branch`, `kind`, `stack`, `author`, `committedOps`, a group's `groupId`,
/// `mergeId`, a partial group's `records` of `expected` (`reason: partialGroup`), a create's
/// `projectId` and `genesis`, a job's `jobId`; and what was asked (`requested`,
/// `requestedBranch`, `requestedStack`, `requestedAuthor`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct IdemKeyReused {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tx_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idem_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rev: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub committed_ops: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub records: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// The project's genesis record as created (`{name, rate, …}`), or `null`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub genesis: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested_branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested_stack: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested_author: Option<String>,
    /// The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    /// `fin`'s own (`commands/mod.rs`): how many ops the other commit has (`committedOps` lists at most 20).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub committed_ops_total: Option<u64>,
}

impl Details for IdemKeyReused {
    const CODE: &'static str = "IDEM_KEY_REUSED";
}

/// `SERVER_ID_SHARED`: the server id's tag another live server uses.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ServerIdShared {
    pub tag: String,
    /// The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for ServerIdShared {
    const CODE: &'static str = "SERVER_ID_SHARED";
}

/// `FRAME_TOO_LARGE`: the most bytes a frame may hold, and (`fin`'s) the frame's size.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct FrameTooLarge {
    pub max: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
}

impl Details for FrameTooLarge {
    const CODE: &'static str = "FRAME_TOO_LARGE";
}

/// `SERVER_UNAVAILABLE`: `fin` found no server (`reason`, the `endpoint`, discovery's
/// `serverData` and `infoFile`, the variable `env` to set) or runs offline (`mode`,
/// `operation`); the server lacks a part (`feature`, or `reason`: `agentRuntimeBooting`,
/// `noRollback`); the console's `reason`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ServerUnavailable {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_data: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub info_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feature: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tx_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<Value>,
    /// The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for ServerUnavailable {
    const CODE: &'static str = "SERVER_UNAVAILABLE";
}

/// `SERVER_TIMEOUT`: `fin`'s wait (`endpoint`, `timeoutMs`; the run's `deadline` in seconds),
/// a server wait (`waitedMs` for a font `key` or an `asset`), the preview client's call (`tag`,
/// `timeoutMs`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ServerTimeout {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deadline: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waited_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tx_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<Value>,
    /// The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for ServerTimeout {
    const CODE: &'static str = "SERVER_TIMEOUT";
}

/// `ENGINE_CLOSED`: why (`closed`, `panicked`, …) and the project the stream was on.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct EngineClosed {
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for EngineClosed {
    const CODE: &'static str = "ENGINE_CLOSED";
}

/// `ENGINE_BUSY`: the long call that has the store, and since when (unix ms).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct EngineBusy {
    pub operation: String,
    pub since_ms: i64,
}

impl Details for EngineBusy {
    const CODE: &'static str = "ENGINE_BUSY";
}

/// `CANCELLED`: the server interrupted the request; `fin` adds the `txId` it was sent with.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Cancelled {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tx_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<Value>,
    /// The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for Cancelled {
    const CODE: &'static str = "CANCELLED";
}

/// `TOO_MANY_WATCHES`: the most at once, and (a session's waits) how many run.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TooManyWatches {
    pub limit: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waits: Option<u64>,
}

impl Details for TooManyWatches {
    const CODE: &'static str = "TOO_MANY_WATCHES";
}

/// `WATCH_LAGGING`, every stream's: the `buffer` it outgrew (an agent watch's `bufferSize`, with
/// the `lastSeq` to watch again after), and the project or session it watched.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct WatchLagging {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub buffer: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub buffer_size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_seq: Option<i64>,
    /// The node at `lastSeq` (`agent.watch`'s relay, `agent/rpc.ts` `lagging`: `fromNode`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_node: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// The job relays' (`jobs/lifecycle.rs`): the job's id, a probe's asset, the worker's fix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for WatchLagging {
    const CODE: &'static str = "WATCH_LAGGING";
}

/// `CLOCK_SUSPECT`: the clock (`now`) and the last refresh, in unix ms.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ClockSuspect {
    pub now: u64,
    pub last_refresh_at: u64,
}

impl Details for ClockSuspect {
    const CODE: &'static str = "CLOCK_SUSPECT";
}

/// A range of protocol versions.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProtocolRange {
    pub min: u64,
    pub max: u64,
}

/// `PROTOCOL_MISMATCH`: the versions each side speaks: one each (`server`, `null` when it says
/// none; `client`), with where `fin` read the server's (`infoFile`, `endpoint`), or the
/// handshake's ranges.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ProtocolMismatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub info_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_range: Option<ProtocolRange>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_range: Option<ProtocolRange>,
}

impl Details for ProtocolMismatch {
    const CODE: &'static str = "PROTOCOL_MISMATCH";
}
