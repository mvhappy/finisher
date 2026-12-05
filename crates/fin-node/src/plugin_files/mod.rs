//! A `plugin.file` job's input, outputs and answer for finisherd (plan 8L Tasks 4, 6), off the JS thread
//! where they touch files:
//!
//! - `pluginFileMeasure(root, path, accepts)`: the run's `FileInput` of a source ([`stage`]).
//! - `pluginFileStage(root, path, inDir, input, accepts)`: the source copied into the job's
//!   `in/` as the run declares it, before the process starts ([`stage`]).
//! - `pluginFileOutputs(outDir, files, produces, placed)`: an export's declared outputs held to
//!   its `out/` after the process exited, each hashed ([`out`], Task 6).
//! - `pluginFileResultCheck(result, run, produces)`: the plugin's answer read as fin-plugin-api's
//!   `FileResult::decode_checked` reads it (a decode failure is `PLUGIN_OUTPUT_INVALID {reason:
//!   schema, rule: decode}` without serde's text; then `FileResult::check`'s codes), as
//!   `analyzeResultCheck` reads an analyzer's.

pub mod out;
pub mod stage;

use std::path::PathBuf;

use fin_core::CoreError;
use fin_plugin_api::protocol::{FileInput, FileOutput, FileResult, FileRun, PluginError};
use napi::bindgen_prelude::AsyncTask;
use napi::{Env, Result, Task};
use napi_derive::napi;
use serde_json::Value;

use super::{encode, guarded, reject};

/// One of the file calls, run on the libuv pool.
pub enum PluginFileCall {
    Measure {
        root: PathBuf,
        path: PathBuf,
        accepts: Vec<String>,
    },
    Stage {
        root: PathBuf,
        path: PathBuf,
        in_dir: PathBuf,
        input: String,
        accepts: Vec<String>,
    },
    Outputs {
        out_dir: PathBuf,
        files: String,
        produces: Vec<String>,
        placed: Vec<String>,
    },
    Matches {
        path: PathBuf,
        bytes: u64,
        blake3: String,
        /// The identity and birth time the file must have, read from the handle hashed.
        expect: out::Held,
    },
    Move(Box<MoveCall>),
    Remove {
        root: PathBuf,
        root_id: (u64, u64),
        path: PathBuf,
        id: (u64, u64),
        /// The size and BLAKE3 the file must still have (`pluginFileRemove`'s evidence).
        evidence: Option<(u64, String)>,
        /// Its birth time (`fin_shm::birth_of`), where one was recorded.
        birth: Option<u128>,
    },
}

/// `pluginFileMove`'s call, checked.
pub struct MoveCall {
    from: PathBuf,
    to: PathBuf,
    cap: u64,
    copy: bool,
    keep_source: bool,
    public_mode: bool,
    root: PathBuf,
    root_id: (u64, u64),
    expect: Option<fin_shm::Expect>,
    cancel: Option<fin_shm::CommitCancel>,
    /// The copy's temporary is named with it (`fin_shm::commit_output_nonced`).
    temp_nonce: Option<u64>,
    /// Where the copy's temporary's identity is recorded (`fin_shm::TempName::record`).
    temp_record: Option<PathBuf>,
    /// Test hooks only: the move's no-replace rename takes the link fallback (on this pool thread).
    #[cfg_attr(not(feature = "test-hooks"), allow(dead_code))]
    link_fallback: bool,
}

impl MoveCall {
    fn run(&self) -> std::result::Result<fin_shm::Landed, CoreError> {
        let opts = fin_shm::CommitOptions {
            copy: self.copy,
            replace: false,
            public_mode: self.public_mode,
            cancel: self.cancel.as_ref(),
            confine: Some(&self.root),
            confine_id: Some(self.root_id),
        };
        #[cfg(feature = "test-hooks")]
        fin_shm::hooks::force_link_fallback(self.link_fallback);
        let moved = fin_shm::commit_output_landed(
            &self.from,
            &self.to,
            self.cap,
            &opts,
            self.keep_source,
            self.expect,
            self.temp_nonce.map(|nonce| fin_shm::TempName {
                nonce,
                record: self.temp_record.as_deref(),
            }),
        );
        #[cfg(feature = "test-hooks")]
        fin_shm::hooks::force_link_fallback(false);
        moved
    }
}

