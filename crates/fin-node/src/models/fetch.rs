//! The model fetcher (plan 8C Decision 10): downloads run here, in `finisherd`, never in a job.
//!
//! - One fetch per model at a time: a second request for a model being fetched joins it.
//! - At most `max_downloads` models download at once (2); the rest wait for a slot.
//! - States: `fetching` (with `received` of `bytes`), `verifying` (the model's files are
//!   hashed, their identities taken around each hash), `ready` (with the identities to record)
//!   or `failed` (with the error). Every change reaches the listener.
//! - Transport and disk errors are retried with the backoff, resuming from each file's
//!   `part.json`; anything else fails at once (fin-fetch's model policy). A temp directory is
//!   kept after a failure so the next fetch resumes; a failed digest leaves nothing.
//! - [`Fetcher::start_reverify`]: a placed model checked again (at start, before a job is
//!   granted it, after a job that changed it). It is registered like a fetch, so a fetch or
//!   another check of the model joins it. A failed digest (`MODEL_HASH_MISMATCH`, or
//!   `MODEL_MISSING`) deletes its files and reports `failed`, so the caller unregisters its
//!   stages and the next trigger fetches it again; any other error (`IO_ERROR`) reports
//!   `failed` and keeps the files, which the next trigger checks again.
//!
//! napi-free (the tests include it by path).

// A placed model's directory in the model store, never a library path.
#![allow(clippy::disallowed_methods)]

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use fin_core::CoreError;
use fin_fetch::{Http, Origins, Target, download_with_retry};
use fin_plugin_api::provenance::ModelOrigins;
use serde::Serialize;

use super::store::{FileIdentity, ModelSpec, Store};

/// Downloads at once, across every model.
pub const MAX_DOWNLOADS: usize = 2;
/// Waits before the retries of a transport or disk error (Decision 10).
pub const BACKOFF: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(4),
    Duration::from_secs(16),
];
/// A `fetching` event at most every this many bytes (and at the end of each file).
const PROGRESS_EVERY: u64 = 256 * 1024;

/// The states (`fin_plugin_api::ModelState`, generated into TypeScript).
pub use fin_plugin_api::ModelState;

/// A model's state, as `models.watch` streams it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelStatus {
    pub sha256: String,
    pub id: String,
    pub state: ModelState,
    pub received: u64,
    pub bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<CoreError>,
    /// `ready`: the identities to record.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verified: Option<Vec<FileIdentity>>,
}

impl ModelStatus {
    fn new(spec: &ModelSpec, state: ModelState, received: u64) -> ModelStatus {
        ModelStatus {
            sha256: spec.sha256.clone(),
            id: spec.id.clone(),
            state,
            received,
            bytes: spec.bytes,
            error: None,
            verified: None,
        }
    }

    fn failed(spec: &ModelSpec, received: u64, e: CoreError) -> ModelStatus {
        ModelStatus {
            error: Some(e),
            ..ModelStatus::new(spec, ModelState::Failed, received)
        }
    }
}

pub type Listener = Arc<dyn Fn(&ModelStatus) + Send + Sync>;
/// The client a model is fetched with (its policy follows the model's manifest source).
pub type HttpFor = Arc<dyn Fn(&ModelSpec) -> Http + Send + Sync>;

pub struct FetchConfig {
    pub backoff: Vec<Duration>,
    pub max_downloads: usize,
    pub http: HttpFor,
}

/// One finished fetch of a model, for the diagnostics journal (`models/fetch_log.rs`): a
/// download or a fetch asked for a model already placed (`cached`). Not a check
/// ([`Fetcher::start_reverify`]).
#[derive(Debug, Clone)]
pub struct FetchReport {
    pub spec: ModelSpec,
    pub outcome: fin_core::events::payloads::ModelFetchOutcome,
    /// The failure's code.
    pub code: Option<String>,
    /// The model's bytes (`ok`, `cached`) or what had arrived (`failed`).
    pub bytes: u64,
    /// Some file continued from an earlier attempt's `part.json`.
    pub resumed: bool,
    pub micros: u64,
}

/// Told of each [`FetchReport`].
pub type Reporter = Arc<dyn Fn(&FetchReport) + Send + Sync>;

