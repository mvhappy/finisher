//! The model manager's native half (plan 8C Task 13, Decision 10): `ModelStore` over the store
//! on disk ([`store`]) and the fetcher ([`fetch`]). Rows, the `autoFetch` switch, who may ask
//! and which stages a model serves are `finisherd`'s (`apps/finisherd/src/analysis/models.ts`).
//! Values cross as JSON; a file identity's integers can exceed 2⁵³, so `finisherd` keeps the
//! `verified` JSON as text and hands it back unparsed.

pub(crate) mod fetch;
mod fetch_log;
pub(crate) mod settle;
pub(crate) mod store;
#[cfg(windows)]
mod win_identity;

use std::path::Path;
use std::sync::{Arc, Mutex};

use fin_core::CoreError;
use fin_fetch::{Http, HttpOptions, ModelPolicy};
use napi::bindgen_prelude::*;
use napi::threadsafe_function::{ThreadsafeFunction, ThreadsafeFunctionCallMode};
use napi_derive::napi;
use serde::Deserialize;
use serde_json::json;

use crate::{encode, guarded, reject};
use fetch::{BACKOFF, FetchConfig, Fetcher, MAX_DOWNLOADS, ModelStatus, origins_for};
use store::{FileIdentity, ModelSpec, Store};

type EventFn = ThreadsafeFunction<String, (), String, Status, false, true>;

/// `ModelStore.open`'s options.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OpenOptions {
    /// The models still being fetched: their temp directories survive the sweep.
    #[serde(default)]
    keep: Vec<String>,
    /// The server data folder: its journal gets a `model.fetch` per fetch (none when absent).
    #[serde(default)]
    server_data: Option<String>,
    /// `test-hooks` builds only: `[host, address]` pairs answered and admitted, the test
    /// server's CA (PEM), and shorter backoff.
    #[serde(default)]
    test_hooks: Option<TestHooksJson>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(not(feature = "test-hooks"), allow(dead_code))]
struct TestHooksJson {
    #[serde(default)]
    resolve: Vec<(String, String)>,
    #[serde(default)]
    ca_pem: Option<String>,
    #[serde(default)]
    backoff_ms: Option<Vec<u64>>,
}

fn bad(what: &str, e: impl std::fmt::Display) -> Error {
    reject(CoreError::new("INVALID_REQUEST", format!("{what}: {e}")))
}

fn parse<T: serde::de::DeserializeOwned>(what: &str, s: &str) -> Result<T> {
    serde_json::from_str(s).map_err(|e| bad(what, e))
}

#[cfg(feature = "test-hooks")]
fn hooked(h: &TestHooksJson) -> Result<fin_fetch::TestHooks> {
    use base64::Engine;
    let mut pairs = Vec::new();
    for (host, ip) in &h.resolve {
        let ip: std::net::IpAddr = ip.parse().map_err(|e| bad("testHooks.resolve", e))?;
        pairs.push((host.to_ascii_lowercase(), ip));
    }
    let mut roots = Vec::new();
    if let Some(pem) = &h.ca_pem {
        let body: String = pem.lines().filter(|l| !l.starts_with("-----")).collect();
        roots.push(
            base64::engine::general_purpose::STANDARD
                .decode(body.trim())
                .map_err(|e| bad("testHooks.caPem", e))?,
        );
    }
    let answers = pairs.clone();
    Ok(fin_fetch::TestHooks {
        resolve: Some(Arc::new(move |host: &str| {
            let ips: Vec<std::net::IpAddr> = answers
                .iter()
                .filter(|(h, _)| h == host)
                .map(|(_, ip)| *ip)
                .collect();
            if ips.is_empty() {
                Err(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!("no test address for {host}"),
                ))
            } else {
                Ok(ips)
            }
        })),
        admit: pairs,
        roots,
    })
}

fn config(opts: &OpenOptions) -> Result<FetchConfig> {
    let backoff = BACKOFF.to_vec();
    let Some(h) = &opts.test_hooks else {
        return Ok(FetchConfig {
            backoff,
            max_downloads: MAX_DOWNLOADS,
            http: Arc::new(|spec: &ModelSpec| model_http(spec, None)),
        });
    };
    #[cfg(feature = "test-hooks")]
    {
        let hooks = hooked(h)?;
        let backoff = h.backoff_ms.as_ref().map_or(backoff, |b| {
            b.iter()
                .map(|ms| std::time::Duration::from_millis(*ms))
                .collect()
        });
        Ok(FetchConfig {
            backoff,
            max_downloads: MAX_DOWNLOADS,
            http: Arc::new(move |spec: &ModelSpec| model_http(spec, Some(hooks.clone()))),
        })
    }
    #[cfg(not(feature = "test-hooks"))]
    {
        let _ = h;
        Err(bad("testHooks", "this build of fin-node has no test hooks"))
    }
}