/// `"<dev>:<ino>"`.
fn id_text(id: (u64, u64)) -> String {
    format!("{}:{}", id.0, id.1)
}

/// `pluginFileMove`'s answer: `{id: "<dev>:<ino>", birth?: "<ns>"}` (#942 review round 5).
fn landed_json(l: fin_shm::Landed) -> Value {
    let mut o = serde_json::Map::new();
    o.insert("id".into(), Value::String(id_text(l.id)));
    if let Some(b) = l.birth {
        o.insert("birth".into(), Value::String(b.to_string()));
    }
    Value::Object(o)
}

/// A birth time (nanoseconds since the epoch, decimal digits).
fn birth_of_text(b: &str) -> Result<u128> {
    b.parse::<u128>()
        .ok()
        .filter(|_| b.bytes().all(|c| c.is_ascii_digit()))
        .ok_or_else(|| reject(CoreError::new("INVALID_REQUEST", "birth is not a decimal")))
}

fn id_of(field: &str, s: &str) -> Result<(u64, u64)> {
    crate::media::parse_id(s).ok_or_else(|| {
        reject(CoreError::new(
            "INVALID_REQUEST",
            format!("{field} is not \"<dev>:<ino>\""),
        ))
    })
}

pub struct PluginFileTask(PluginFileCall);

fn internal(e: impl std::fmt::Display) -> CoreError {
    CoreError::new("INTERNAL", e.to_string())
}

impl Task for PluginFileTask {
    type Output = String;
    type JsValue = String;

    fn compute(&mut self) -> Result<String> {
        guarded(
            || match &self.0 {
                PluginFileCall::Measure {
                    root,
                    path,
                    accepts,
                } => encode(&stage::measure_input(root, path, accepts).map_err(reject)?),
                PluginFileCall::Stage {
                    root,
                    path,
                    in_dir,
                    input,
                    accepts,
                } => {
                    let input: FileInput =
                        serde_json::from_str(input).map_err(|e| reject(internal(e)))?;
                    stage::stage_input(root, path, in_dir, &input, accepts).map_err(reject)?;
                    Ok("null".into())
                }
                PluginFileCall::Outputs {
                    out_dir,
                    files,
                    produces,
                    placed,
                } => {
                    let files: Vec<FileOutput> =
                        serde_json::from_str(files).map_err(|e| reject(internal(e)))?;
                    encode(&out::check_outputs(out_dir, &files, produces, placed).map_err(reject)?)
                }
                PluginFileCall::Matches {
                    path,
                    bytes,
                    blake3,
                    expect,
                } => encode(&out::file_matches(path, *bytes, blake3, expect).map_err(reject)?),
                PluginFileCall::Move(m) => encode(&landed_json(m.run().map_err(reject)?)),
                PluginFileCall::Remove {
                    root,
                    root_id,
                    path,
                    id,
                    evidence,
                    birth,
                } => {
                    // A recorded birth must be the file's, read from the same handle (a file
                    // system that keeps none now cannot prove it: not removed).
                    let verify = |f: &std::fs::File| {
                        if birth.is_some_and(|b| fin_shm::birth_of(f) != Some(b)) {
                            return Ok(false);
                        }
                        match evidence {
                            Some((bytes, blake3)) => out::file_is(f, *bytes, blake3),
                            None => Ok(true),
                        }
                    };
                    let r =
                        fin_shm::remove_confined_verified(root, Some(*root_id), path, *id, &verify)
                            .map_err(reject)?;
                    encode(&match r {
                        fin_shm::Removal::Removed => "removed",
                        fin_shm::Removal::Gone => "gone",
                        fin_shm::Removal::Other => "other",
                    })
                }
            },
            || {},
        )
    }

    fn resolve(&mut self, _env: Env, output: String) -> Result<String> {
        Ok(output)
    }
}

/// The run's input of the source `path` beneath the canonical `root` (`stage::measure_input`):
/// `FileInput` JSON, or rejects `FILE_TYPE_REFUSED {accepts}`, `FILE_INPUT_TOO_LARGE {max}`,
/// `PATH_NOT_ALLOWED`, `ASSET_UNREADABLE`.
#[napi(catch_unwind)]
pub fn plugin_file_measure(
    root: String,
    path: String,
    accepts: Vec<String>,
) -> AsyncTask<PluginFileTask> {
    AsyncTask::new(PluginFileTask(PluginFileCall::Measure {
        root: root.into(),
        path: path.into(),
        accepts,
    }))
}

