//! The napi `AnalysisCache` (plan 8C Task 14; pl §8.1): the server's analysis cache at
//! `<server-data>/cache/analysis/`, written by `fin-node` only. Every call runs in order on the
//! cache's own thread (`fin-node-analysis`) and settles a promise; values cross as JSON. The
//! cache itself is napi-free ([`store::Cache`]; `tests/analysis_cache.rs` drives it directly).
//!
//! - `analysisCacheOpen(serverData, capBytes?)` opens it (the index, then the adoption at
//!   start) and resolves to an `AnalysisCache`; `openReport()` says what the adoption did.
//! - `commit(argsJson)`: the checked commit of one artifact from an exited job's `out/`
//!   (Decision 14, `commit.rs`); resolves to `{entry, existed}`.
//! - `get(ref, projectId?)`, `find(fingerprint, kind, runtimeJson?, projectId?)` (both touch the
//!   last use; with a project, only an artifact serving it), `serve(projectId, ref)`,
//!   `projectsOf(ref)`, `pin`/`unpin(ref, holder)`, `release(holder)`, `pinsOf(ref)`,
//!   `status()`, `gc(targetBytes?)`, `setCap(capBytes?)`, `fileOf(ref)`.
//! - `close()` runs after every call before it and drops the index, so a stopped server holds
//!   no file in the cache; every later call rejects with `CACHE_IO {reason: io}`.

mod adopt;
mod commit;
mod index;
mod store;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use fin_core::CoreError;
use fin_core::analysis::{ArtifactKind, ArtifactRef, BuiltinArtifactKind, Recipe, RuntimeClass};
use napi::bindgen_prelude::*;
use napi_derive::napi;
use serde_json::json;

use crate::worker::Worker;
use crate::{guarded, reject};
use commit::CommitArgs;
use store::Cache;

/// The server's analysis cache (module docs).
#[napi]
pub struct AnalysisCache {
    /// `None` once closed.
    cache: Arc<Mutex<Option<Cache>>>,
    worker: Worker,
    root: PathBuf,
    report: String,
}

fn bytes_arg(field: &str, v: Option<f64>) -> Result<Option<u64>> {
    match v {
        None => Ok(None),
        Some(n) if n.is_finite() && n >= 0.0 => Ok(Some(n as u64)),
        Some(_) => Err(reject(
            CoreError::new(
                "INVALID_REQUEST",
                format!("{field} is a number of bytes, 0 or more"),
            )
            .with_details(json!({ "field": field, "reason": "analysisCache" })),
        )),
    }
}

fn parse<T: serde::de::DeserializeOwned>(
    field: &str,
    text: &str,
) -> std::result::Result<T, CoreError> {
    serde_json::from_str(text).map_err(|e| {
        CoreError::new("INVALID_REQUEST", format!("{field} does not parse: {e}"))
            .with_details(json!({ "field": field, "reason": "analysisCache" }))
    })
}

fn json_of(value: &impl serde::Serialize) -> std::result::Result<String, CoreError> {
    serde_json::to_string(value).map_err(|e| CoreError::new("INTERNAL", e.to_string()))
}

/// `CACHE_IO {reason: io}`: a call after `close`.
fn closed() -> napi::Error {
    reject(
        CoreError::new("CACHE_IO", "the analysis cache is closed")
            .with_details(json!({ "reason": "io", "cache": "analysis" })),
    )
}

impl AnalysisCache {
    /// Runs `f` on the cache thread with the cache and settles the promise with its value.
    fn run<'e, T: ToNapiValue + Send + 'static>(
        &self,
        env: &'e Env,
        f: impl FnOnce(&mut Cache) -> std::result::Result<T, CoreError> + Send + 'static,
    ) -> Result<Object<'e>> {
        let (deferred, promise) = env.create_deferred::<T, _>()?;
        let cache = self.cache.clone();
        self.worker.submit(Box::new(move || {
            let done = guarded(
                || {
                    let mut c = cache.lock().unwrap_or_else(|p| p.into_inner());
                    f(c.as_mut().ok_or_else(closed)?).map_err(reject)
                },
                || {},
            );
            match done {
                Ok(v) => deferred.resolve(move |_env| Ok(v)),
                Err(e) => deferred.reject(e),
            }
        }))?;
        Ok(promise)
    }
}

fn kind_arg(kind: &str) -> std::result::Result<ArtifactKind, CoreError> {
    BuiltinArtifactKind::from_name(kind)
        .map(ArtifactKind::from)
        .ok_or_else(|| {
            CoreError::new(
                "INVALID_REQUEST",
                format!("{kind:?} is not an artifact kind"),
            )
            .with_details(json!({ "field": "kind", "reason": "analysisCache" }))
        })
}

