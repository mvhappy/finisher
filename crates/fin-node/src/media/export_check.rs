//! The host's side of an export's commit (plan 6E Task 13, Decisions 15 and 16), on the libuv
//! pool:
//! - `checkExportOutput(path, reportJson, maxBytes)`: the worker's `out/<outName>` opened under
//!   `fin_shm`'s rules (no link, one link, at most `maxBytes`: `SHM_REFUSED`), then demuxed by
//!   the host itself (`fin-container`) and held against the worker's report: the size, one video
//!   and one audio track and nothing else, the codecs, the coded size, the frame count and the
//!   video's duration, the audio's rate and channels and the samples presented after its priming
//!   and padding. A difference is `PLAN_MISMATCH {reason: exportReport, what}` (internal, never
//!   retried): the worker answered about another file than the one it wrote. The demux expands
//!   at most the in-process probe's samples a track; a file over it is handed to a cold
//!   `media.exportCheck` worker (`export_verify.rs`, #778).
//! - `exportFileMatches(path, bytes, blake3)`: whether the file at a destination is the one the
//!   report describes (a regular file of that size and BLAKE3), the commit's idempotence check.
//! - `exportCommitBound(templateJson, from, to)`: an upper bound of an export's size cap
//!   (`export::preflight::size_cap`) from what its params say alone (the template's highest
//!   bitrate, the range plus one frame at any rate of at least 1 fps), for the kind's hook
//!   timeout, which is read before `prepare` knows the timeline's size and rate.
//! - `renderFactsDigest(factsJson)`: `RenderFacts::digest`, the `factsDigest` a job's params
//!   carry.
//! - `exportVideoHardware(templateJson, purpose, capsJson?)`: whether the first video encoder an
//!   export would open runs on hardware (`choose::encoders_for`), so the job takes the `hwenc`
//!   pool rather than `cpu` (Decision 1).
//! - `exportTemplateSupport(templateJson, purpose, capsJson?)`: `null` when an encoder here
//!   serves the template, else the refusal (`fin render --list-templates`, Task 15).

use std::io::Read;
use std::path::PathBuf;

use fin_core::{CoreError, Rational};
use fin_media::export::facts::RenderFacts;
use fin_media::export::preflight::commit_bound;
use fin_media::export::template::FormatTemplate;
use fin_media::jobs::ExportReport;
use napi::bindgen_prelude::*;
use napi_derive::napi;
use serde_json::json;

use crate::{guarded, reject};

type Res<T> = std::result::Result<T, CoreError>;

/// Whether `path` is a regular file of `bytes` bytes whose BLAKE3 is `blake3` (lowercase hex). A
/// missing file is `false`; a link or a folder is `false`; read errors are `IO_ERROR`; a set
/// `cancel` (checked between 1 MiB reads) is `SHM_REFUSED {reason: cancelled}`. With `confine_root`,
/// the file is opened strictly relative to a no-follow walk from the pinned root (refusing swapped
/// parent folders with `SHM_REFUSED {reason: escapes}`).
// An export's destination is the host's own folder (a project's workspace or `--out`), never a
// library file the walker lists.
#[allow(clippy::disallowed_methods)]
fn matches(
    path: &std::path::Path,
    bytes: u64,
    blake3: &str,
    cancel: Option<&fin_shm::CommitCancel>,
    confine_root: Option<&std::path::Path>,
    confine_root_id: Option<(u64, u64)>,
) -> Res<bool> {
    let io = |e: std::io::Error| {
        CoreError::new("IO_ERROR", e.to_string()).with_details(json!({ "reason": "read" }))
    };
    let mut f = match confine_root {
        Some(root) => {
            let Some(file) = fin_shm::open_confined_for_read(root, confine_root_id, path)? else {
                return Ok(false);
            };
            if file.metadata().map_err(io)?.len() != bytes {
                return Ok(false);
            }
            file
        }
        None => {
            let meta = match std::fs::symlink_metadata(path) {
                Ok(m) => m,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
                Err(e) => return Err(io(e)),
            };
            if !meta.is_file() || meta.len() != bytes {
                return Ok(false);
            }
            std::fs::File::open(path).map_err(io)?
        }
    };
    let mut h = ::blake3::Hasher::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut seen = 0u64;
    loop {
        if cancel.is_some_and(fin_shm::CommitCancel::is_cancelled) {
            return Err(CoreError::new(
                fin_shm::SHM_REFUSED,
                "the idempotence check was cancelled",
            )
            .with_details(json!({ "file": path.display().to_string(), "reason": "cancelled" })));
        }
        let n = f.read(&mut buf).map_err(io)?;
        if n == 0 {
            break;
        }
        seen += n as u64;
        h.update(&buf[..n]);
    }
    Ok(seen == bytes && h.finalize().to_hex().as_str() == blake3)
}

