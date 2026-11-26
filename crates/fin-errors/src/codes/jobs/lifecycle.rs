//! The details of the jobs feature's job codes (#323 Task 4c): a job's kind, params, state and items.
//!
//! A job's error reaches its caller through relays that add keys: `fin render` and the GPU
//! re-probe (`media/frames.ts`) add the `job` id, and a media probe's caller (`scrubPath` in
//! `media/proxy.ts`) drops `path` and adds the `asset`; the media worker moves a raised error's
//! `fix` into its details (fin-workers' `job_error`). Every code a job can end with, in any
//! feature, declares those three as optional (`tests/job_codes.rs` finds the codes by the
//! sources that run a job). A plugin caller gets details without path keys
//! (`plugins/scrub.ts`), so `path` and `file` are optional throughout.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Details;

/// `JOB_KIND_UNKNOWN`: no registered job `kind` (`jobs.submit`, a kind not submittable by RPC,
/// a persisted job whose kind never registered), no worker `family`, or a worker refusing a kind
/// it does not serve or runs only cold (`{}`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct JobKindUnknown {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for JobKindUnknown {
    const CODE: &'static str = "JOB_KIND_UNKNOWN";
}

/// `JOB_PARAMS_INVALID`: params a kind refuses. The server's checks list them as `errors` (with
/// `max`, the params' JSON byte cap, when too large); a kind's or fin-media's own check names
/// the `field` (with `reason: pastVideoEnd` and `videoEnd`, an exact rational as a string, for a
/// frame plan past the video's end); a template size class that is none (`side`). A worker's
/// params that do not decode send `{}`. A worker's error carries its `fix` in details
/// (fin-workers' `job_error`), which only `media.proxy` lifts out.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct JobParamsInvalid {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_end: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub errors: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
}

impl Details for JobParamsInvalid {
    const CODE: &'static str = "JOB_PARAMS_INVALID";
}

/// `JOB_NOT_FOUND`: no `job` of this id the caller may see (another owner's is answered alike).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct JobNotFound {
    pub job: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for JobNotFound {
    const CODE: &'static str = "JOB_NOT_FOUND";
}

/// `JOBHOST_STATE` (fin-node's job host): a call on a group or host the caller should know is
/// gone; `reason` `unknownGroup`, `groupClosed` or `shutDown`, `error` the host's words. A spawn
/// so refused ends the job's attempt with it, hence the job relays' `job`, `asset` and `fix`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct JobhostState {
    pub reason: String,
    pub error: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for JobhostState {
    const CODE: &'static str = "JOBHOST_STATE";
}

/// `JOB_FAILED`: a job that did not succeed, or broke the host's rules for it.
/// - A caller waiting on a job that ended without an error: `job`, `state` (`null` when the job
///   was never seen), `path` for a media probe (`asset` instead once its caller scrubs it); a
///   media probe's or preview frames' answer that is none (`job`, `path` or `key`).
/// - `fin wait`: `failed` (each failed job's id, state and code) and `jobs` (each whole view).
/// - A job directory a worker broke (`problem`: `link`, `special`, `hardLink`, `notDir`; `path`,
///   `file`), a helper granted a directory (`helper`, `file`), a file the host prepared that
///   changed (`file`), a GPU shader cache left odd (`file`).
/// - A kind's host checks of the worker's answer: a frame's `at`, `width`/`height`, `plan` or
///   `frame` index, the entries' count (`keys`), a proxy `item` answered nothing.
/// - `reason`: `noHost`, `noMaterialiser`, `unboundInput` (with the `input`), `heldFramesUnsafe`
///   or `heldFramesIo` (with the errno code as `cause`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct JobFailed {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub helper: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keys: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<Vec<FailedJob>>,
    /// The whole job views `jobs.wait` answered (`commands/job.rs`), an array of `JobView`s each
    /// with its own nested error: any JSON here, typed by the jobs contract rather than here (the
    /// Effect generator takes no array of any JSON, and a closed copy of `JobView` would refuse
    /// every field the jobs contract adds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jobs: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

/// One job `fin wait` found not succeeded: its id, state and error code (none for a job that
/// ended without one).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct FailedJob {
    pub id: String,
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

impl Details for JobFailed {
    const CODE: &'static str = "JOB_FAILED";
}

/// `JOB_CANCELLED`: a job cancelled (`{}`, from the engine, a worker or a plugin), a kind's
/// `hook` stopped, a plugin command `name`'s `job` cancelled, a job ended for a `reason`
/// (`lookBackstop`, `takenOver`), or `fin render`'s Ctrl-C (`job`, and the `state` the cancel
/// answered).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct JobCancelled {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for JobCancelled {
    const CODE: &'static str = "JOB_CANCELLED";
}

/// `JOB_INTERRUPTED`: a job a server stop ended (`{}`, `jobs/restart.ts`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct JobInterrupted {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for JobInterrupted {
    const CODE: &'static str = "JOB_INTERRUPTED";
}

/// `JOB_STALLED`: the job made no progress for too long and the host killed it; the process's
/// `exitCode` (Windows: an NTSTATUS, possibly signed) or `signal` when it had one.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct JobStalled {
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

impl Details for JobStalled {
    const CODE: &'static str = "JOB_STALLED";
}

/// `POISON_ITEM` (an item error, `jobs/retry.ts`): the `item` crashed the worker alone; `cause`
/// is the crash's code.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PoisonItem {
    pub item: String,
    pub cause: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for PoisonItem {
    const CODE: &'static str = "POISON_ITEM";
}

/// `JOB_QUEUE_FULL`: the engine's `limit` of unfinished jobs reached, or the owner's own
/// (`reason: owner`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct JobQueueFull {
    pub limit: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for JobQueueFull {
    const CODE: &'static str = "JOB_QUEUE_FULL";
}

/// `JOB_INPUT_INVALID`: a job's staged input is missing, not a regular file, too large (`size`)
/// or badly named or formed, mostly naming its job-relative `file` (`{}` for an inputs list or
/// manifest version a worker refuses). `reason`: `inputName`, `header` (a matte chunk: `first`,
/// `count`; one fin-node staged also names its `producer`, `null` when unnamed), `io`, `table`,
/// `framesOverSource` (`frames`, `sourceFrames`). A manifest naming an `input` not listed, an
/// `asset` it lacks, or of another `version`; a check's bytes not the `expected` BLAKE3
/// (`found`); font files not holding the `faces` named (`loaded`: each face found, as
/// `[sha256, face]`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct JobInputInvalid {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub producer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frames: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_frames: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub found: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub faces: Option<Vec<SvgCheckFace>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loaded: Option<Vec<(String, u64)>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

/// A font face an SVG check names: the font file's SHA-256 and the face's index in it.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SvgCheckFace {
    pub sha256: String,
    pub face: u64,
}

impl Details for JobInputInvalid {
    const CODE: &'static str = "JOB_INPUT_INVALID";
}
