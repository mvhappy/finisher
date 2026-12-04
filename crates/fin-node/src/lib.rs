//! napi-rs binding exposing `fin-store`, `fin-probe`, the server's fonts (`fin-fonts`,
//! `fin-text`: the [`fonts`] manager, `FontManager`), its diagnostics journal
//! (`fin-journal`: [`journal`], `Journal`), its plugin store (`fin-registry`: [`registry`],
//! `Registry`, `validateManifest`) and its job host (`fin-jobhost`: [`jobhost`], `JobHost`,
//! `validateJobParams`) to Node as `@finisher/fin-node`.
//!
//! # Threads
//!
//! No call runs on the JS thread. Values cross the boundary as JSON strings.
//! - **Short calls** (`head`, `commit`, `snapshot`, `opsSince`, `status`, `txGet`, the
//!   acknowledgements, the branch and history calls of [`history`]) are napi `AsyncTask`s on the libuv pool ([`tasks`]).
//! - **Long calls** (`create`/`open`, which may import or rebuild everything; `takeover`,
//!   `verify`, `rebuild`, `compact`, `recover`; `close`, which flushes the export) run one at a time on a
//!   dedicated per-engine worker thread and settle a napi deferred promise ([`worker`], plan
//!   Decision 7), so they never hold a libuv thread for seconds.
//! - **Maintenance**: one thread per engine calls `Store::tick` every 500 ms and forwards
//!   `StoreEvent`s to the `onEvent` callback through an unref'd threadsafe function
//!   ([`maintenance`]).
//!
//! All three share the store through one mutex ([`engine::Inner`]). A long call takes the
//! store out of it for its duration (the state reads `Busy`), so short calls during a long call
//! fail at once with `ENGINE_BUSY` (transient, exit 5) instead of occupying the libuv pool, and
//! ticks are skipped. A tick, and the automatic compaction step after it, take the mutex step
//! by step, around database work only, never across folder I/O ([`maintenance`]); a short call
//! waits at most for one such step.
//!
//! # Errors and panics
//!
//! A failure rejects with a napi error whose message is `ERROR_PREFIX` followed by the
//! `CoreError` JSON (`{code, message, details, fix?}`); the JS wrapper in
//! `packages/fin-node/index.js` turns that into an `Error` carrying those fields.
//!
//! napi runs `Task::compute` inside an `extern "C"` callback without `catch_unwind`, so a panic
//! there would abort the whole Node process. Every task, worker job and tick therefore runs
//! under `catch_unwind`, which turns a panic into an `INTERNAL` rejection (or a fatal `error`
//! event, for a tick); an `Engine` whose store panicked is dead (`ENGINE_CLOSED`,
//! `details.reason = "panicked"`), since the store may be inconsistent.

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

use fin_core::CoreError;
use napi::bindgen_prelude::*;
use napi_derive::napi;
use serde_json::json;

mod acl_broker;
mod agent_content;
mod analysis;
mod asset_place;
mod auto;
mod binding;
mod bundled;
mod canonical;
mod cert;
mod client_tx;
mod commit_log;
mod create_beneath;
mod door;
mod engine;
mod eval;
mod fonts;
mod generations;
mod hash;
mod history;
mod identity;
mod ingest;
mod jobhost;
mod journal;
mod kinds;
mod library;
mod maintenance;
mod media;
mod models;
mod mounts;
mod path_acl;
mod peer;
mod pipe_client;
#[cfg(windows)]
mod pipe_loop;
#[cfg(windows)]
mod pipe_sec;
mod pipe_server;
#[cfg(windows)]
mod pipe_win;
mod plugin_calls;
mod plugin_files;
mod plugin_outcome;
mod plugin_ui;
mod private_dir;
mod private_file;
mod proc_env;
mod qr;
mod read_beneath;
mod registry;
mod sandbox;
mod sandbox_acl;
mod server_lock;
mod svg_stage;
mod tasks;
#[cfg(feature = "test-hooks")]
mod test_hooks;
#[cfg(feature = "test-hooks")]
mod test_registry;
mod tls;
mod tx_input;
mod vault;
mod worker;
mod workspace_tree;