/// The CDN hosts a host's downloads are documented to redirect to.
const CDN_HOSTS: [(&str, &[&str]); 2] = [
    (
        "huggingface.co",
        &[
            "cdn-lfs.huggingface.co",
            "cdn-lfs-us-1.huggingface.co",
            "cdn-lfs.hf.co",
            "cdn-lfs-us-1.hf.co",
            "cdn-lfs-eu-1.hf.co",
            "cas-bridge.xethub.hf.co",
        ],
    ),
    (
        "github.com",
        &[
            "objects.githubusercontent.com",
            "release-assets.githubusercontent.com",
        ],
    ),
];

/// A model's origins: a bundled manifest's, the hosts of its files' URLs and their CDN hosts;
/// a registry or dev manifest's, any origin the rest of the policy admits; any other source
/// (refused by [`ModelSpec::check`]), none.
pub fn origins_for(spec: &ModelSpec) -> Origins {
    match fin_plugin_api::provenance::parse(&spec.source)
        .map(fin_plugin_api::provenance::model_origins)
    {
        Some(ModelOrigins::Listed) => {}
        Some(ModelOrigins::Any) => return Origins::Any,
        None => return Origins::Listed(Vec::new()),
    }
    let mut hosts: Vec<String> = Vec::new();
    for f in &spec.files {
        let Some(host) = f
            .url
            .strip_prefix("https://")
            .and_then(|r| r.split(['/', ':', '?', '#']).next())
        else {
            continue;
        };
        let host = host.to_ascii_lowercase();
        let cdn = CDN_HOSTS
            .iter()
            .filter(|(h, _)| *h == host)
            .flat_map(|(_, c)| c.iter().map(|s| s.to_string()));
        for h in std::iter::once(host.clone()).chain(cdn) {
            if !hosts.contains(&h) {
                hosts.push(h);
            }
        }
    }
    Origins::Listed(hosts)
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// What a registered job does.
enum Op {
    Fetch,
    /// Check the placed model against these identities.
    Reverify(Option<Vec<FileIdentity>>),
}

struct Job {
    spec: ModelSpec,
    op: Op,
    /// Set by [`Fetcher::cancel`]: the body stops between reads, its part kept (8C Task 29).
    cancel: AtomicBool,
    status: Mutex<ModelStatus>,
    done: Mutex<bool>,
    cv: Condvar,
}

/// A fetch to wait for.
pub struct Handle {
    job: Arc<Job>,
}

impl Handle {
    /// Blocks until the fetch ends; its last status (`ready` or `failed`).
    pub fn wait(&self) -> ModelStatus {
        let mut done = lock(&self.job.done);
        while !*done {
            done = self
                .job
                .cv
                .wait(done)
                .unwrap_or_else(PoisonError::into_inner);
        }
        lock(&self.job.status).clone()
    }
}

struct Shared {
    store: Arc<Store>,
    cfg: FetchConfig,
    listener: Listener,
    running: Mutex<HashMap<String, Arc<Job>>>,
    slots: Mutex<usize>,
    slot_cv: Condvar,
    report: Mutex<Option<Reporter>>,
}

/// A held download slot.
struct Slot<'a>(&'a Shared);

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        *lock(&self.0.slots) -= 1;
        self.0.slot_cv.notify_one();
    }
}

