//! Media job inputs (plan 6A Task 12; sub-project 6 spec §3.3, §4.2): what `finisherd`'s
//! `media.look` kind needs from the project before a worker can run, and the one move of a
//! job's output.
//!
//! - [`Engine::prepare_media_job`]: on the engine's worker thread, snapshots a branch head,
//!   evaluates the frame plan at every requested time (with the server's shared measurer),
//!   and writes `snapshot.json` ([`fin_media::jobs::JobSnapshot`]), `manifest.json`
//!   ([`fin_media::jobs::RenderManifest`]) and, when given the job's params, `params.json`
//!   (with the plan samples filled) into the job's `in/` directory. Resolves to
//!   `{rev, planSamples, sources}` (the files the worker opens).
//! - `Engine::prepare_asset_job` (`asset_job.rs`, 6B-1 Task 11): the manifest of one asset,
//!   for `media.probeDeep`.
//! - [`commit_job_output`]: `fin_shm::commit_output` as an async call. The kind's
//!   `onSucceeded` moves each finished file out of the job directory with it, after the
//!   worker can no longer write (spec §3.3).
//!
//! - `mediaProxyPlan` (`proxy.rs`, 6B-1 Task 14): a proxy's cache key, before its job.
//! - `mediaThumbsPlan` (`thumbs.rs`, 6B-1 Task 15): the same for thumbnails and filmstrips.
//! - `mediaFramesPlan`, `mediaFeedGpu` (`frames.rs`, 6B-2 Task 16): the same for analysis frame
//!   feeds, and the feed identity of the report's GPU.
//! - `mediaPcmPlan` (`pcm.rs`, 6C Task 18): the same for the `pcm48` and `pcm16m` feeds.
//! - `mediaPreviewFramesPlan` (`preview.rs`, 6F Task 19): the same for one preview frame.
//! - `Engine::prepare_listen_job` (`listen.rs`, 6C Task 21): the inputs of a `media.listen`.
//! - `Engine::matte_source` and `Engine::prepare_matte_job` (`matte_job.rs`, 6D Task 17): a
//!   matte's shape, and the inputs of a `media.matteEncode` (the source's table, the chunks).
//! - `Engine::render_facts` (`render_facts.rs` over `facts.rs`, 6E Task 7a): an export's
//!   pre-submit facts, read-only.
//! - `Engine::prepare_render_job` (`render.rs` over `render_inputs.rs`, 6E Task 7b): the inputs
//!   of a `media.render` at the rev preflight checked: a whole-range manifest, originals only.
//! - `checkExportOutput`, `exportFileMatches`, `exportCommitBound`, `renderFactsDigest`
//!   (`export_check.rs`, 6E Task 13): the host's demux of an export against its report, the
//!   commit's idempotence check, the hook timeout's size bound, the facts digest.
//! - [`CommitCancel`] (6E Task 13): a commit's cancel flag, set by the kind's hook on its
//!   interruption.
//! - [`cache`]: the media cache (`MediaCache`, 6B-1 Task 13): its index, commits, pins and
//!   eviction.
//!
//! `fin-node` links `fin-media` and `fin-shm` but no codec, compositor or GPU crate
//! (`scripts/check-crate-deps.mjs`).

mod asset_job;
pub mod cache;
pub mod export_check;
mod facts;
pub mod frames;
mod inputs;
pub mod listen;
mod locate;
pub mod matte_job;
mod matte_stage;
pub mod pcm;
pub mod preview;
pub mod proxy;
pub mod render;
pub mod render_facts;
mod render_inputs;
pub mod thumbs;

use std::path::{Path, PathBuf};

use fin_core::eval::eval_frame;
use fin_core::{CoreError, Rational};
use fin_media::Size;
use fin_media::jobs::{JobSnapshot, LookParams, PlanSample};
use napi::bindgen_prelude::*;
use napi_derive::napi;
use serde::Serialize;
use serde_json::json;

use crate::engine::{Engine, Shared, with_store};
use crate::{encode, guarded, reject};