/// `ar:<kind>:<hex16>` of `recipeJson` (fin-core's canonical JSON and BLAKE3: the one
/// implementation, so finisherd never re-implements it; Decision 1). `INVALID_REQUEST` for a
/// recipe the canonical form refuses or an unknown kind.
#[napi(catch_unwind)]
pub fn analysis_artifact_ref(recipe_json: String, kind: String) -> Result<String> {
    let recipe: Recipe = parse("recipe", &recipe_json).map_err(reject)?;
    recipe.check().map_err(reject)?;
    let kind = kind_arg(&kind).map_err(reject)?;
    Ok(recipe.artifact_ref(kind).to_string())
}

/// Opens the analysis cache of `serverData` (`cache/analysis/`, created) with a cap of
/// `capBytes` (absent: 2 GiB): the index (replaced when damaged or of another version), then the
/// adoption of what a crash left. Rejects with `CACHE_IO` when the directory or the index cannot
/// be made.
#[napi(catch_unwind, ts_return_type = "Promise<AnalysisCache>")]
pub fn analysis_cache_open<'e>(
    env: &'e Env,
    server_data: String,
    cap_bytes: Option<f64>,
) -> Result<Object<'e>> {
    let cap = bytes_arg("capBytes", cap_bytes)?;
    let worker = Worker::spawn_named("fin-node-analysis")?;
    let (deferred, promise) = env.create_deferred::<AnalysisCache, _>()?;
    let keep = worker.clone();
    worker.submit(Box::new(move || {
        let opened = guarded(
            || {
                let (cache, adopted) =
                    Cache::open(std::path::Path::new(&server_data), cap, None).map_err(reject)?;
                let report = json_of(&adopted).map_err(reject)?;
                Ok((cache, report))
            },
            || {},
        );
        match opened {
            Ok((cache, report)) => deferred.resolve(move |_env| {
                Ok(AnalysisCache {
                    root: cache.root().to_path_buf(),
                    cache: Arc::new(Mutex::new(Some(cache))),
                    worker: keep,
                    report,
                })
            }),
            Err(e) => deferred.reject(e),
        }
    }))?;
    Ok(promise)
}

#[napi]
impl AnalysisCache {
    /// What the adoption at open did: `{adopted, deleted, dropped, indexReplaced, warnings}` JSON.
    #[napi(catch_unwind)]
    pub fn open_report(&self) -> String {
        self.report.clone()
    }