#[cfg(feature = "test-hooks")]
type Hooks = fin_fetch::TestHooks;
#[cfg(not(feature = "test-hooks"))]
type Hooks = ();

#[cfg_attr(not(feature = "test-hooks"), allow(unused_variables))]
fn model_http(spec: &ModelSpec, hooks: Option<Hooks>) -> Http {
    let policy = ModelPolicy::new(origins_for(spec));
    #[cfg(feature = "test-hooks")]
    let policy = match hooks {
        Some(h) => policy.with_hooks(h),
        None => policy,
    };
    Http::new(HttpOptions {
        user_agent: concat!("finisher-models/", env!("CARGO_PKG_VERSION")).to_string(),
        allow_loopback_http: false,
        proxy_from_env: false,
        policy: Some(policy),
    })
}

/// A status as JSON, its `verified` identities as one JSON string (their integers can exceed
/// 2⁵³, so `finisherd` stores the text and hands it back unparsed).
fn wire(s: &ModelStatus) -> Result<String> {
    let verified = s.verified.as_ref().map(encode).transpose()?;
    encode(&fin_plugin_api::ModelEvent {
        sha256: s.sha256.clone(),
        id: s.id.clone(),
        state: s.state,
        received: s.received,
        bytes: s.bytes,
        error: s.error.clone(),
        verified,
    })
}

/// Runs `f` on its own thread (a download or a multi-GB hash takes minutes; the libuv pool is
/// not held) and settles the promise with its string.
fn off_thread<'e>(
    env: &'e Env,
    f: impl FnOnce() -> Result<String> + Send + 'static,
) -> Result<Object<'e>> {
    let (deferred, promise) = env.create_deferred::<String, _>()?;
    std::thread::Builder::new()
        .name("fin-node-models-call".to_string())
        .spawn(move || match guarded(f, || {}) {
            Ok(s) => deferred.resolve(move |_env| Ok(s)),
            Err(e) => deferred.reject(e),
        })
        .map_err(|e| {
            reject(CoreError::new(
                "INTERNAL",
                format!("cannot start a model thread: {e}"),
            ))
        })?;
    Ok(promise)
}

/// The server's model store, `<server-data>/plugins/models/`.
#[napi]
pub struct ModelStore {
    fetcher: Arc<Fetcher>,
    events: Arc<Mutex<Option<EventFn>>>,
}

#[napi]
impl ModelStore {
    /// Opens the store at `root` and sweeps its temp directories (keeping `keep`'s).
    #[napi(factory, catch_unwind)]
    pub fn open(root: String, options: Option<String>) -> Result<ModelStore> {
        let opts: OpenOptions = match options {
            Some(o) => parse("options", &o)?,
            None => OpenOptions::default(),
        };
        let cfg = config(&opts)?;
        let store = Arc::new(Store::open(Path::new(&root)).map_err(reject)?);
        store.sweep(&opts.keep);
        let events: Arc<Mutex<Option<EventFn>>> = Arc::new(Mutex::new(None));
        let ev = events.clone();
        let listener = Arc::new(move |s: &ModelStatus| {
            let Ok(json) = wire(s) else {
                return;
            };
            if let Some(cb) = ev
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .as_ref()
            {
                cb.call(json, ThreadsafeFunctionCallMode::NonBlocking);
            }
        });
        let fetcher = Arc::new(Fetcher::new(store, cfg, listener));
        if let Some(dir) = &opts.server_data {
            let log = fetch_log::FetchLog::new(Path::new(dir));
            fetcher.set_reporter(Arc::new(move |r| log.record(r)));
        }
        Ok(ModelStore { fetcher, events })
    }

    /// Every status change (`ModelStatus` JSON). Does not keep the process alive.
    #[napi(catch_unwind, ts_args_type = "callback: (json: string) => void")]
    pub fn on_event(&self, callback: EventFn) {
        *self
            .events
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(callback);
    }

    /// A manifest `ModelRef` (JSON) of `plugin` from `source` as the spec the other calls take.
    #[napi(catch_unwind)]
    pub fn spec_of(model_ref: String, plugin: String, source: String) -> Result<String> {
        let r: fin_plugin_api::manifest::ModelRef = parse("modelRef", &model_ref)?;
        encode(&ModelSpec::from_ref(&r, &plugin, &source).map_err(reject)?)
    }