pub use analysis::{
    AnalysisCache, analysis_artifact_ref, analysis_cache_open, analysis_language,
    analyze_result_check,
};
#[cfg(feature = "test-hooks")]
pub use asset_place::asset_stage_rewrite_for_test;
pub use asset_place::{AssetPlaceTask, asset_check, asset_place, asset_stage};
pub use create_beneath::{
    CreateBeneathTask, MkdirBeneathTask, RootIdentity, create_beneath, mkdir_beneath,
};
pub use engine::Engine;
pub use fonts::napi::FontManager;
#[cfg(feature = "test-hooks")]
pub use ingest::ingest_push_gate_for_test;
pub use ingest::{
    IngestChunk, IngestChunkTask, IngestOffsetTask, IngestUnitTask, ingest_discard, ingest_open,
    ingest_resume, ingest_write,
};
pub use jobhost::{
    JobHost, JobKindVersion, job_kind_versions, resolve_memory_rule, validate_job_params,
};
pub use journal::{JournalHandle, kind_names, rpc_methods, validate_privacy};
pub use kinds::kind_version;
pub use library::{
    LibraryWatch, library_canonical_root, library_probe_root, library_probe_status,
    library_probe_version, library_watch_start,
};
#[cfg(feature = "test-hooks")]
pub use library::{library_probe_hang_for_test, library_probe_started_for_test};
pub use media::cache::{MediaCache, media_cache_open};
pub use media::frames::{media_feed_gpu, media_feed_size, media_frames_check, media_frames_plan};
pub use media::matte_job::place_content_once;
pub use media::original_match::original_matches;
pub use media::pcm::{media_pcm_plan, media_wave_plan};
pub use media::preview::media_preview_frames_plan;
pub use media::proxy::{media_proxy_plan, media_versions};
pub use media::thumbs::{media_thumbs_check, media_thumbs_plan};
pub use media::{commit_job_output, materialise_media_inputs};
pub use models::ModelStore;
pub use pipe_client::{PipeClient, PipeOpenFlags, pipe_client_open_flags};
pub use pipe_server::{PipeOptions, PipeServer};
pub use plugin_files::{
    PluginFileMoveOptions, PluginFileTask, plugin_file_matches, plugin_file_measure,
    plugin_file_move, plugin_file_outputs, plugin_file_remove, plugin_file_result_check,
    plugin_file_stage,
};
pub use private_dir::{PrivateDirReport, check_private_dir, make_private_dir};
pub use private_file::{PrivateFile, create_private_file};
pub use read_beneath::{ReadBeneathTask, read_beneath};
pub use registry::{Registry, validate_manifest};
pub use server_lock::{
    ServerIdentityReport, ServerLock, lock_exclusive, server_id, server_identity,
};
pub use tasks::StoreTask;
pub use tls::{qr_svg, qr_text, self_signed_cert};
pub use vault::{IdentityKey, Vault, VaultBackend, generate_identity_key, identity_key, spki_pin};
pub use workspace_tree::{
    ScanOptions, WorkspaceTreeTask, workspace_remove, workspace_remove_folders, workspace_scan,
};

/// Marks a napi error message as a serialized `CoreError`. Must match `index.js`.
const ERROR_PREFIX: &str = "FIN_CORE_ERROR:";

fn reject(e: impl Into<CoreError>) -> Error {
    let e: CoreError = e.into();
    let body = serde_json::to_string(&e).unwrap_or_else(|_| {
        json!({ "code": "INTERNAL", "message": e.message, "details": {} }).to_string()
    });
    Error::new(Status::GenericFailure, format!("{ERROR_PREFIX}{body}"))
}

/// The `CoreError` JSON a rejection made by [`reject`] carries (else an `INTERNAL` one).
fn error_value(e: &Error) -> serde_json::Value {
    e.reason
        .strip_prefix(ERROR_PREFIX)
        .and_then(|body| serde_json::from_str(body).ok())
        .unwrap_or_else(|| json!({ "code": "INTERNAL", "message": e.reason, "details": {} }))
}

fn encode(value: &impl serde::Serialize) -> Result<String> {
    serde_json::to_string(value).map_err(|e| {
        reject(CoreError::new(
            "INTERNAL",
            format!("cannot encode result: {e}"),
        ))
    })
}

fn panic_error(payload: &(dyn Any + Send)) -> CoreError {
    let text = payload
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned());
    // `panicked`: the marker finisherd evicts an engine on (NODE-1); any other `INTERNAL`
    // (a bad argument, an answer that does not encode) leaves the engine and its streams be.
    let details = match text {
        Some(t) => json!({ "panic": t, "panicked": true }),
        None => json!({ "panicked": true }),
    };
    CoreError::new("INTERNAL", "internal error in fin-node").with_details(details)
}