/// What `prepareMediaJob` resolves to.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Prepared {
    /// The rev of the snapshot written (the branch's head when it was read).
    rev: u64,
    plan_samples: Vec<PlanSample>,
    /// Every file the manifest makes the worker open (the assets' originals and the project's
    /// font files), as the manifest names them: the kind grants each to the worker (plan 7C
    /// Task 7).
    sources: Vec<String>,
}

/// The inputs of one `prepareMediaJob` call.
struct Request {
    branch: String,
    timeline: String,
    at: Vec<String>,
    input_dir: PathBuf,
    font_cache: Option<PathBuf>,
    params_json: Option<String>,
}

fn time(s: &str) -> Result<Rational> {
    s.parse::<Rational>().map_err(|e: CoreError| {
        reject(
            CoreError::new("INVALID_TIME", format!("at is not a time: {}", e.message))
                .with_details(json!({ "field": "at", "value": s }))
                .with_fix("send a rational number of seconds such as \"12\" or \"1001/30000\""),
        )
    })
}

fn prepare(store: &Shared, req: Request) -> Result<String> {
    let times: Vec<Rational> = req.at.iter().map(|s| time(s)).collect::<Result<_>>()?;
    // Params first: a bad request fails before anything is read or written.
    let params = req
        .params_json
        .as_deref()
        .map(|j| {
            let p: LookParams = serde_json::from_str(j).map_err(|e| {
                reject(
                    CoreError::new("JOB_PARAMS_INVALID", format!("params: {e}"))
                        .with_details(json!({ "reason": e.to_string() })),
                )
            })?;
            p.check().map_err(reject)?;
            Ok::<_, Error>(p)
        })
        .transpose()?;
    let (rev, project, project_dir) = with_store(store, |s| {
        let (rev, project) = s.snapshot(&req.branch).map_err(reject)?;
        Ok((rev, project, s.project_dir().to_path_buf()))
    })?;
    let measurer = store.fonts.manager().measurer();
    let mut plans = Vec::with_capacity(times.len());
    let mut samples = Vec::with_capacity(times.len());
    for &at in &times {
        let plan = eval_frame(&project, &req.timeline, at, Some(&*measurer)).map_err(reject)?;
        // The size drawn is limited like a named one (M3): no job for a frame no worker draws.
        if let Some(p) = &params {
            let res = plan.resolution;
            p.effective_size(Size::new(res.width, res.height))
                .map_err(reject)?;
        }
        samples.push(PlanSample {
            at,
            blake3: inputs::plan_hash(&plan),
        });
        plans.push(plan);
    }
    let manifest =
        inputs::build_manifest(&project, &project_dir, &plans, req.font_cache.as_deref());
    let dir = &req.input_dir;
    inputs::write_json(
        dir,
        "snapshot.json",
        &JobSnapshot {
            branch: req.branch.clone(),
            rev,
            project,
        },
    )
    .map_err(reject)?;
    inputs::write_json(dir, "manifest.json", &manifest).map_err(reject)?;
    if let Some(mut p) = params {
        p.plan_samples = samples.clone();
        inputs::write_json(dir, "params.json", &p).map_err(reject)?;
    }
    let mut sources: Vec<String> = manifest
        .assets
        .iter()
        .filter_map(|a| a.original.as_ref().map(|o| o.path.clone()))
        .chain(manifest.fonts.files.iter().map(|f| f.original.path.clone()))
        .collect();
    sources.sort();
    sources.dedup();
    encode(&Prepared {
        rev,
        plan_samples: samples,
        sources,
    })
}

/// The optional inputs of `prepareMediaJob`.
#[napi(object)]
pub struct PrepareMediaOptions {
    /// The server's font cache root, recorded in the manifest.
    pub font_cache: Option<String>,
    /// The job's `LookParams` as JSON: `params.json` is these with the plan samples filled in.
    pub params_json: Option<String>,
}