/// Copies the source `path` beneath the canonical `root` into `inDir` as `inputJson` (a
/// `FileInput`) declares it (`stage::stage_input`); rejects as `pluginFileMeasure` does, and
/// `JOB_INPUT_INVALID {file, reason: changed}` for a source that is not the run's any more.
#[napi(catch_unwind)]
pub fn plugin_file_stage(
    root: String,
    path: String,
    in_dir: String,
    input_json: String,
    accepts: Vec<String>,
) -> AsyncTask<PluginFileTask> {
    AsyncTask::new(PluginFileTask(PluginFileCall::Stage {
        root: root.into(),
        path: path.into(),
        in_dir: in_dir.into(),
        input: input_json,
        accepts,
    }))
}

/// An export's declared `filesJson` (`FileOutput[]`) held to the job's `outDir` after the
/// process exited (`out::check_outputs`): `[{name, mediaType, bytes, blake3?}]` JSON, or rejects
/// `FILE_OUTPUT_INVALID {file, reason}`. A name in `placed` (an earlier run placed it) may be
/// gone from `out/`, and is then answered without `blake3`.
#[napi(catch_unwind)]
pub fn plugin_file_outputs(
    out_dir: String,
    files_json: String,
    produces: Vec<String>,
    placed: Vec<String>,
) -> AsyncTask<PluginFileTask> {
    AsyncTask::new(PluginFileTask(PluginFileCall::Outputs {
        out_dir: out_dir.into(),
        files: files_json,
        produces,
        placed,
    }))
}

/// Whether `path` is, by fin-shm's rule 1, a file of exactly `bytes` bytes with BLAKE3 `blake3`
/// and, with `id` (`"<dev>:<ino>"`) and `birth` (nanoseconds since the epoch, decimal), of that
/// identity and birth time, all read from the one handle opened (`out::file_matches`, #942 review
/// round 5): resolves `true` or `false`, or rejects `IO_ERROR`.
#[napi(catch_unwind)]
pub fn plugin_file_matches(
    path: String,
    bytes: f64,
    blake3: String,
    id: Option<String>,
    birth: Option<String>,
) -> Result<AsyncTask<PluginFileTask>> {
    let bytes = if bytes.is_finite() && bytes >= 0.0 {
        bytes as u64
    } else {
        u64::MAX
    };
    let expect = out::Held {
        id: id.as_deref().map(|s| id_of("id", s)).transpose()?,
        birth: birth.as_deref().map(birth_of_text).transpose()?,
    };
    Ok(AsyncTask::new(PluginFileTask(PluginFileCall::Matches {
        path: path.into(),
        bytes,
        blake3,
        expect,
    })))
}

/// How `pluginFileMove` moves (8L Task 6 review): always confined to `root` (its identity
/// `rootId`, `"<dev>:<ino>"`), never over a file.
#[napi(object)]
pub struct PluginFileMoveOptions {
    pub copy: bool,
    pub keep_source: bool,
    pub public_mode: bool,
    pub root: String,
    pub root_id: String,
    /// The source must be the file of this identity (`"<dev>:<ino>"`) and `expectSize` bytes.
    pub expect_id: Option<String>,
    pub expect_size: Option<f64>,
    /// Test hooks only: the no-replace rename takes the link fallback (a final move that copies).
    pub link_fallback: Option<bool>,
    /// A copy's temporary beside `to` is named with this nonce (decimal, a `u64`), made
    /// exclusively: `.<name>.fin-shm-<pid>-<tempNonce>.tmp`.
    pub temp_nonce: Option<String>,
    /// With `tempNonce`: the temporary's identity is written here (synced) right after it is made,
    /// before anything is written to it (`fin_shm::TempName::record`): `<dev>:<ino>[:<birth>]`.
    pub temp_record: Option<String>,
}