impl Shared {
    fn slot(&self) -> Slot<'_> {
        let mut n = lock(&self.slots);
        while *n >= self.cfg.max_downloads.max(1) {
            n = self.slot_cv.wait(n).unwrap_or_else(PoisonError::into_inner);
        }
        *n += 1;
        Slot(self)
    }

    fn emit(&self, job: Option<&Job>, s: ModelStatus) {
        if let Some(j) = job {
            *lock(&j.status) = s.clone();
        }
        (self.listener)(&s);
    }

    /// Checks a placed model; a failed digest deletes it, any other error keeps it.
    fn check(
        &self,
        spec: &ModelSpec,
        recorded: Option<&[FileIdentity]>,
        job: Option<&Job>,
    ) -> ModelStatus {
        self.emit(
            job,
            ModelStatus::new(spec, ModelState::Verifying, spec.bytes),
        );
        match self.store.verify(spec, recorded) {
            Ok(v) => ModelStatus {
                verified: Some(v.identities),
                ..ModelStatus::new(spec, ModelState::Ready, spec.bytes)
            },
            Err(e) => {
                if matches!(e.code.as_str(), "MODEL_HASH_MISMATCH" | "MODEL_MISSING") {
                    let _ = self.store.remove(&spec.sha256);
                }
                ModelStatus::failed(spec, 0, e)
            }
        }
    }

    fn run(&self, job: &Job) -> ModelStatus {
        let spec = &job.spec;
        if let Op::Reverify(recorded) = &job.op {
            return self.check(spec, recorded.as_deref(), Some(job));
        }
        let started = Instant::now();
        let placed = self.store.dir(&spec.sha256).is_dir();
        let tmp = self.store.tmp_dir(&spec.sha256);
        let resumed = !placed
            && spec
                .files
                .iter()
                .any(|f| fin_fetch::json_path(&tmp, &f.sha256).exists());
        let end = self.fetch_or_check(job);
        if let Some(report) = lock(&self.report).clone() {
            use fin_core::events::payloads::ModelFetchOutcome as FetchOutcome;
            let ready = end.state == ModelState::Ready;
            // A person took the choice back (8C Task 29): stopped, not failed.
            let cancelled = end.error.as_ref().is_some_and(|e| {
                e.details.get("reason").and_then(|r| r.as_str()) == Some("cancelled")
            });
            report(&FetchReport {
                spec: spec.clone(),
                outcome: match (ready, placed) {
                    (true, true) => FetchOutcome::Cached,
                    (true, false) => FetchOutcome::Ok,
                    (false, _) if cancelled => FetchOutcome::Cancelled,
                    (false, _) => FetchOutcome::Failed,
                },
                code: end.error.as_ref().map(|e| e.code.clone()),
                bytes: if ready { spec.bytes } else { end.received },
                resumed,
                micros: u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX),
            });
        }
        end
    }

    fn fetch_or_check(&self, job: &Job) -> ModelStatus {
        let spec = &job.spec;
        if self.store.dir(&spec.sha256).is_dir() {
            return self.check(spec, None, Some(job));
        }
        let tmp = self.store.tmp_dir(&spec.sha256);
        let downloaded = {
            let _slot = self.slot();
            self.download(job, &tmp)
        };
        if let Err(s) = downloaded {
            return *s;
        }
        if let Err(e) = self.store.place(spec, now_ms()) {
            let _ = self.store.remove(&spec.sha256);
            return ModelStatus::failed(spec, spec.bytes, e);
        }
        self.check(spec, None, Some(job))
    }

    fn download(&self, job: &Job, tmp: &std::path::Path) -> Result<(), Box<ModelStatus>> {
        let spec = &job.spec;
        std::fs::create_dir_all(tmp).map_err(|e| {
            Box::new(ModelStatus::failed(
                spec,
                0,
                CoreError::new("MODEL_DOWNLOAD_FAILED", format!("model {}: {e}", spec.id))
                    .with_details(serde_json::json!({ "model": spec.id, "reason": "io" })),
            ))
        })?;
        let http = (self.cfg.http)(spec);
        let mut done = 0u64;
        let mut last = 0u64;
        for f in &spec.files {
            let target = Target {
                url: &f.url,
                sha256: &f.sha256,
                size: f.bytes,
                cancel: Some(&job.cancel),
            };
            let mut progress = |r: u64, size: u64| {
                let at = done + r;
                if r == size || at >= last + PROGRESS_EVERY {
                    last = at;
                    self.emit(Some(job), ModelStatus::new(spec, ModelState::Fetching, at));
                }
            };
            let mut sleep = |d: Duration| std::thread::sleep(d);
            download_with_retry(
                &http,
                &target,
                tmp,
                &self.cfg.backoff,
                &mut sleep,
                &mut progress,
            )
            .map_err(|f| Box::new(ModelStatus::failed(spec, done, f.model_error(&spec.id))))?;
            done += f.bytes;
        }
        Ok(())
    }
}

pub struct Fetcher {
    shared: Arc<Shared>,
}

impl Fetcher {
    pub fn new(store: Arc<Store>, cfg: FetchConfig, listener: Listener) -> Fetcher {
        Fetcher {
            shared: Arc::new(Shared {
                store,
                cfg,
                listener,
                running: Mutex::new(HashMap::new()),
                slots: Mutex::new(0),
                slot_cv: Condvar::new(),
                report: Mutex::new(None),
            }),
        }
    }