/// Runs `f`, turning a panic into an `INTERNAL` rejection. `on_panic` runs after the unwind.
fn guarded<T>(f: impl FnOnce() -> Result<T>, on_panic: impl FnOnce()) -> Result<T> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|payload| {
        let err = reject(panic_error(payload.as_ref()));
        // Cleanup must not unwind into the FFI boundary either.
        let _ = catch_unwind(AssertUnwindSafe(on_panic));
        Err(err)
    })
}

/// Unix ms now.
fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// Ends an `agent`/`mcp` credential (`"<kind>:<id>"`) for every store write of this process
/// (sub-project 5A Task 9; `fin_store::end_credential`): a write made for it that has not
/// committed yet is refused (`CREDENTIAL_REVOKED`); returns once the writes already past
/// their check have committed.
#[napi(catch_unwind)]
pub fn end_credential(credential: String) -> Result<()> {
    guarded(
        || {
            fin_store::end_credential(&credential);
            Ok(())
        },
        || {},
    )
}

/// Probes a file of any asset kind; resolves to `Probe` JSON (`{kind, duration?, video?,
/// audio?, image?, lottie?, font?, lut?, fingerprint, size}`). Never blocks on a FIFO. An SVG is
/// only sniffed (markup first and `<svg` in the first 64 KiB; no size: fin-node parses no SVG,
/// 6D Decision 13). With `stage`,
/// an SVG's or a Lottie template's bytes are copied there (`svg_stage.rs`: `media.svgCheck`'s and
/// `media.templateCheck`'s input); nothing is kept for another kind.
#[napi(catch_unwind)]
pub fn probe(path: String, stage: Option<String>) -> AsyncTask<ProbeTask> {
    AsyncTask::new(ProbeTask {
        root: None,
        path: path.into(),
        stage: stage.map(PathBuf::from),
    })
}

/// [`probe`] of a file that must be inside `root` (canonical), reached without a symlink
/// (`fin_probe::probe_beneath`): otherwise `PATH_NOT_ALLOWED`. `stage` as [`probe`]'s.
#[napi(catch_unwind)]
pub fn probe_beneath(root: String, path: String, stage: Option<String>) -> AsyncTask<ProbeTask> {
    AsyncTask::new(ProbeTask {
        root: Some(root.into()),
        path: path.into(),
        stage: stage.map(PathBuf::from),
    })
}

/// A `probe` answer (`Probe` JSON) of the file at `path` as a `matte` asset
/// (`fin_probe::Probe::matte`, plan 6D Decision 22): `UNSUPPORTED_CONTAINER` for a file with no
/// video stream.
#[napi(catch_unwind)]
pub fn probe_as_matte(probe: String, path: String) -> Result<String> {
    guarded(
        || {
            let p: fin_probe::Probe = serde_json::from_str(&probe).map_err(|e| {
                reject(fin_core::CoreError::new(
                    "INVALID_OP",
                    format!("not a probe: {e}"),
                ))
            })?;
            encode(&p.matte(Path::new(&path)).map_err(reject)?)
        },
        || {},
    )
}

pub struct ProbeTask {
    root: Option<PathBuf>,
    path: PathBuf,
    stage: Option<PathBuf>,
}

impl Task for ProbeTask {
    type Output = String;
    type JsValue = String;

    fn compute(&mut self) -> Result<String> {
        let (root, path, stage) = (self.root.as_deref(), &self.path, self.stage.as_deref());
        guarded(
            // `Probe`'s serde form: the `Probe` type of `@finisher/core-types`.
            || {
                let mut staging = stage
                    .map(svg_stage::Staging::open)
                    .transpose()
                    .map_err(reject)?;
                let probed = fin_probe::probe_svg(
                    root,
                    path,
                    staging.as_mut().map(|s| s.writer()),
                    Some(fin_probe::CONTENT_HASH_MAX_BYTES),
                );
                let probed = probed.map_err(reject)?;
                if let Some(s) = staging {
                    s.keep(svg_stage::stages(probed.kind)).map_err(reject)?;
                }
                encode(&probed)
            },
            || {},
        )
    }