#[napi]
impl Engine {
    /// Writes `snapshot.json`, `manifest.json` and (with `options.paramsJson`, the job's
    /// `LookParams`) `params.json` into `inputDir` (the job's `in/` directory, which must
    /// exist) for a render of `timeline` on `branch` at each time of `at` (rational seconds),
    /// and resolves to `{rev, planSamples}` JSON: the rev snapshotted and the plan hash at
    /// every time.
    #[napi(catch_unwind, ts_return_type = "Promise<string>")]
    pub fn prepare_media_job<'e>(
        &self,
        env: &'e Env,
        branch: String,
        timeline: String,
        at: Vec<String>,
        input_dir: String,
        options: Option<PrepareMediaOptions>,
    ) -> Result<Object<'e>> {
        let store = self.inner.clone();
        let (font_cache, params_json) =
            options.map_or((None, None), |o| (o.font_cache, o.params_json));
        let req = Request {
            branch,
            timeline,
            at,
            input_dir: input_dir.into(),
            font_cache: font_cache.map(PathBuf::from),
            params_json,
        };
        self.offload(env, move || prepare(&store, req))
    }
}

/// [`fin_shm::commit_output_with`] on the libuv pool.
pub struct CommitTask {
    from: PathBuf,
    to: PathBuf,
    cap: u64,
    copy: bool,
    replace: bool,
    public_mode: bool,
    cancel: Option<fin_shm::CommitCancel>,
    confine: Option<PathBuf>,
    confine_id: Option<(u64, u64)>,
}

impl Task for CommitTask {
    type Output = ();
    type JsValue = ();

    fn compute(&mut self) -> Result<()> {
        let opts = fin_shm::CommitOptions {
            copy: self.copy,
            replace: self.replace,
            public_mode: self.public_mode,
            cancel: self.cancel.as_ref(),
            confine: self.confine.as_deref(),
            confine_id: self.confine_id,
        };
        let (from, to, cap): (&Path, &Path, u64) = (&self.from, &self.to, self.cap);
        guarded(
            || fin_shm::commit_output_with(from, to, cap, &opts).map_err(reject),
            || {},
        )
    }

    fn resolve(&mut self, _env: Env, _output: ()) -> Result<()> {
        Ok(())
    }
}

/// A commit's cancel flag (6E Decision 16): passed to `commitJobOutput`, set by `cancel()` from
/// the hook that started the commit when the hook is interrupted (its timeout or a stop). A copy
/// stops at its next check (every 8 MiB), removes its temporary and renames nothing; the commit
/// rejects `SHM_REFUSED {reason: cancelled}`.
#[napi]
pub struct CommitCancel {
    inner: fin_shm::CommitCancel,
}

impl Default for CommitCancel {
    fn default() -> Self {
        Self::new()
    }
}

#[napi]
impl CommitCancel {
    #[napi(constructor)]
    pub fn new() -> Self {
        CommitCancel {
            inner: fin_shm::CommitCancel::new(),
        }
    }

    #[napi]
    pub fn cancel(&self) {
        self.inner.cancel();
    }

    #[napi(getter)]
    pub fn cancelled(&self) -> bool {
        self.inner.is_cancelled()
    }
}

impl CommitCancel {
    /// The shared flag (`exportFileMatches` checks the same one as the copy).
    pub(crate) fn flag(&self) -> fin_shm::CommitCancel {
        self.inner.clone()
    }
}

/// How `commitJobOutput` commits, beside `copy`.
#[napi(object)]
pub struct CommitJobOptions {
    /// Refuse an existing destination atomically (`SHM_REFUSED {reason: exists}`) instead of
    /// replacing it.
    pub no_replace: Option<bool>,
    /// The file lands `0644 & !umask` (Windows: the destination folder's ACL) instead of 0600.
    pub public_mode: Option<bool>,
    /// Confine the commit to this folder (absolute: the project's real root; an agent's or an
    /// MCP principal's export, 6E Task 14 review): the destination's folder is walked from its
    /// handle without following a link, missing folders made there, and the file renamed or
    /// copied relative to the folder walked (`SHM_REFUSED {reason: escapes}` otherwise).
    pub confine_root: Option<String>,
    /// With `confineRoot`: its identity when the export was checked, `"<dev>:<ino>"` (Node's
    /// `stat` with `bigint`; Windows: the volume serial and the file id); another folder there by
    /// the commit is `SHM_REFUSED {reason: escapes}`.
    pub confine_root_id: Option<String>,
}

