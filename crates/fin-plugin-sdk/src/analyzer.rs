//! Analyzer jobs (plan 8C Task 26; Decisions 13 and 14): a `plugin.analyze` v1 run reaches
//! [`Plugin::analyzer`](crate::Plugin::analyzer) as an [`AnalyzerCall`] for a plugin with
//! [`Plugin::ANALYZERS`](crate::Plugin::ANALYZERS), in a cold process whose job has `in/`
//! (read) and `out/` (write) as the handles `in` and `out`.
//!
//! The analyzer's host side is [`Host`]'s:
//! - [`Host::media_pcm`]: the `media.pcm` call (a range of the input's decoded audio copied into
//!   `in/`), then [`Host::read_whole`] of the file it names;
//! - [`Host::progress`] from the job's thread, and [`Host::progress_sink`] for any other thread:
//!   both write the `progress` line themselves, so a report from a timer thread never waits on
//!   the job's thread (fin-analyze's ticker calls it under its own lock); dropped once the job is
//!   cancelled, as `log` is;
//! - [`Host::write_output`]: `out/<name>` written whole, its size the declared one, and
//!   [`AnalyzerCall::artifact`], which writes it and makes the result's [`ArtifactOut`] (kind,
//!   size, BLAKE3).
//!
//! **Errors.** An analyzer the code lacks (its manifest names one) is
//! [`AnalyzerCall::unknown`]: `PLUGIN_PROTOCOL {reason: unknownAnalyzer, analyzer}`, as an
//! unknown command or hook handler is. An output that is not a plain name is
//! `PLUGIN_OUTPUT_INVALID {reason: name, file}`, one over [`MAX_OUTPUT_BYTES`] `{reason: size,
//! file, bytes, max}`; a `media.pcm` request that is not well formed is `PLUGIN_PROTOCOL
//! {reason: params, method}` before anything is sent, and the host's refusals arrive as they are
//! (`MEDIA_LIMIT`, `ARTIFACT_NOT_FOUND`, `INVALID_REQUEST`).

use fin_jobs::worker::{CancelToken, Reporter};
use fin_jobs::{Progress, ProgressUnit};
use fin_plugin_api::protocol::calls::HostMethod;
use fin_plugin_api::protocol::calls_analysis::{MediaPcm, MediaPcmReply};
use fin_plugin_api::protocol::errors::codes::{PLUGIN_OUTPUT_INVALID, PLUGIN_PROTOCOL};
use fin_plugin_api::protocol::{AnalyzeRun, ArtifactOut, PluginError, output_name_ok};

use crate::command::protocol;
use crate::host::Host;
use crate::roots::{FileMode, Roots};

/// The largest output the host copies (its `commitArtifact` cap, Decision 14).
pub const MAX_OUTPUT_BYTES: u64 = 64 << 20;

/// One analysis: the host-built [`AnalyzeRun`] (the analyzer's id, the artifact and recipe the
/// host computed, the input, the resolved params and the models).
#[derive(Debug, Clone, PartialEq)]
pub struct AnalyzerCall {
    pub run: AnalyzeRun,
}

impl From<AnalyzeRun> for AnalyzerCall {
    fn from(run: AnalyzeRun) -> AnalyzerCall {
        AnalyzerCall { run }
    }
}

impl AnalyzerCall {
    /// The analyzer's id in the manifest.
    pub fn analyzer(&self) -> &str {
        &self.run.analyzer
    }

    /// The answer to an analyzer this plugin does not implement (its manifest names one its
    /// code lacks): `PLUGIN_PROTOCOL {reason: unknownAnalyzer, analyzer}`.
    pub fn unknown(&self) -> PluginError {
        unknown_analyzer(&self.run.analyzer)
    }

    /// Writes `out/<file>` ([`Host::write_output`]) and describes it for the result: the run's
    /// artifact kind, its size and BLAKE3.
    pub fn artifact(
        &self,
        host: &Host,
        file: &str,
        bytes: &[u8],
    ) -> Result<ArtifactOut, PluginError> {
        host.write_output(file, bytes)?;
        Ok(ArtifactOut {
            kind: self.run.artifact.kind.clone(),
            file: file.to_owned(),
            bytes: bytes.len() as u64,
            content_blake3: blake3::hash(bytes).to_hex().to_string(),
        })
    }
}

/// [`AnalyzerCall::unknown`] for the analyzer `id`.
pub fn unknown_analyzer(id: &str) -> PluginError {
    protocol(
        "unknownAnalyzer",
        format!("the plugin does not implement the analyzer {id:?}"),
    )
    .with("analyzer", id)
}

fn output_error(reason: &str, file: &str, message: String) -> PluginError {
    PluginError::new(PLUGIN_OUTPUT_INVALID, message)
        .with("reason", reason)
        .with("file", file)
}