    fn resolve(&mut self, _env: Env, output: String) -> Result<String> {
        Ok(output)
    }
}

/// A live process's parent and start time (`peer::process_info`; plan 7D/7E auto modes, Task
/// AM-Q6). `start` is decimal (Windows' 100 ns units since 1601 pass 2^53); starts compare only
/// within one OS.
#[napi(object)]
pub struct ProcessFacts {
    pub ppid: u32,
    pub start: String,
}

/// The pid of the peer of the accepted Unix socket `fd`: the process that connected (`SO_PEERCRED`
/// on Linux), the last process to use the peer's end (`LOCAL_PEERPID` on macOS; `peer.rs`); an
/// error elsewhere and for an fd that is not a connected socket.
#[napi]
pub fn unix_peer_pid(fd: i32) -> Result<u32> {
    peer::unix_peer_pid(fd).map_err(|e| {
        Error::new(
            Status::GenericFailure,
            format!("the socket's peer cannot be read: {e}"),
        )
    })
}

/// `process_info(pid).start` alone, while `pid` runs (Windows: the creation time without a process
/// snapshot, for the orphan sweep and the start pinned at accept).
#[napi]
pub fn process_start_time(pid: u32) -> Option<String> {
    peer::process_start(pid).map(|s| s.to_string())
}

/// [`ProcessFacts`] of process `pid` while it runs; `null` for one gone, a zombie, or one this
/// user cannot read.
#[napi]
pub fn process_info(pid: u32) -> Option<ProcessFacts> {
    peer::process_info(pid).map(|p| ProcessFacts {
        ppid: p.ppid,
        start: p.start.to_string(),
    })
}

/// The environment of process `pid`, its entries only, never its arguments (`proc_env`, issue
/// #527: the marked sweep on macOS); `null` for a process that is not ours to read (another
/// user's, gone, a zombie). macOS only: an error elsewhere, and for any other failure.
#[napi]
pub fn process_environment(pid: u32) -> Result<Option<Vec<String>>> {
    proc_env::process_environment(pid)
        .map(|env| {
            env.map(|entries| {
                entries
                    .iter()
                    .map(|e| String::from_utf8_lossy(e).into_owned())
                    .collect()
            })
        })
        .map_err(|e| {
            Error::new(
                Status::GenericFailure,
                format!("the process environment cannot be read: {e}"),
            )
        })
}

/// One entry of a path's own extended ACL (`path_acl`), as read.
#[napi(object)]
pub struct PathAclEntry {
    /// `ACL_EXTENDED_ALLOW` 1, `ACL_EXTENDED_DENY` 2; anything else as read.
    pub tag: u32,
    /// The principal's UUID (upper case), `null` when the entry names none.
    pub qualifier: Option<String>,
    /// The whole `acl_get_permset_mask_np` mask (a JS number: exact to 2^53).
    pub perms: f64,
}

/// A path's own node (device, inode) and its extended ACL, from one open descriptor.
#[napi(object)]
pub struct PathAclRead {
    pub dev: f64,
    pub ino: f64,
    pub entries: Vec<PathAclEntry>,
}

/// A path's own node and extended ACL (`path_acl`: opened once, a link's own node, then `fstat`
/// and `acl_get_fd_np` on that descriptor; reviews of f8ae69812 and ec8451e37 on #874): no
/// entries only for a node with none; an error when it cannot be opened or its ACL read. macOS
/// only: an error elsewhere.
#[napi]
pub fn path_acl(path: String) -> Result<PathAclRead> {
    path_acl::path_acl(&path)
        .map(|r| PathAclRead {
            dev: r.dev as f64,
            ino: r.ino as f64,
            entries: r
                .entries
                .into_iter()
                .map(|e| PathAclEntry {
                    tag: e.tag,
                    qualifier: e.qualifier,
                    perms: e.perms as f64,
                })
                .collect(),
        })
        .map_err(|e| {
            Error::new(
                Status::GenericFailure,
                format!("the ACL of {path} cannot be read: {e}"),
            )
        })
}

/// Every process's pid (`proc_env::process_ids`, `proc_listallpids`); macOS only: an error
/// elsewhere.
#[napi]
pub fn process_ids() -> Result<Vec<u32>> {
    proc_env::process_ids().map_err(|e| {
        Error::new(
            Status::GenericFailure,
            format!("the processes cannot be listed: {e}"),
        )
    })
}
