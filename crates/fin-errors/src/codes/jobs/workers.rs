//! The details of the jobs feature's worker codes (#323 Task 4c): a worker process that crashed,
//! hung, timed out or broke the envelope, a worker that could not start, and the envelope's own
//! limits a worker (fin-jobs) or the host answers.
//!
//! Every one of them can end a job, so each declares the keys the relays of a job's error add:
//! `job` (the job's id: `media/frames.ts`'s GPU re-probe, `fin render`'s follow) and `asset` (a
//! probe's error with the asset's file kept out: `media/proxy.ts` `scrubPath`). An exit's facts
//! (`jobs/host.ts` `exitVerdict`) are `exitCode` (Windows: an NTSTATUS, signed or not) and
//! `signal` (lower case without `SIG`), when the process had them. A plugin job's error keeps
//! these codes (`plugins/host/family.ts` `mapPluginError`) or relays them as `PLUGIN_*`, and a
//! caller who may not see server locations gets it without path-like strings
//! (`plugins/scrub.ts`), so every free-text field is optional.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Details;

/// `WORKER_CRASHED`: the job's worker died or broke the envelope. The host's exit verdict gives
/// the exit's facts and the last of its `stderrTail`, `resourceFault: true` (a mapped file or
/// disk failed under it), `abandoned: true` (it did not exit when killed), or `killed` (the
/// host's kill reason: `shutdown`, `recycle`, `helperFailed`, ...). A broken envelope names
/// `protocol` (the exit's `what`, `readyBeforeAnswer`, or an item report the engine refused:
/// `itemTooLong`/`itemLimit` with `limit`, `itemUnknown` with `item`, `itemTooLarge` with
/// `scope` (`item`, `job`), `limit` and for an item its `bytes`). A test-hooks worker that
/// started processes gives `foreign`; a warm worker that held job files past its ready gives
/// `heldFiles` (empty, with `checkFailed`, when they could not be listed). Batch isolation adds
/// `isolation: budget`, `crashRuns` and `poisoned` when no single item explains the crashes
/// (over the last failure's details: a `WORKER_OOM`'s `used` and `sampled` too, `jobs/retry.ts`);
/// a crash the kind's `resourceHealthy` answered false for adds `resourceHealthy: false`. A
/// worker's own (a caught panic, fin-jobs `JobError::crashed`) sends `{}`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct WorkerCrashed {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signal: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr_tail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource_fault: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub abandoned: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub killed: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foreign: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held_files: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check_failed: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isolation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crash_runs: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poisoned: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource_healthy: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sampled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for WorkerCrashed {
    const CODE: &'static str = "WORKER_CRASHED";
}

/// `WORKER_HUNG`: the worker stopped answering or stopped reading its input; the host killed it
/// (the exit's facts, when it had them).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct WorkerHung {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signal: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for WorkerHung {
    const CODE: &'static str = "WORKER_HUNG";
}

/// `JOB_TIMEOUT`: the job ran past its kind's `timeoutS` (the host killed it: the exit's facts),
/// or one of its kind's hooks (`hook`: `prepare`, `onSucceeded`, `resourceHealthy`) ran past its
/// `timeoutS` (a kind's bound may be a function of the params: a fraction is possible).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct JobTimeout {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_s: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signal: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for JobTimeout {
    const CODE: &'static str = "JOB_TIMEOUT";
}

/// `HELPER_FAILED` (`jobs/helpers.ts`): the job's `helper` (its id) failed, with the `code` it
/// failed with (its own error's, its exit's, `WORKER_UNAVAILABLE` for one not registered,
/// `WORKER_PROTOCOL_MISMATCH` for a wrong `hello`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct HelperFailed {
    pub helper: String,
    pub code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for HelperFailed {
    const CODE: &'static str = "HELPER_FAILED";
}

/// `WORKER_UNAVAILABLE`: no worker could be started or used. `reason`: the job host's
/// (fin-node, with its `error` text: `noBroker`, `processLimit`, `program`, `spawner`, `spawn`,
/// ...), `spawnFailed` (with the exit's `what`), `noHello`, `warmExited`, `program` (a warm
/// family without a program), `warmReach` (the job reads `count` files its project's warm worker
/// cannot), `notWarm` (with the `family`), `closing`. A job naming no resource `pool` gives the
/// pool; a library scan that could not be submitted its library `id`. A worker's own (fin-workers'
/// SVG check that could not limit its memory) sends `{}`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct WorkerUnavailable {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub what: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pool: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for WorkerUnavailable {
    const CODE: &'static str = "WORKER_UNAVAILABLE";
}

/// `WORKER_PROTOCOL_MISMATCH`: a worker built for another envelope. `expected` and `got` are
/// heterogeneous (`serde_json::Value`): the envelope's protocol versions as strings when the
/// host refused the `hello`, or the `hello` the kind needs and the one the worker sent as
/// objects (`role`, `family` (or null), `kind`, `version`, `kinds`, `warm`) when it serves
/// another family or kind. A plugin of another plugin protocol major gives the `host`'s and the
/// `plugin`'s versions instead.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct WorkerProtocolMismatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub got: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for WorkerProtocolMismatch {
    const CODE: &'static str = "WORKER_PROTOCOL_MISMATCH";
}

/// `RESOURCE_STUCK`: a resource `pool` (`io:…`) that abandoned processes hold, at submit; or a
/// queued `job` whose last attempt's process did not exit (`reason: abandoned`) within
/// `waitedMs`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ResourceStuck {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pool: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waited_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for ResourceStuck {
    const CODE: &'static str = "RESOURCE_STUCK";
}

/// `WORKER_OOM`: the job's processes passed their memory limit (the exit's facts), with the
/// group's peak as `used` (bytes) when the host knows it and `sampled: true` when the host's
/// sampler, not the kernel, decided it.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct WorkerOom {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signal: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sampled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for WorkerOom {
    const CODE: &'static str = "WORKER_OOM";
}

/// `CALL_LIMIT` (`jobs/calls.ts`): the host's reply to a worker with `limit` host calls already
/// open; a worker that fails its job with it passes it on.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CallLimit {
    pub limit: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for CallLimit {
    const CODE: &'static str = "CALL_LIMIT";
}

/// `CALL_TOO_LARGE` (fin-jobs): a worker's host call of `method` too large for the envelope.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CallTooLarge {
    pub method: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for CallTooLarge {
    const CODE: &'static str = "CALL_TOO_LARGE";
}

/// `CHECKPOINT_TOO_LARGE` (fin-jobs): a checkpoint of `bytes` JSON over 256 KiB (`{}` for any
/// other failure to send it).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CheckpointTooLarge {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for CheckpointTooLarge {
    const CODE: &'static str = "CHECKPOINT_TOO_LARGE";
}

/// `HOST_GONE` (fin-jobs): a worker's host call with no answer, the host being gone (`{}`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct HostGone {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for HostGone {
    const CODE: &'static str = "HOST_GONE";
}

/// `RESULT_TOO_LARGE` (fin-jobs): a worker's answer too large for the envelope (`{}`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ResultTooLarge {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for ResultTooLarge {
    const CODE: &'static str = "RESULT_TOO_LARGE";
}

/// `UNKNOWN_MESSAGE` (fin-jobhost): the host's reply to a message type it does not know from a
/// newer worker or plugin (`{}`); a worker that fails its job with it passes it on.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct UnknownMessage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for UnknownMessage {
    const CODE: &'static str = "UNKNOWN_MESSAGE";
}
