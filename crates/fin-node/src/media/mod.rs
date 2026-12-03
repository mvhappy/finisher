//! Media job inputs (plan 6A Task 12; sub-project 6 spec §3.3, §4.2): what `finisherd`'s
//! `media.look` kind needs from the project before a worker can run, and the one move of a
//! job's output.
//!
//! - [`Engine::prepare_media_job`]: on the engine's worker thread, snapshots a branch head,
//!   evaluates the frame plan at every requested time (with the server's shared measurer),
//!   and writes `snapshot.json` ([`fin_media::jobs::JobSnapshot::for_worker`]),
//!   `manifest.json` ([`fin_media::jobs::RenderManifest`]), `inputs.json` (the inputs it
//!   names) and, when given the job's params, `params.json` (with the plan samples filled)
//!   into the job's `in/` directory. Resolves to `{rev, planSamples, legacy}` (`legacy`: the
//!   stored strings of its `legacy` assets, which only the materialiser reads).
//! - [`materialise::materialise_media_inputs`] (#327): binds a job's inputs where they are on
//!   this server (`in/inputs.local.json`) and answers the read grants.
//! - `Engine::prepare_asset_job` (`asset_job.rs`, 6B-1 Task 11): the manifest of one asset,
//!   for `media.probeDeep`.
//! - [`commit_job_output`]: `fin_shm::commit_output` as an async call. The kind's
//!   `onSucceeded` moves each finished file out of the job directory with it, after the
//!   worker can no longer write (spec §3.3).
//!
//! - `mediaProxyPlan` (`proxy.rs`, 6B-1 Task 14): a proxy's cache key, before its job.
//! - `mediaThumbsPlan`, `mediaThumbsCheck` (`thumbs.rs`, 6B-1 Task 15): the same for thumbnails
//!   and filmstrips, and the check of a request's times before anything is read.
//! - `mediaFramesPlan`, `mediaFramesCheck`, `mediaFeedGpu` (`frames.rs`, 6B-2 Task 16): the same
//!   for analysis frame feeds, the check of a request's own fields before anything is read
//!   (`request_fields.rs`: `INVALID_REQUEST {field}`, #254), and the feed identity of the
//!   report's GPU.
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
//!   (`export_check.rs` over `export_verify.rs`, 6E Task 13): the host's demux of an export
//!   against its report, the commit's idempotence check, the hook timeout's size bound, the facts
//!   digest.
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
mod export_verify;
mod facts;
pub mod frames;
mod inputs;
pub mod listen;
mod locate;
pub mod materialise;
pub mod matte_job;
mod matte_stage;
mod matte_sweep;
pub mod original_match;
pub mod pcm;
pub mod preview;
pub mod proxy;
pub mod render;
pub mod render_facts;
mod render_inputs;
mod request_fields;
pub(crate) mod roots;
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
    /// The stored strings of the job's `legacy` assets, by asset id: the materialiser's, never
    /// a job document's (#327).
    legacy: std::collections::BTreeMap<String, String>,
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
    let (rev, project) = with_store(store, |s| s.snapshot(&req.branch).map_err(reject))?;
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
    let built =
        inputs::build_manifest(&project, &plans, req.font_cache.is_some()).map_err(reject)?;
    let dir = &req.input_dir;
    let snapshot = JobSnapshot::for_worker(req.branch.clone(), rev, project);
    inputs::write_json(dir, "snapshot.json", &snapshot).map_err(reject)?;
    inputs::write_json(dir, "manifest.json", &built.manifest).map_err(reject)?;
    inputs::write_json(dir, "inputs.json", &built.inputs).map_err(reject)?;
    if let Some(mut p) = params {
        p.plan_samples = samples.clone();
        inputs::write_json(dir, "params.json", &p).map_err(reject)?;
    }
    encode(&Prepared {
        rev,
        plan_samples: samples,
        legacy: built.legacy,
    })
}

/// The optional inputs of `prepareMediaJob`.
#[napi(object)]
pub struct PrepareMediaOptions {
    /// The server's font cache root: given, the job reads it (the manifest names the `fonts`
    /// input; the materialiser binds it).
    pub font_cache: Option<String>,
    /// The job's `LookParams` as JSON: `params.json` is these with the plan samples filled in.
    pub params_json: Option<String>,
}

#[napi]
impl Engine {
    /// Writes `snapshot.json`, `manifest.json`, `inputs.json` and (with `options.paramsJson`,
    /// the job's `LookParams`) `params.json` into `inputDir` (the job's `in/` directory, which
    /// must exist) for a render of `timeline` on `branch` at each time of `at` (rational
    /// seconds), and resolves to `{rev, planSamples, legacy}` JSON: the rev snapshotted, the
    /// plan hash at every time and the stored strings of the `legacy` assets (for
    /// `materialiseMediaInputs`, which binds the inputs).
    #[napi(catch_unwind, ts_return_type = "Promise<string>")]
    #[allow(clippy::too_many_arguments)]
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

/// [`materialise::materialise_dir`] on the libuv pool.
pub struct MaterialiseTask {
    dir: PathBuf,
    request: String,
}

impl Task for MaterialiseTask {
    type Output = String;
    type JsValue = String;

    fn compute(&mut self) -> Result<String> {
        let (dir, request) = (&self.dir, &self.request);
        guarded(
            || {
                let req: materialise::LocalRequest =
                    serde_json::from_str(request).map_err(|e| {
                        reject(
                            CoreError::new("INVALID_REQUEST", format!("request: {e}"))
                                .with_details(
                                    json!({ "field": "request", "reason": e.to_string() }),
                                ),
                        )
                    })?;
                materialise::materialise_dir(dir, req).map_err(reject)
            },
            || {},
        )
    }

    fn resolve(&mut self, _env: Env, output: String) -> Result<String> {
        Ok(output)
    }
}

/// Binds the inputs of the media job whose `in/` directory is `inputDir` where they are on this
/// server and writes `in/inputs.local.json` (with `request.inputs`, writes that list as
/// `in/inputs.json` first; else binds the list `prepare` wrote). `request` is the
/// `LocalRequest` JSON: `{inputs?, roots?, legacy?, fontCache?, cacheRoot?, libraries?}`.
/// Resolves to `{reads, absent: [{input, reason}]}` JSON: the files and folders to grant, and
/// the inputs bound absent. On the libuv pool.
#[napi(catch_unwind, ts_return_type = "Promise<string>")]
pub fn materialise_media_inputs(input_dir: String, request: String) -> AsyncTask<MaterialiseTask> {
    AsyncTask::new(MaterialiseTask {
        dir: input_dir.into(),
        request,
    })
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
pub(crate) fn parse_id(s: &str) -> Option<(u64, u64)> {
    let (dev, ino) = s.split_once(':')?;
    Some((dev.parse().ok()?, ino.parse().ok()?))
}