    /// Fetches a model (or joins its fetch); resolves with its last status, `ready` or `failed`.
    #[napi(ts_return_type = "Promise<string>")]
    pub fn fetch<'e>(&self, env: &'e Env, spec: String) -> Result<Object<'e>> {
        let spec: ModelSpec = parse("spec", &spec)?;
        spec.check().map_err(reject)?;
        // Registered now, so `status()` sees it before this call returns.
        let handle = self.fetcher.fetch(spec);
        off_thread(env, move || wire(&handle.wait()))
    }

    /// Checks a placed model against its recorded identities (the `verified` JSON), or joins
    /// its running fetch or check; a failed digest deletes its files.
    #[napi(ts_return_type = "Promise<string>")]
    pub fn reverify<'e>(
        &self,
        env: &'e Env,
        spec: String,
        recorded: Option<String>,
    ) -> Result<Object<'e>> {
        let spec: ModelSpec = parse("spec", &spec)?;
        spec.check().map_err(reject)?;
        let recorded: Option<Vec<FileIdentity>> =
            recorded.map(|r| parse("recorded", &r)).transpose()?;
        // Registered now, so `status()` sees it and a fetch joins it before this call returns.
        let handle = self.fetcher.start_reverify(&spec, recorded.as_deref());
        off_thread(env, move || wire(&handle.wait()))
    }

    /// After a job that used the model: `ANALYSIS_FAILED {stage: model}` when a file changed.
    #[napi(catch_unwind)]
    pub fn after_job(&self, spec: String, recorded: String) -> Result<()> {
        let spec: ModelSpec = parse("spec", &spec)?;
        let recorded: Vec<FileIdentity> = parse("recorded", &recorded)?;
        self.fetcher
            .store()
            .after_job(&spec, &recorded)
            .map_err(reject)
    }

    /// Stops a model's running download, keeping what arrived for the next fetch to resume
    /// (8C Task 29: its choice taken back). Whether one was running.
    #[napi(catch_unwind)]
    pub fn cancel(&self, sha256: String) -> bool {
        self.fetcher.cancel(&sha256)
    }

    /// The bytes a stopped download kept for resume (8C Task 29); 0 when none.
    #[napi(catch_unwind)]
    // The model store's own temp directory under server data, never a library path (the
    // crate's clippy-allow.json lists `src/models`).
    #[allow(clippy::disallowed_methods)]
    pub fn partial_bytes(&self, sha256: String) -> f64 {
        // Its `.part` files and the whole files beside them, not the `part.json` notes.
        let Ok(entries) = std::fs::read_dir(self.fetcher.store().tmp_dir(&sha256)) else {
            return 0.0;
        };
        entries
            .filter_map(std::result::Result::ok)
            .filter(|e| !e.file_name().to_string_lossy().ends_with(".part.json"))
            .filter_map(|e| e.metadata().ok())
            .filter(|m| m.is_file())
            .map(|m| m.len())
            .sum::<u64>() as f64
    }

    /// Deletes a model's files (the caller has checked that nothing uses it).
    #[napi(catch_unwind)]
    pub fn remove(&self, sha256: String) -> Result<()> {
        self.fetcher.store().remove(&sha256).map_err(reject)
    }

    /// The models being fetched (`ModelStatus[]` JSON).
    #[napi(catch_unwind)]
    pub fn status(&self) -> Result<String> {
        let all: Vec<String> = self
            .fetcher
            .status()
            .iter()
            .map(wire)
            .collect::<Result<_>>()?;
        Ok(format!("[{}]", all.join(",")))
    }

    /// A job's read-only grants on these models (`[{path, mode}]` JSON).
    #[napi(catch_unwind)]
    pub fn grants(&self, shas: Vec<String>) -> Result<String> {
        let grants: Vec<_> = self
            .fetcher
            .store()
            .grants(&shas)
            .into_iter()
            .map(|g| json!({ "path": g.path, "mode": "read" }))
            .collect();
        encode(&grants)
    }

    /// What a job is told of a model (`{id, sha256, files}` JSON; no directory, arch D46).
    #[napi(catch_unwind)]
    pub fn paths(&self, spec: String) -> Result<String> {
        let spec: ModelSpec = parse("spec", &spec)?;
        encode(&self.fetcher.store().paths(&spec))
    }

    /// A placed model's `model.json`, or `null`.
    #[napi(catch_unwind)]
    pub fn model_json(&self, sha256: String) -> Result<Option<String>> {
        self.fetcher
            .store()
            .model_json(&sha256)
            .map(|m| encode(&m))
            .transpose()
    }
}