    /// Has every fetch (not check) that ends reported to `report`.
    pub fn set_reporter(&self, report: Reporter) {
        *lock(&self.shared.report) = Some(report);
    }

    pub fn store(&self) -> &Arc<Store> {
        &self.shared.store
    }

    /// Starts fetching `spec` (a placed model is verified instead), or joins its running fetch
    /// or check.
    pub fn fetch(&self, spec: ModelSpec) -> Handle {
        self.start(spec, Op::Fetch)
    }

    /// Starts checking a placed model again (see the module documentation), or joins its
    /// running fetch or check; it ends `ready` with the identities to record, or `failed`.
    /// Registered before this returns, so [`Fetcher::status`] shows it and a fetch joins it.
    pub fn start_reverify(&self, spec: &ModelSpec, recorded: Option<&[FileIdentity]>) -> Handle {
        self.start(spec.clone(), Op::Reverify(recorded.map(<[_]>::to_vec)))
    }

    /// [`Fetcher::start_reverify`], waited for.
    #[allow(dead_code)] // tests/models.rs waits on its checks with it
    pub fn reverify(&self, spec: &ModelSpec, recorded: Option<&[FileIdentity]>) -> ModelStatus {
        self.start_reverify(spec, recorded).wait()
    }

    fn start(&self, spec: ModelSpec, op: Op) -> Handle {
        let job = {
            let mut running = lock(&self.shared.running);
            if let Some(j) = running.get(&spec.sha256) {
                // A fetch joining a running download wants it: a cancel not yet seen is taken
                // back (8C Task 29 re-check N1: chosen again before the cancel landed).
                if matches!(op, Op::Fetch) && matches!(j.op, Op::Fetch) {
                    j.cancel.store(false, Ordering::Relaxed);
                }
                return Handle { job: j.clone() };
            }
            let first = match op {
                Op::Fetch => ModelState::Fetching,
                Op::Reverify(_) => ModelState::Verifying,
            };
            let job = Arc::new(Job {
                status: Mutex::new(ModelStatus::new(&spec, first, 0)),
                spec,
                op,
                cancel: AtomicBool::new(false),
                done: Mutex::new(false),
                cv: Condvar::new(),
            });
            running.insert(job.spec.sha256.clone(), job.clone());
            job
        };
        let shared = self.shared.clone();
        let j = job.clone();
        let started = std::thread::Builder::new()
            .name("fin-node-model-fetch".into())
            .spawn(move || {
                if matches!(j.op, Op::Fetch) {
                    shared.emit(Some(&j), ModelStatus::new(&j.spec, ModelState::Fetching, 0));
                }
                let end = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| shared.run(&j)))
                    .unwrap_or_else(|_| {
                        ModelStatus::failed(
                            &j.spec,
                            0,
                            CoreError::new("INTERNAL", "the model fetch panicked"),
                        )
                    });
                finish(&shared, &j, end);
            });
        if let Err(e) = started {
            let end = ModelStatus::failed(
                &job.spec,
                0,
                CoreError::new(
                    "INTERNAL",
                    format!("cannot start a model fetch thread: {e}"),
                ),
            );
            finish(&self.shared, &job, end);
        }
        Handle { job }
    }

    /// Stops `sha256`'s running download (a check is left to end): it ends `failed`
    /// (`MODEL_DOWNLOAD_FAILED {reason: cancelled}`) with what arrived kept in its temp
    /// directory, so the next fetch resumes. Whether a download was running.
    pub fn cancel(&self, sha256: &str) -> bool {
        let running = lock(&self.shared.running);
        match running.get(sha256) {
            Some(j) if matches!(j.op, Op::Fetch) => {
                j.cancel.store(true, Ordering::Relaxed);
                true
            }
            _ => false,
        }
    }

    /// The models being fetched or checked now.
    pub fn status(&self) -> Vec<ModelStatus> {
        let running = lock(&self.shared.running);
        let mut out: Vec<ModelStatus> = running.values().map(|j| lock(&j.status).clone()).collect();
        out.sort_by(|a, b| a.sha256.cmp(&b.sha256));
        out
    }
}

fn finish(shared: &Shared, job: &Job, end: ModelStatus) {
    lock(&shared.running).remove(&job.spec.sha256);
    shared.emit(Some(job), end);
    *lock(&job.done) = true;
    job.cv.notify_all();
}