/// Moves `from` to `to` by fin-shm's confined, no-replace commit (`commit_output_landed`):
/// resolves `{id, birth?}`, the identity (`"<dev>:<ino>"`) and birth time (nanoseconds since the
/// epoch, decimal, where the file system keeps one) of the file now at `to`, both from the handle
/// moved or written, read after the move; rejects `SHM_REFUSED {reason}` (`exists`, `escapes`,
/// `changed`, `noSpace`, …).
#[napi(catch_unwind)]
pub fn plugin_file_move(
    from: String,
    to: String,
    cap: f64,
    options: PluginFileMoveOptions,
    cancel: Option<&crate::media::CommitCancel>,
) -> Result<AsyncTask<PluginFileTask>> {
    let expect = match (options.expect_id, options.expect_size) {
        (Some(id), Some(size)) if size.is_finite() && size >= 0.0 => Some(fin_shm::Expect {
            id: id_of("expectId", &id)?,
            size: size as u64,
        }),
        (None, None) => None,
        _ => {
            return Err(reject(CoreError::new(
                "INVALID_REQUEST",
                "expectId and expectSize go together",
            )));
        }
    };
    Ok(AsyncTask::new(PluginFileTask(PluginFileCall::Move(
        Box::new(MoveCall {
            from: from.into(),
            to: to.into(),
            cap: if cap.is_finite() && cap >= 0.0 {
                cap as u64
            } else {
                0
            },
            copy: options.copy,
            keep_source: options.keep_source,
            public_mode: options.public_mode,
            root_id: id_of("rootId", &options.root_id)?,
            root: options.root.into(),
            expect,
            cancel: cancel.map(crate::media::CommitCancel::flag),
            temp_nonce: options
                .temp_nonce
                .as_deref()
                .map(|n| nonce_of("tempNonce", n))
                .transpose()?,
            temp_record: options.temp_record.map(PathBuf::from),
            link_fallback: cfg!(feature = "test-hooks") && options.link_fallback == Some(true),
        }),
    ))))
}

/// A nonce (decimal digits, a `u64`).
pub(crate) fn nonce_of(field: &str, s: &str) -> Result<u64> {
    s.parse::<u64>()
        .ok()
        .filter(|_| s.bytes().all(|b| b.is_ascii_digit()))
        .ok_or_else(|| {
            reject(CoreError::new(
                "INVALID_REQUEST",
                format!("{field} is not a decimal u64"),
            ))
        })
}

/// Removes `path` (below `root`, of identity `rootId`) if it is still the file of identity `id`
/// and, with `bytes` and `blake3`, still exactly that content, and with `birth` (nanoseconds since
/// the epoch, decimal) still of that birth time (`fin_shm::remove_confined_verified`, #942 review
/// rounds 3-4): resolves `"removed"`, `"gone"` (nothing there) or `"other"` (another
/// file, left as it is).
#[napi(catch_unwind)]
pub fn plugin_file_remove(
    root: String,
    root_id: String,
    path: String,
    id: String,
    bytes: Option<f64>,
    blake3: Option<String>,
    birth: Option<String>,
) -> Result<AsyncTask<PluginFileTask>> {
    let birth = birth.as_deref().map(birth_of_text).transpose()?;
    let evidence = match (bytes, blake3) {
        (Some(b), Some(h)) if b.is_finite() && b >= 0.0 => Some((b as u64, h)),
        (None, None) => None,
        _ => {
            return Err(reject(CoreError::new(
                "INVALID_REQUEST",
                "bytes and blake3 go together",
            )));
        }
    };
    Ok(AsyncTask::new(PluginFileTask(PluginFileCall::Remove {
        root_id: id_of("rootId", &root_id)?,
        id: id_of("id", &id)?,
        root: root.into(),
        path: path.into(),
        evidence,
        birth,
    })))
}

fn plugin_error(e: PluginError) -> CoreError {
    // Its code is fin-plugin-api's (a `String`): set after `new`, which takes catalogue literals.
    let mut c = CoreError::new("INTERNAL", e.message).with_details(Value::Object(e.details));
    c.code = e.code;
    c.fix = e.fix;
    c
}

/// A `plugin.file` job's answer (`resultJson`) for its run (`runJson`, the job's params) and
/// its command's `produces`: the decoded `FileResult` as JSON, or `PLUGIN_OUTPUT_INVALID
/// {reason: schema, rule}` / `FILE_OUTPUT_INVALID {file, reason}`.
#[napi(catch_unwind)]
pub fn plugin_file_result_check(
    result_json: String,
    run_json: String,
    produces: Vec<String>,
) -> Result<String> {
    let run: FileRun = serde_json::from_str(&run_json).map_err(|e| reject(internal(e)))?;
    let r = FileResult::decode_checked(&result_json, &run, &produces)
        .map_err(|e| reject(plugin_error(e)))?;
    encode(&r)
}