/// Sends progress for one job from any thread (`Clone + Send + Sync`): each report is the
/// `progress` line, written by the caller's thread; none once the job is cancelled. It is the
/// job's: a thread that holds one must stop with the job (fin-analyze's ticker is joined
/// before `Plugin::analyzer` returns); one kept past the job's end would report for a finished
/// job.
#[derive(Clone)]
pub struct ProgressSink {
    reporter: Reporter,
    token: CancelToken,
}

impl ProgressSink {
    /// Reports `done` of `total` in `unit`, in `phase`.
    pub fn send(&self, done: f64, total: Option<f64>, unit: ProgressUnit, phase: Option<&str>) {
        if self.token.is_cancelled() {
            return;
        }
        let mut p = Progress::new(done, unit);
        p.total = total;
        p.phase = phase.map(str::to_owned);
        self.reporter.progress(p);
    }
}

impl Host {
    /// The process's handle roots (for `fin_plugin_sdk::onnx` sessions under the job's
    /// handles). They name no path.
    pub fn roots(&self) -> &Roots {
        &self.roots
    }

    /// `media.pcm` (`media:read`): `req` checked first (exactly one of fingerprint and asset, a
    /// non-empty range: else `PLUGIN_PROTOCOL {reason: params, method}`, nothing sent). The
    /// reply names a file in `in/`, read with [`Host::read_whole`].
    pub fn media_pcm(&self, req: &MediaPcm) -> Result<MediaPcmReply, PluginError> {
        let method = HostMethod::MediaPcm;
        req.check().map_err(|why| {
            protocol("params", format!("{}: {why}", method.name())).with("method", method.name())
        })?;
        self.call(method, req)
    }

    /// The whole of `path` under `handle`, at most `cap` bytes: a larger file is
    /// `PLUGIN_PROTOCOL {reason: size, handle, path, cap}`; the open's refusals are
    /// [`Host::open`]'s.
    pub fn read_whole(&self, handle: &str, path: &str, cap: u64) -> Result<Vec<u8>, PluginError> {
        let mut f = self.open(handle, path, FileMode::Read)?;
        if f.size()? > cap {
            return Err(PluginError::new(
                PLUGIN_PROTOCOL,
                format!("{handle}:{path} is over {cap} bytes"),
            )
            .with("reason", "size")
            .with("handle", handle)
            .with("path", path)
            .with("cap", cap));
        }
        let bytes = f.read_at(0, usize::try_from(cap).unwrap_or(usize::MAX))?;
        Ok(bytes)
    }

    /// Writes `out/<name>` whole and syncs it: its size is `bytes`'s, the declared size of the
    /// result. `name` is a plain output name; at most [`MAX_OUTPUT_BYTES`]. A file already there
    /// (an earlier attempt's: `out/` is the job's, not the attempt's), a link included, is
    /// removed first and a new file written in its place, so a link there is never followed.
    pub fn write_output(&self, name: &str, bytes: &[u8]) -> Result<(), PluginError> {
        if !output_name_ok(name) {
            return Err(output_error(
                "name",
                name,
                format!("{name:?} is not a plain output name"),
            ));
        }
        let len = bytes.len() as u64;
        if len > MAX_OUTPUT_BYTES {
            return Err(output_error(
                "size",
                name,
                format!("an output of {len} bytes passes {MAX_OUTPUT_BYTES}"),
            )
            .with("bytes", len)
            .with("max", MAX_OUTPUT_BYTES));
        }
        self.write_whole(name, bytes)
    }

    /// `out/<name>` written whole and synced, an earlier file or a link there replaced (a link is
    /// never followed): the part of [`Host::write_output`] a file command's
    /// [`FileCall::write_output`](crate::FileCall::write_output) shares, with its own name and
    /// size rules checked first.
    pub(crate) fn write_whole(&self, name: &str, bytes: &[u8]) -> Result<(), PluginError> {
        if self.list("out", "")?.iter().any(|e| e.name == name) {
            self.remove("out", name)?;
        }
        let mut f = self.open("out", name, FileMode::Write)?;
        f.write_at(0, bytes)?;
        f.sync()
    }

    /// Reports progress from the job's thread ([`ProgressSink::send`]).
    pub fn progress(&self, done: f64, total: Option<f64>, unit: ProgressUnit, phase: Option<&str>) {
        self.progress_sink().send(done, total, unit, phase);
    }

    /// A handle that reports this job's progress from any thread.
    pub fn progress_sink(&self) -> ProgressSink {
        ProgressSink {
            reporter: self.reporter.clone(),
            token: self.token.clone(),
        }
    }
}