pub struct ExportCheckTask {
    path: PathBuf,
    report_json: String,
    cap: u64,
}

impl Task for ExportCheckTask {
    type Output = ();
    type JsValue = ();

    fn compute(&mut self) -> Result<()> {
        guarded(
            || {
                let report: ExportReport =
                    serde_json::from_str(&self.report_json).map_err(|e| {
                        reject(
                            CoreError::new("INVALID_REQUEST", format!("report: {e}"))
                                .with_details(json!({ "field": "report" })),
                        )
                    })?;
                super::export_verify::check(&self.path, &report, self.cap).map_err(reject)
            },
            || {},
        )
    }

    fn resolve(&mut self, _env: Env, _output: ()) -> Result<()> {
        Ok(())
    }
}

fn cap_of(max_bytes: f64) -> u64 {
    if max_bytes.is_finite() && max_bytes >= 0.0 {
        max_bytes as u64
    } else {
        0
    }
}

/// Checks the export at `path` (absolute, inside the job's `out/`) against `reportJson` (the
/// worker's `ExportReport`) with `maxBytes` as the cap. Rejects `SHM_REFUSED` (a link, a hard
/// link, over the cap), `PLAN_MISMATCH {reason: exportReport, what}`, `INVALID_REQUEST`.
#[cfg_attr(test, allow(dead_code))] // called from JS only
#[napi(catch_unwind)]
pub fn check_export_output(
    path: String,
    report_json: String,
    max_bytes: f64,
) -> AsyncTask<ExportCheckTask> {
    AsyncTask::new(ExportCheckTask {
        path: path.into(),
        report_json,
        cap: cap_of(max_bytes),
    })
}

/// Pinning options for export destination reads, existence checks and temporary sweeps (#1057).
#[napi(object)]
pub struct ExportConfineOptions {
    pub confine_root: Option<String>,
    pub confine_root_id: Option<String>,
    /// `sweepExportTemps` only: the one temporary named with this nonce (decimal, a `u64`; a
    /// `pluginFileMove` `tempNonce`), nothing else.
    pub nonce: Option<String>,
}

struct ParsedConfine {
    root: Option<PathBuf>,
    root_id: Option<(u64, u64)>,
}

fn parse_confine(options: Option<ExportConfineOptions>) -> Result<ParsedConfine> {
    match options {
        None => Ok(ParsedConfine {
            root: None,
            root_id: None,
        }),
        Some(o) => {
            let root_id = o
                .confine_root_id
                .as_deref()
                .map(|s| {
                    super::parse_id(s).ok_or_else(|| {
                        reject(
                            CoreError::new(
                                "INVALID_REQUEST",
                                format!("confineRootId {s:?} is not \"<dev>:<ino>\""),
                            )
                            .with_details(json!({ "field": "confineRootId" })),
                        )
                    })
                })
                .transpose()?;
            Ok(ParsedConfine {
                root: o.confine_root.map(PathBuf::from),
                root_id,
            })
        }
    }
}

pub struct ExportMatchTask {
    path: PathBuf,
    bytes: u64,
    blake3: String,
    cancel: Option<fin_shm::CommitCancel>,
    confine_root: Option<PathBuf>,
    confine_root_id: Option<(u64, u64)>,
}

impl Task for ExportMatchTask {
    type Output = bool;
    type JsValue = bool;

    fn compute(&mut self) -> Result<bool> {
        guarded(
            || {
                matches(
                    &self.path,
                    self.bytes,
                    &self.blake3,
                    self.cancel.as_ref(),
                    self.confine_root.as_deref(),
                    self.confine_root_id,
                )
                .map_err(reject)
            },
            || {},
        )
    }

    fn resolve(&mut self, _env: Env, out: bool) -> Result<bool> {
        Ok(out)
    }
}

/// Whether the file at `path` is a regular file of `bytes` bytes with BLAKE3 `blake3`.
/// With `options.confineRoot`, walks without following links and verifies `confineRootId`.
#[cfg_attr(test, allow(dead_code))] // called from JS only
#[napi(catch_unwind)]
pub fn export_file_matches(
    path: String,
    bytes: f64,
    blake3: String,
    cancel: Option<&super::CommitCancel>,
    options: Option<ExportConfineOptions>,
) -> Result<AsyncTask<ExportMatchTask>> {
    let ParsedConfine { root, root_id } = parse_confine(options)?;
    Ok(AsyncTask::new(ExportMatchTask {
        path: path.into(),
        bytes: cap_of(bytes),
        blake3,
        cancel: cancel.map(super::CommitCancel::flag),
        confine_root: root,
        confine_root_id: root_id,
    }))
}