/// Moves the finished file `from` (inside a job directory, absolute) to `to` (absolute; its
/// directory must exist), replacing it, with `maxBytes` as the cap. By default
/// `fin_shm::commit_output` (a rename: the destination is the writer's own inode, so call it
/// only once the worker has exited); with `copy`, `fin_shm::commit_output_copy`: the bytes of
/// the checked handle go into a temporary file the host creates beside `to` and that is renamed
/// over it, so a worker that is still alive (warm) never holds the destination. `options`
/// (6E Task 13): `noReplace`, `publicMode`; `cancel` stops a copy.
/// Rejects with `SHM_REFUSED {file, reason}` when `from` is a link, not a regular file, hard
/// linked or over the cap, or when the arrival is not the file that was checked; `exists`,
/// `noSpace`, `cancelled`.
#[napi(catch_unwind)]
pub fn commit_job_output(
    from: String,
    to: String,
    max_bytes: f64,
    copy: Option<bool>,
    options: Option<CommitJobOptions>,
    cancel: Option<&CommitCancel>,
) -> Result<AsyncTask<CommitTask>> {
    let (no_replace, public_mode, confine, confine_id) = match options {
        None => (false, false, None, None),
        Some(o) => (
            o.no_replace.unwrap_or(false),
            o.public_mode.unwrap_or(false),
            o.confine_root.map(PathBuf::from),
            // A malformed identity is refused, never a skipped check.
            o.confine_root_id
                .as_deref()
                .map(|s| {
                    parse_id(s).ok_or_else(|| {
                        reject(
                            fin_core::CoreError::new(
                                "INVALID_REQUEST",
                                format!("confineRootId {s:?} is not \"<dev>:<ino>\""),
                            )
                            .with_details(serde_json::json!({ "field": "confineRootId" })),
                        )
                    })
                })
                .transpose()?,
        ),
    };
    Ok(AsyncTask::new(CommitTask {
        from: from.into(),
        to: to.into(),
        cap: if max_bytes.is_finite() && max_bytes >= 0.0 {
            max_bytes as u64
        } else {
            0
        },
        copy: copy.unwrap_or(false),
        replace: !no_replace,
        public_mode,
        cancel: cancel.map(|c| c.inner.clone()),
        confine,
        confine_id,
    }))
}

/// `"<dev>:<ino>"` as two integers; anything else is `None` (the caller refuses it).
fn parse_id(s: &str) -> Option<(u64, u64)> {
    let (dev, ino) = s.split_once(':')?;
    Some((dev.parse().ok()?, ino.parse().ok()?))
}

/// A plan's `JOB_PARAMS_INVALID {field}` (fin-media's params checks, which a plan shares) as
/// the refusal of the RPC that asked for the plan: `INVALID_REQUEST {field}`, shape and range
/// alike (control-plane spec §4.3; #254). Its message and fix name the field as `rpc` takes it,
/// without the params' `params.` prefix. Any other error passes through.
pub(crate) fn request_refusal(rpc: &str, e: CoreError) -> CoreError {
    if e.code != "JOB_PARAMS_INVALID" {
        return e;
    }
    let Some(field) = e.details.get("field").and_then(|f| f.as_str()) else {
        return CoreError::new("INVALID_REQUEST", format!("{rpc}: {}", e.message));
    };
    let why = e
        .message
        .strip_prefix(&format!("params.{field}: "))
        .unwrap_or(&e.message);
    CoreError::new("INVALID_REQUEST", format!("{rpc}: {field}: {why}"))
        .with_details(json!({ "field": field }))
        .with_fix(format!(
            "correct {field} in the {rpc} request and ask again"
        ))
}
