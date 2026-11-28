//! The napi `MediaCache` (6B-1 plan Task 13; sub-project 6 spec §7.2): the server's media cache
//! at `<server-data>/cache/media/`, written by `fin-node` only. Every call runs in order on the
//! cache's own thread (`fin-node-cache`) and settles a promise; values cross as JSON. The
//! cache itself is napi-free ([`state::Cache`]; `tests/media_cache.rs` drives it directly).
//!
//! - `mediaCacheOpen(serverData, capBytes?)` opens it (the index, then the adoption at start)
//!   and resolves to a `MediaCache`; `openReport()` says what the adoption did.
//! - `lookup(key)` (touches the last use), `serve(key, projects)` (a consumer's hit: the
//!   projects it serves, pinned for the open ones), `commit(jobOutDir, key, projects)` (index
//!   synced, rename, then insert; `commit.rs`), `pin`/`unpin(key, holder)`, `release(holder)`,
//!   `pinProject`/`unpinProject(projectId)`, `entriesFor(fingerprint)`, `projectsOf(key)`,
//!   `status()`, `gc(targetBytes?)`, `setCap(capBytes?)`, `entryDir(key)`, and
//!   `readFile(key, file, offset, len)` (an entry's listed file for HTTP; `read.rs`).
//!
//! - `attachProxies(inDir, holder, projects)` lists, in a job's `in/manifest.json`, the `1080`
//!   proxy of each asset's fingerprint the index holds, pinned for `holder` and serving
//!   `projects` (`proxies.rs`, Task 16); `currentProxy(fingerprint, projects)` answers the
//!   one it would list, unpinned for a job (Task 15's planner).
//! - `attachPcm(inDir, holder, projects)` lists, in a `media.listen` job's manifest, the `pcm48`
//!   entry of each asset's fingerprint, likewise pinned and serving (`pcm.rs`, 6C Task 21).
//!
//! - `close()` runs after every call before it and drops the index (`index.db`), so a stopped
//!   server holds no file in the cache (Windows cannot delete an open SQLite file); every call
//!   after it that reads the index rejects with `CACHE_IO {reason: io}`. A garbage-collected
//!   cache closes the same way.
//!
//! Eviction runs after each commit (here) and every 10 minutes (finisherd's timer calls `gc`).

mod adopt;
mod commit;
mod evict;
mod index;
mod pcm;
mod proxies;
mod read;
mod state;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use fin_core::CoreError;
use fin_media::cache::CacheKey;
use fin_media::jobs::ProxyTier;
use napi::bindgen_prelude::*;
use napi_derive::napi;
use serde_json::json;

use super::inputs;
use crate::worker::Worker;
use crate::{guarded, reject};
use state::Cache;

/// The tiers a media job's manifest lists: what a look reads (plan 6B-1 Task 16).
const LISTED_TIERS: &[ProxyTier] = &[ProxyTier::Preview];

/// The server's media cache (module docs).
#[napi]
pub struct MediaCache {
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
                "INVALID_OP",
                format!("{field} is a number of bytes, 0 or more"),
            )
            .with_details(json!({ "field": field, "reason": "mediaCache" })),
        )),
    }
}