pub struct ExportExistsTask {
    path: PathBuf,
    confine_root: PathBuf,
    confine_root_id: Option<(u64, u64)>,
}

impl Task for ExportExistsTask {
    type Output = bool;
    type JsValue = bool;

    fn compute(&mut self) -> Result<bool> {
        guarded(
            || {
                fin_shm::confined_entry_exists(&self.confine_root, self.confine_root_id, &self.path)
                    .map_err(reject)
            },
            || {},
        )
    }

    fn resolve(&mut self, _env: Env, out: bool) -> Result<bool> {
        Ok(out)
    }
}

/// Whether any entry exists at `path` below the pinned `confineRoot` (refuses swapped parent
/// folders with `SHM_REFUSED {reason: escapes}`).
#[cfg_attr(test, allow(dead_code))] // called from JS only
#[napi(catch_unwind)]
pub fn export_entry_exists(
    path: String,
    options: ExportConfineOptions,
) -> Result<AsyncTask<ExportExistsTask>> {
    let ParsedConfine { root, root_id } = parse_confine(Some(options))?;
    let confine_root = root.ok_or_else(|| {
        reject(
            CoreError::new("INVALID_REQUEST", "confineRoot is required")
                .with_details(json!({ "field": "confineRoot" })),
        )
    })?;
    Ok(AsyncTask::new(ExportExistsTask {
        path: path.into(),
        confine_root,
        confine_root_id: root_id,
    }))
}

pub struct ExportSweepTask {
    path: PathBuf,
    pid: u32,
    nonce: Option<u64>,
    confine_root: Option<PathBuf>,
    confine_root_id: Option<(u64, u64)>,
}

impl Task for ExportSweepTask {
    type Output = Vec<String>;
    type JsValue = Vec<String>;

    fn compute(&mut self) -> Result<Vec<String>> {
        guarded(
            || {
                match self.nonce {
                    Some(n) => fin_shm::sweep_export_temporary(
                        &self.path,
                        self.pid,
                        n,
                        self.confine_root.as_deref(),
                        self.confine_root_id,
                    ),
                    None => fin_shm::sweep_export_temporaries(
                        &self.path,
                        self.pid,
                        self.confine_root.as_deref(),
                        self.confine_root_id,
                    ),
                }
                .map(|v| {
                    v.into_iter()
                        .map(|p| p.to_string_lossy().into_owned())
                        .collect()
                })
                .map_err(reject)
            },
            || {},
        )
    }

    fn resolve(&mut self, _env: Env, out: Vec<String>) -> Result<Vec<String>> {
        Ok(out)
    }
}

/// Lists and unlinks regular commit-temporary files for `path` and `pid` strictly relative to a
/// no-follow walk from the filesystem/volume root (verifying `confineRootId` at `confineRoot` when
/// given). Returns the removed file paths, sorted.
#[cfg_attr(test, allow(dead_code))] // called from JS only
#[napi(catch_unwind)]
pub fn sweep_export_temps(
    path: String,
    pid: u32,
    options: Option<ExportConfineOptions>,
) -> Result<AsyncTask<ExportSweepTask>> {
    let nonce = options
        .as_ref()
        .and_then(|o| o.nonce.as_deref())
        .map(|n| crate::plugin_files::nonce_of("nonce", n))
        .transpose()?;
    let ParsedConfine { root, root_id } = parse_confine(options)?;
    Ok(AsyncTask::new(ExportSweepTask {
        path: path.into(),
        pid,
        nonce,
        confine_root: root,
        confine_root_id: root_id,
    }))
}

fn rational(field: &str, s: &str) -> Result<Rational> {
    s.parse::<Rational>().map_err(|e: CoreError| {
        reject(
            CoreError::new("INVALID_TIME", format!("{field}: {}", e.message))
                .with_details(json!({ "field": field })),
        )
    })
}

/// An upper bound of the size cap of an export of `[from, to)` with `templateJson` at the
/// timeline's `rate` (absent: the 1 fps bound), in bytes (`preflight::commit_bound`).
#[cfg_attr(test, allow(dead_code))] // called from JS only
#[napi(catch_unwind)]
pub fn export_commit_bound(
    template_json: String,
    from: String,
    to: String,
    rate: Option<String>,
) -> Result<f64> {
    let t: FormatTemplate = serde_json::from_str(&template_json).map_err(|e| {
        reject(
            CoreError::new("INVALID_REQUEST", format!("template: {e}"))
                .with_details(json!({ "field": "template" })),
        )
    })?;
    let rate = rate.map(|r| rational("rate", &r)).transpose()?;
    let bound = commit_bound(&t, rational("from", &from)?, rational("to", &to)?, rate);
    Ok(bound as f64)
}

