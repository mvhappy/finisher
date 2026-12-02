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
    },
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
                } => encode(&out::file_matches(path, *bytes, blake3).map_err(reject)?),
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
/// (`out::file_matches`): resolves `true` or `false`, or rejects `IO_ERROR`.
#[napi(catch_unwind)]
pub fn plugin_file_matches(path: String, bytes: f64, blake3: String) -> AsyncTask<PluginFileTask> {
    let bytes = if bytes.is_finite() && bytes >= 0.0 {
        bytes as u64
    } else {
        u64::MAX
    };
    AsyncTask::new(PluginFileTask(PluginFileCall::Matches {
        path: path.into(),
        bytes,
        blake3,
    }))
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