impl MediaCache {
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

/// `CACHE_IO {reason: io}`: a call after `close`.
fn closed() -> napi::Error {
    reject(
        CoreError::new("CACHE_IO", "the media cache is closed")
            .with_details(json!({ "reason": "io" })),
    )
}

fn json_of(value: &impl serde::Serialize) -> std::result::Result<String, CoreError> {
    serde_json::to_string(value).map_err(|e| CoreError::new("INTERNAL", e.to_string()))
}

/// Opens the media cache of `serverData` (`cache/media/`, created) with a cap of `capBytes`
/// (absent: `min(50 GiB, 15 % of the volume)`): the index (replaced when damaged or of another
/// version), then the adoption of what a crash left. Rejects with `CACHE_IO` when the
/// directory or the index cannot be made.
#[napi(catch_unwind, ts_return_type = "Promise<MediaCache>")]
pub fn media_cache_open<'e>(
    env: &'e Env,
    server_data: String,
    cap_bytes: Option<f64>,
) -> Result<Object<'e>> {
    let cap = bytes_arg("capBytes", cap_bytes)?;
    let worker = Worker::spawn_named("fin-node-cache")?;
    let (deferred, promise) = env.create_deferred::<MediaCache, _>()?;
    let keep = worker.clone();
    worker.submit(Box::new(move || {
        let opened = guarded(
            || {
                let (cache, adopted) =
                    Cache::open(std::path::Path::new(&server_data), cap, None).map_err(reject)?;
                let report = json!({
                    "adopted": adopted.adopted,
                    "deleted": adopted.deleted,
                    "dropped": adopted.dropped,
                    "indexReplaced": adopted.index_replaced,
                    "warnings": adopted.warnings,
                })
                .to_string();
                Ok((cache, report))
            },
            || {},
        );
        match opened {
            Ok((cache, report)) => deferred.resolve(move |_env| {
                Ok(MediaCache {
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
impl MediaCache {
    /// What the adoption at open did: `{adopted, deleted, dropped, indexReplaced, warnings}` JSON.
    #[napi(catch_unwind)]
    pub fn open_report(&self) -> String {
        self.report.clone()
    }

    /// Closes the cache once every call before it is done: the index is dropped and every call
    /// after it rejects with `CACHE_IO {reason: io}` (but `openReport` and `entryDir`, which read
    /// no index). Closing again does nothing.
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

    /// The cache's root: entry `k`'s directory is `<root>/<k[0..2]>/<k>` (the materialiser binds
    /// a job's `cache:<key>` inputs under it, #327).
    #[napi(getter)]
    pub fn root(&self) -> String {
        self.root.to_string_lossy().into_owned()
    }

    /// The directory of the entry `key` (whether or not it exists); `null` for a malformed key.
    #[napi(catch_unwind)]
    pub fn entry_dir(&self, key: String) -> Option<String> {
        CacheKey::parse(&key).ok().map(|k| {
            self.root
                .join(k.shard())
                .join(k.as_str())
                .to_string_lossy()
                .into_owned()
        })
    }

    /// The entry's `EntryMeta` JSON, its last use set to now; `null` when there is none. A hit
    /// records nothing else: the consumer then calls `serve` with the projects it serves (only a
    /// commit records them otherwise) and `pin`s the entry before it reads its files.
    #[napi(catch_unwind, ts_return_type = "Promise<string | null>")]
    pub fn lookup<'e>(&self, env: &'e Env, key: String) -> Result<Object<'e>> {
        self.run(env, move |c| {
            c.lookup(&key)?.map(|m| json_of(&m)).transpose()
        })
    }

    /// Commits `<jobOutDir>/<key>/` (fin-shm's checks, meta and file hashes verified, rename into
    /// place, then the row); resolves to the entry's `EntryMeta` JSON (the existing entry's when
    /// the key is already cached: first wins). `projects`: the projects the entry serves.
    #[napi(catch_unwind, ts_return_type = "Promise<string>")]
    pub fn commit<'e>(
        &self,
        env: &'e Env,
        job_out_dir: String,
        key: String,
        projects: Vec<String>,
    ) -> Result<Object<'e>> {
        self.run(env, move |c| {
            json_of(&c.commit(std::path::Path::new(&job_out_dir), &key, &projects)?)
        })
    }

    /// Records that `key` serves `projects` (each pinned while it is open here), as a commit
    /// does: a consumer's hit calls it; false when there is no such entry.
    #[napi(catch_unwind, ts_return_type = "Promise<boolean>")]
    pub fn serve<'e>(
        &self,
        env: &'e Env,
        key: String,
        projects: Vec<String>,
    ) -> Result<Object<'e>> {
        self.run(env, move |c| c.serve(&key, &projects))
    }

    /// Pins `key` for `holder` (`job:<id>`, `project:<id>`, `http:<n>`); false when there is no such entry.
    #[napi(catch_unwind, ts_return_type = "Promise<boolean>")]
    pub fn pin<'e>(&self, env: &'e Env, key: String, holder: String) -> Result<Object<'e>> {
        self.run(env, move |c| c.pin(&key, &holder))
    }

    /// Removes the entry `key` now unless a job or a response pins it: `removed`, `absent` or `held`.
    #[napi(
        catch_unwind,
        ts_return_type = "Promise<\"removed\" | \"absent\" | \"held\">"
    )]
    pub fn discard<'e>(&self, env: &'e Env, key: String) -> Result<Object<'e>> {
        self.run(env, move |c| c.discard(&key).map(str::to_owned))
    }

    #[napi(catch_unwind, ts_return_type = "Promise<boolean>")]
    pub fn unpin<'e>(&self, env: &'e Env, key: String, holder: String) -> Result<Object<'e>> {
        self.run(env, move |c| c.unpin(&key, &holder))
    }

    /// Pins every entry made from the source with `fingerprint` for `holder` (`refresh:<branch>:<txId>`,
    /// 6E Task 29); how many it newly pinned.
    #[napi(catch_unwind, ts_return_type = "Promise<number>")]
    pub fn pin_fingerprint<'e>(
        &self,
        env: &'e Env,
        fingerprint: String,
        holder: String,
    ) -> Result<Object<'e>> {
        self.run(env, move |c| {
            c.pin_fingerprint(&fingerprint, &holder).map(|n| n as f64)
        })
    }

    /// Removes every pin of `holder` (a job's end hook); how many.
    #[napi(catch_unwind, ts_return_type = "Promise<number>")]
    pub fn release<'e>(&self, env: &'e Env, holder: String) -> Result<Object<'e>> {
        self.run(env, move |c| c.release(&holder).map(|n| n as f64))
    }

    /// The project is open here: its entries are pinned until `unpinProject`; how many.
    #[napi(catch_unwind, ts_return_type = "Promise<number>")]
    pub fn pin_project<'e>(&self, env: &'e Env, project_id: String) -> Result<Object<'e>> {
        self.run(env, move |c| c.pin_project(&project_id).map(|n| n as f64))
    }

    #[napi(catch_unwind, ts_return_type = "Promise<number>")]
    pub fn unpin_project<'e>(&self, env: &'e Env, project_id: String) -> Result<Object<'e>> {
        self.run(env, move |c| c.unpin_project(&project_id).map(|n| n as f64))
    }

    /// The `EntryMeta[]` JSON of the entries made from the source with `fingerprint`.
    #[napi(catch_unwind, ts_return_type = "Promise<string>")]
    pub fn entries_for<'e>(&self, env: &'e Env, fingerprint: String) -> Result<Object<'e>> {
        self.run(env, move |c| json_of(&c.entries_for(&fingerprint)?))
    }

    /// Up to `len` bytes (at most 1 MiB) of the entry file `file` from `offset`, opened without
    /// following a link; empty at or past its end; `null` when the entry lists no such file
    /// (spec §7.3). `SHM_REFUSED` when the file is a link or larger than listed.
    #[napi(catch_unwind, ts_return_type = "Promise<Buffer | null>")]
    pub fn read_file<'e>(
        &self,
        env: &'e Env,
        key: String,
        file: String,
        offset: f64,
        len: f64,
    ) -> Result<Object<'e>> {
        let offset = bytes_arg("offset", Some(offset))?.unwrap_or(0);
        let len = bytes_arg("len", Some(len))?.unwrap_or(0);
        self.run(env, move |c| {
            Ok(c.read_file(&key, &file, offset, len)?.map(Buffer::from))
        })
    }

    /// Fills the `proxies` of the assets in the job's `in/manifest.json` (`inDir`, written by
    /// `prepareMediaJob`) from the index: each asset's fingerprint's current `1080` proxy, named
    /// as an input (`cache:<key>`, added to `in/inputs.json`; the materialiser binds it under
    /// [`MediaCache::root`]), pinned for `holder` (`job:<id>`; release it when the job ends) and
    /// serving `projects` (the job's: `serve`, pinned for those open). Resolves to the inputs
    /// added. Assets with no proxy are left as they are.
    #[napi(catch_unwind, ts_return_type = "Promise<string[]>")]
    pub fn attach_proxies<'e>(
        &self,
        env: &'e Env,
        in_dir: String,
        holder: String,
        projects: Vec<String>,
    ) -> Result<Object<'e>> {
        self.run(env, move |c| {
            let dir = std::path::Path::new(&in_dir);
            let mut manifest = inputs::read_manifest(dir)?;
            let fingerprints: Vec<String> = manifest
                .assets
                .iter()
                .map(|a| a.fingerprint.clone())
                .collect();
            let found = c.proxies_for(&fingerprints, &holder, &projects, LISTED_TIERS)?;
            let mut list = inputs::read_inputs(dir)?;
            inputs::with_proxies(&mut manifest, &mut list, &found)?;
            if !found.is_empty() {
                inputs::write_json(dir, "manifest.json", &manifest)?;
                inputs::write_json(dir, "inputs.json", &list)?;
            }
            Ok(found
                .values()
                .flatten()
                .map(|p| p.input.to_string())
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>())
        })
    }

    /// Fills the manifest's `pcm` (by asset id) of the job's `in/manifest.json` (`inDir`, written
    /// by `prepareListenJob`) from the index: each asset's fingerprint's current `pcm48` entry,
    /// named as an input (`cache:<key>`, added to `in/inputs.json`), pinned for `holder`
    /// (`job:<id>`; release it when the job ends) and serving `projects`. Resolves to the inputs
    /// added. Assets with no entry are left out (6C Task 21).
    #[napi(catch_unwind, ts_return_type = "Promise<string[]>")]
    pub fn attach_pcm<'e>(
        &self,
        env: &'e Env,
        in_dir: String,
        holder: String,
        projects: Vec<String>,
    ) -> Result<Object<'e>> {
        self.run(env, move |c| {
            let dir = std::path::Path::new(&in_dir);
            let mut manifest = inputs::read_manifest(dir)?;
            let fingerprints: Vec<String> = manifest
                .assets
                .iter()
                .map(|a| a.fingerprint.clone())
                .collect();
            let found = c.pcm_for(&fingerprints, &holder, &projects)?;
            let mut list = inputs::read_inputs(dir)?;
            inputs::with_pcm(&mut manifest, &mut list, &found)?;
            if !found.is_empty() {
                inputs::write_json(dir, "manifest.json", &manifest)?;
                inputs::write_json(dir, "inputs.json", &list)?;
            }
            Ok(found
                .values()
                .map(|p| p.input.to_string())
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>())
        })
    }

    /// The `EntryMeta` JSON of `fingerprint`'s current `1080` proxy (the one `attachProxies`
    /// would list), serving `projects`; `null` when the cache holds none. `media.thumbs` plans
    /// from it when the original is not read (6B-1 Task 15, review).
    #[napi(catch_unwind, ts_return_type = "Promise<string | null>")]
    pub fn current_proxy<'e>(
        &self,
        env: &'e Env,
        fingerprint: String,
        projects: Vec<String>,
    ) -> Result<Object<'e>> {
        self.run(env, move |c| {
            c.current_proxy(&fingerprint, ProxyTier::Preview, &projects)?
                .map(|m| json_of(&m))
                .transpose()
        })
    }

    /// The projects `key` serves (reach, spec §7.3).
    #[napi(catch_unwind, ts_return_type = "Promise<string[]>")]
    pub fn projects_of<'e>(&self, env: &'e Env, key: String) -> Result<Object<'e>> {
        self.run(env, move |c| c.projects_of(&key))
    }

    /// The `CacheStatus` JSON.
    #[napi(catch_unwind, ts_return_type = "Promise<string>")]
    pub fn status<'e>(&self, env: &'e Env) -> Result<Object<'e>> {
        self.run(env, |c| json_of(&c.status()?))
    }

    /// Evicts unpinned entries, least recently used first, down to `targetBytes` (at most the
    /// cap; the cap when absent); the `CacheGcResult` JSON.
    #[napi(catch_unwind, ts_return_type = "Promise<string>")]
    pub fn gc<'e>(&self, env: &'e Env, target_bytes: Option<f64>) -> Result<Object<'e>> {
        let target = bytes_arg("targetBytes", target_bytes)?;
        self.run(env, move |c| json_of(&c.gc(target)?))
    }

    /// Sets the cap (`media.cacheMaxGiB`; absent: the default) and evicts down to it; the
    /// `CacheGcResult` JSON.
    #[napi(catch_unwind, ts_return_type = "Promise<string>")]
    pub fn set_cap<'e>(&self, env: &'e Env, cap_bytes: Option<f64>) -> Result<Object<'e>> {
        let cap = bytes_arg("capBytes", cap_bytes)?;
        self.run(env, move |c| json_of(&c.set_cap(cap)?))
    }

    /// The holders of `key`'s pins.
    #[napi(catch_unwind, ts_return_type = "Promise<string[]>")]
    pub fn pins_of<'e>(&self, env: &'e Env, key: String) -> Result<Object<'e>> {
        self.run(env, move |c| c.pins_of(&key))
    }
}

#[cfg(feature = "test-hooks")]
#[napi]
impl MediaCache {
    /// Test builds only: `{stopAfterRename?, freeBytes?}` (a commit stops between its rename
    /// and its insert; the free-space check before a move reads `freeBytes`).
    #[napi(catch_unwind, ts_return_type = "Promise<void>")]
    pub fn set_faults_for_test<'e>(&self, env: &'e Env, faults_json: String) -> Result<Object<'e>> {
        self.run(env, move |c| {
            let v: serde_json::Value = serde_json::from_str(&faults_json)
                .map_err(|e| CoreError::new("INTERNAL", e.to_string()))?;
            c.faults.stop_after_rename = v["stopAfterRename"].as_bool().unwrap_or(false);
            c.faults.free_bytes = v["freeBytes"].as_u64();
            Ok(())
        })
    }
}