/// `RenderFacts::digest` of a `RenderFacts` JSON (what `renderFacts` answers): the `factsDigest`
/// a `media.render`'s params carry.
#[cfg_attr(test, allow(dead_code))] // called from JS only
#[napi(catch_unwind)]
pub fn render_facts_digest(facts_json: String) -> Result<String> {
    let f: RenderFacts = serde_json::from_str(&facts_json).map_err(|e| {
        reject(
            CoreError::new("INVALID_REQUEST", format!("facts: {e}"))
                .with_details(json!({ "field": "facts" })),
        )
    })?;
    Ok(f.digest())
}

/// Whether the first video encoder `choose::encoders_for` picks for the template under
/// `purpose` (`export` | `qaRender`) with the capability answer `capsJson` (v2; the static tables
/// when absent) runs on hardware. A template no encoder serves answers `false` (its `prepare`
/// refuses it).
#[cfg_attr(test, allow(dead_code))] // called from JS only
#[napi(catch_unwind)]
pub fn export_video_hardware(
    template_json: String,
    purpose: String,
    caps_json: Option<String>,
) -> Result<bool> {
    Ok(encoders(&template_json, &purpose, caps_json.as_deref())?
        .ok()
        .and_then(|e| e.video.candidates.first().map(|c| c.hw))
        .unwrap_or(false))
}

/// Whether this machine can produce the template under `purpose` with the capability answer
/// `capsJson` (the static tables when absent): `null`, or the refusal
/// (`EXPORT_TEMPLATE_UNSUPPORTED` JSON) `choose::encoders_for` answers. Only the encoders are
/// asked: the size and the H.264 level depend on a timeline (`fin render --list-templates`,
/// 6E Task 15).
#[cfg_attr(test, allow(dead_code))] // called from JS only
#[napi(catch_unwind)]
pub fn export_template_support(
    template_json: String,
    purpose: String,
    caps_json: Option<String>,
) -> Result<Option<String>> {
    match encoders(&template_json, &purpose, caps_json.as_deref())? {
        Ok(_) => Ok(None),
        Err(e) => serde_json::to_string(&e)
            .map(Some)
            .map_err(|e| reject(CoreError::new("INTERNAL", e.to_string()))),
    }
}

/// `choose::encoders_for` over the JSON a napi call takes. Outer error: an argument that does
/// not parse (`INVALID_REQUEST`).
fn encoders(
    template_json: &str,
    purpose: &str,
    caps_json: Option<&str>,
) -> Result<Res<fin_media::export::choose::ExportEncoders>> {
    use fin_media::export::choose::{self, CapsView};
    use fin_media::jobs::{MediaCapabilities, RenderPurpose};
    let bad = |field: &str, e: serde_json::Error| {
        reject(
            CoreError::new("INVALID_REQUEST", format!("{field}: {e}"))
                .with_details(json!({ "field": field })),
        )
    };
    let t: FormatTemplate = serde_json::from_str(template_json).map_err(|e| bad("template", e))?;
    let purpose: RenderPurpose =
        serde_json::from_value(json!(purpose)).map_err(|e| bad("purpose", e))?;
    let caps: Option<MediaCapabilities> = caps_json
        .map(serde_json::from_str)
        .transpose()
        .map_err(|e| bad("caps", e))?;
    let view = caps.as_ref().map_or(CapsView::Static, CapsView::V2);
    let os = fin_media::backend::Os::current();
    Ok(choose::encoders_for(
        &t,
        &view,
        os,
        purpose.encode_purpose(),
    ))
}

/// `fin_shm`'s copy throttle (test hooks): every commit copy moves at most `bytesPerSecond`
/// (0: no limit), so a test can make a cross-device commit slow.
#[cfg(feature = "test-hooks")]
#[cfg_attr(test, allow(dead_code))] // called from JS only
#[napi(catch_unwind)]
pub fn commit_throttle_for_test(bytes_per_second: f64) {
    fin_shm::hooks::throttle_copy(cap_of(bytes_per_second));
}

/// `fin_shm`'s copy write fault (test hooks): every commit copy's writes fail with OS error
/// `errno` (0: none), as a full disk does.
#[cfg(feature = "test-hooks")]
#[cfg_attr(test, allow(dead_code))] // called from JS only
#[napi(catch_unwind)]
pub fn commit_fail_for_test(errno: i32) {
    fin_shm::hooks::fail_copy_writes(errno);
}

/// `fin_shm`'s no-links hook (test hooks): every no-replace rename and hard link fails, process
/// wide, as on a volume with neither (some SMB and FAT ones).
#[cfg(feature = "test-hooks")]
#[cfg_attr(test, allow(dead_code))] // called from JS only
#[napi(catch_unwind)]
pub fn commit_no_links_for_test(on: bool) {
    fin_shm::hooks::simulate_no_links(on);
}