    /// Closes the cache once every call before it is done (module docs). Closing again does
    /// nothing.
    #[napi(catch_unwind, ts_return_type = "Promise<void>")]
    pub fn close<'e>(&self, env: &'e Env) -> Result<Object<'e>> {
        let (deferred, promise) = env.create_deferred::<(), _>()?;
        let cache = self.cache.clone();
        self.worker.submit(Box::new(move || {
            let done = guarded(
                || {
                    let dropped = cache.lock().unwrap_or_else(|p| p.into_inner()).take();
                    drop(dropped);
                    Ok(())
                },
                || {},
            );
            match done {
                Ok(()) => deferred.resolve(|_env| Ok(())),
                Err(e) => deferred.reject(e),
            }
        }))?;
        Ok(promise)
    }

    /// The artifact file of `ref` (whether or not it exists); `null` for a malformed ref. The
    /// host's own path: never handed to a plugin (Task 16 copies the file into a job's `in/`).
    #[napi(catch_unwind)]
    pub fn file_of(&self, artifact: String) -> Option<String> {
        ArtifactRef::parse(&artifact).ok().map(|r| {
            self.root
                .join(&*r.kind.as_str())
                .join(format!("{}.json", r.hex16))
                .to_string_lossy()
                .into_owned()
        })
    }

    /// Commits one artifact: `argsJson` is `{outDir, file, bytes, contentBlake3, artifact,
    /// recipe, durationMs, projects?}`; resolves to `{entry, existed}` JSON. Call it only once
    /// the job's process has exited (pl §3.5 rule 2).
    #[napi(catch_unwind, ts_return_type = "Promise<string>")]
    pub fn commit<'e>(&self, env: &'e Env, args_json: String) -> Result<Object<'e>> {
        self.run(env, move |c| {
            let args: CommitArgs = parse("args", &args_json)?;
            json_of(&c.commit(&args)?)
        })
    }

    /// The entry's JSON, its last use set to now; `null` when there is none (or, with
    /// `projectId`, when it does not serve that project).
    #[napi(catch_unwind, ts_return_type = "Promise<string | null>")]
    pub fn get<'e>(
        &self,
        env: &'e Env,
        artifact: String,
        project_id: Option<String>,
    ) -> Result<Object<'e>> {
        self.run(env, move |c| {
            c.get(&artifact, project_id.as_deref())?
                .map(|e| json_of(&e))
                .transpose()
        })
    }

    /// The newest entry of `kind` made from `fingerprint` (with `runtimeJson`, of that runtime
    /// class; with `projectId`, serving it); `null` when there is none.
    #[napi(catch_unwind, ts_return_type = "Promise<string | null>")]
    pub fn find<'e>(
        &self,
        env: &'e Env,
        fingerprint: String,
        kind: String,
        runtime_json: Option<String>,
        project_id: Option<String>,
    ) -> Result<Object<'e>> {
        self.run(env, move |c| {
            let kind = kind_arg(&kind)?;
            let runtime: Option<RuntimeClass> = runtime_json
                .as_deref()
                .map(|t| parse("runtime", t))
                .transpose()?;
            c.find(&fingerprint, kind, runtime.as_ref(), project_id.as_deref())?
                .map(|e| json_of(&e))
                .transpose()
        })
    }

    /// Records that `ref` serves `projectId`; false when there is no such entry.
    #[napi(catch_unwind, ts_return_type = "Promise<boolean>")]
    pub fn serve<'e>(
        &self,
        env: &'e Env,
        project_id: String,
        artifact: String,
    ) -> Result<Object<'e>> {
        self.run(env, move |c| c.serve(&project_id, &artifact))
    }

    #[napi(catch_unwind, ts_return_type = "Promise<string[]>")]
    pub fn projects_of<'e>(&self, env: &'e Env, artifact: String) -> Result<Object<'e>> {
        self.run(env, move |c| c.projects_of(&artifact))
    }

    /// Pins `ref` for `holder` (`job:<id>`, `project:<id>`); false when there is no such entry.
    #[napi(catch_unwind, ts_return_type = "Promise<boolean>")]
    pub fn pin<'e>(&self, env: &'e Env, artifact: String, holder: String) -> Result<Object<'e>> {
        self.run(env, move |c| c.pin(&artifact, &holder))
    }

    #[napi(catch_unwind, ts_return_type = "Promise<boolean>")]
    pub fn unpin<'e>(&self, env: &'e Env, artifact: String, holder: String) -> Result<Object<'e>> {
        self.run(env, move |c| c.unpin(&artifact, &holder))
    }

    /// Removes every pin of `holder`; how many.
    #[napi(catch_unwind, ts_return_type = "Promise<number>")]
    pub fn release<'e>(&self, env: &'e Env, holder: String) -> Result<Object<'e>> {
        self.run(env, move |c| c.release(&holder).map(|n| n as f64))
    }

    #[napi(catch_unwind, ts_return_type = "Promise<string[]>")]
    pub fn pins_of<'e>(&self, env: &'e Env, artifact: String) -> Result<Object<'e>> {
        self.run(env, move |c| c.pins_of(&artifact))
    }

    /// `{entries, bytes, capBytes, pinned, byKind}` JSON.
    #[napi(catch_unwind, ts_return_type = "Promise<string>")]
    pub fn status<'e>(&self, env: &'e Env) -> Result<Object<'e>> {
        self.run(env, |c| json_of(&c.status()?))
    }

    /// Evicts unpinned entries, least recently used first, down to `targetBytes` (at most the
    /// cap; the cap when absent); `{evicted, freedBytes, bytes}` JSON.
    #[napi(catch_unwind, ts_return_type = "Promise<string>")]
    pub fn gc<'e>(&self, env: &'e Env, target_bytes: Option<f64>) -> Result<Object<'e>> {
        let target = bytes_arg("targetBytes", target_bytes)?;
        self.run(env, move |c| json_of(&c.gc(target)?))
    }

    /// Sets the cap (`analysis.cacheMaxGiB`; absent: 2 GiB) and evicts down to it.
    #[napi(catch_unwind, ts_return_type = "Promise<string>")]
    pub fn set_cap<'e>(&self, env: &'e Env, cap_bytes: Option<f64>) -> Result<Object<'e>> {
        let cap = bytes_arg("capBytes", cap_bytes)?;
        self.run(env, move |c| json_of(&c.set_cap(cap)?))
    }
}
