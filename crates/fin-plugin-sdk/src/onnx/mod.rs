//! ONNX Runtime sessions over the host-provided library (feature `onnx`; sub-project 8 spec
//! §3.2, plan 8C Decision 12 and Task 11).
//!
//! The host names the runtime a job may load in [`PluginContext::runtimes`]
//! (`onnxruntime: {version}`) and grants its folder as the read-only handle
//! `runtime:onnxruntime` (arch D46, #312: no host path reaches a plugin). [`Onnx::init_from`]
//! loads the library under that root, once per process and by absolute path only, refuses a
//! library whose reported version is not the context's (`ANALYSIS_FAILED {stage: runtime,
//! reason: version}`), and builds the one ONNX Runtime environment with its telemetry off
//! ([`crate::onnx_telemetry`]). [`Onnx::session`] opens a model file under its handle
//! `model:<id>` with Decision A1's settings, which no caller can change: the CPU provider, 4
//! intra-op threads, 1 inter-op thread, sequential execution, deterministic compute and the
//! graph optimisation level fixed at [`OPTIMIZATION`]. Before ONNX Runtime opens a graph,
//! every external-data file it names must be a plain name on the model's file list.
//!
//! Every failure is `ANALYSIS_FAILED {stage: runtime, reason}` with `reason` one of
//! `telemetry`, `path` (no runtime in the context, a file the model does not list), `load`,
//! `version`, `loaded` (the process already loaded another library), `externalData`
//! (`{model, rule}`) or `session` (`{model}`), except the handle refusals of [`crate::roots`]
//! (a handle the job may not use, a root that is relative, missing or of the wrong kind), which
//! pass through as they are. No message names a host path.

mod external;
mod library;

use std::collections::BTreeMap;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use fin_plugin_api::protocol::handles::HandleInfo;
use fin_plugin_api::protocol::{ModelPath, PluginContext, PluginError};
use ort::environment::Environment;
use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;

use crate::host::Host;
use crate::onnx_telemetry;
use crate::roots::{AsRoot, Roots, resolve};

pub use library::{file_name, version_matches};
/// `ort`'s session type: what [`Onnx::session`] answers.
pub use ort;

/// The error code of every refusal here (pl §13).
pub const ANALYSIS_FAILED: &str = "ANALYSIS_FAILED";
/// The runtime's name in [`PluginContext::runtimes`].
pub const RUNTIME: &str = "onnxruntime";
/// The handle the runtime's folder is granted as.
pub const RUNTIME_HANDLE: &str = "runtime:onnxruntime";
/// Decision A1: intra-op threads on every machine.
pub const INTRA_THREADS: usize = 4;
/// Decision A1: inter-op threads.
pub const INTER_THREADS: usize = 1;
/// Decision A1's fixed optimisation level: `Level2` ("extended": semantics-preserving fusions
/// for the CPU provider). `Level3` adds layout transforms chosen by the CPU's instruction set,
/// which would make the graph differ between machines.
pub const OPTIMIZATION: GraphOptimizationLevel = GraphOptimizationLevel::Level2;

fn failed(reason: &str, message: impl Into<String>) -> PluginError {
    PluginError::new(ANALYSIS_FAILED, message)
        .with("stage", "runtime")
        .with("reason", reason)
}

/// `message` with `path` (and its folder) replaced, so no host path leaves the SDK.
fn scrub(message: &str, path: &Path) -> String {
    let mut m = message.replace(&*path.to_string_lossy(), "<file>");
    if let Some(dir) = path.parent().map(|d| d.to_string_lossy().into_owned())
        && !dir.is_empty()
    {
        m = m.replace(&dir, "<dir>");
    }
    m
}

/// ONNX Runtime, loaded once in this process: the library's version and its environment.
pub struct Onnx {
    path: PathBuf,
    version: String,
    env: Environment,
}

impl std::fmt::Debug for Onnx {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Onnx")
            .field("version", &self.version)
            .finish()
    }
}

/// The process's runtime once loaded (the library is never unloaded, ONNX Runtime allows one
/// environment per process).
static LOADED: Mutex<Option<&'static Onnx>> = Mutex::new(None);

impl Onnx {
    /// The runtime the job's context names, loaded once per process ([`Onnx::init_with`] over
    /// the job's roots and context).
    pub fn init_from(host: &Host) -> Result<&'static Onnx, PluginError> {
        Onnx::init_with(&host.roots, host.context())
    }

    /// [`Onnx::init_from`] over explicit roots and context (tests and tools).
    pub fn init_with(roots: &Roots, ctx: &PluginContext) -> Result<&'static Onnx, PluginError> {
        // Before anything maps the library: the variable counts only before ONNX Runtime
        // initialises (#157).
        onnx_telemetry::check().map_err(|e| failed("telemetry", e.to_string()))?;
        let Some(named) = ctx.runtimes.get(RUNTIME) else {
            return Err(failed(
                "path",
                format!("the job's context names no {RUNTIME} runtime"),
            ));
        };
        let file = library::file_name(&named.version);
        let path = resolve(
            roots,
            &ctx.handles,
            RUNTIME_HANDLE,
            &file,
            false,
            AsRoot::Never,
        )?;
        let mut loaded = LOADED.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(onnx) = *loaded
            && onnx.path == path
        {
            if !library::version_matches(&onnx.version, &named.version) {
                return Err(version_refusal(&onnx.version, &named.version));
            }
            return Ok(onnx);
        }
        // Another library is never mapped beside the one this process runs (its initialisers
        // would run too).
        if loaded.is_some() {
            return Err(failed(
                "loaded",
                "this process already loaded another ONNX Runtime library",
            ));
        }
        // Mapped and asked before `ort` sees it. A refused library stays mapped (ONNX Runtime's
        // static state is not unloaded safely); no environment is built from it.
        let version = library::open(&path).map_err(|e| failed("load", scrub(&e, &path)))?;
        if !library::version_matches(&version, &named.version) {
            return Err(version_refusal(&version, &named.version));
        }
        let env = ort::init_from(&path)
            .map_err(|e| failed("load", scrub(&e.to_string(), &path)))?
            .with_telemetry(onnx_telemetry::TELEMETRY_EVENTS)
            .build()
            .map_err(|e| failed("load", scrub(&e.to_string(), &path)))?;
        let onnx: &'static Onnx = Box::leak(Box::new(Onnx { path, version, env }));
        *loaded = Some(onnx);
        Ok(onnx)
    }

    /// The version the loaded library reports (the recipe's runtime class).
    pub fn version(&self) -> &str {
        &self.version
    }

    /// A session over `file` of `model` (one of its [`ModelPath::files`], under the handle
    /// `model:<id>`), with Decision A1's settings.
    pub fn session(
        &self,
        host: &Host,
        model: &ModelPath,
        file: &str,
    ) -> Result<Session, PluginError> {
        self.session_with(&host.roots, &host.context().handles, model, file)
    }

    /// [`Onnx::session`] over explicit roots and handles (tests and tools).
    pub fn session_with(
        &self,
        roots: &Roots,
        handles: &BTreeMap<String, HandleInfo>,
        model: &ModelPath,
        file: &str,
    ) -> Result<Session, PluginError> {
        if !model.files.iter().any(|f| f == file) {
            return Err(failed(
                "path",
                format!("the model {} lists no file {file:?}", model.id),
            )
            .with("model", model.id.as_str()));
        }
        let handle = format!("model:{}", model.id);
        let path = resolve(roots, handles, &handle, file, false, AsRoot::Never)?;
        let external = |rule: &str, message: String| {
            failed("externalData", message)
                .with("model", model.id.as_str())
                .with("rule", rule)
        };
        let graph = File::open(&path).map_err(|e| {
            failed(
                "session",
                format!("{file} could not be opened: {}", e.kind()),
            )
            .with("model", model.id.as_str())
        })?;
        let names = external::locations(BufReader::new(graph))
            .map_err(|e| external("graph", format!("{file}: {e}")))?;
        for name in &names {
            if let Some(rule) = external::refusal(name, &model.files) {
                // A plain name is echoed; anything else may be a path, so it is not.
                let what = if rule == "notListed" {
                    format!("the external-data file {name:?}")
                } else {
                    "an external-data file outside its model's folder".to_owned()
                };
                return Err(external(
                    rule,
                    format!("{file} names {what}, not one of its model's files"),
                ));
            }
        }
        let session_failed =
            |e: String| failed("session", scrub(&e, &path)).with("model", model.id.as_str());
        Session::builder(&self.env)
            .and_then(|b| b.with_intra_threads(INTRA_THREADS).map_err(Into::into))
            .and_then(|b| b.with_inter_threads(INTER_THREADS).map_err(Into::into))
            .and_then(|b| b.with_parallel_execution(false).map_err(Into::into))
            .and_then(|b| b.with_deterministic_compute(true).map_err(Into::into))
            .and_then(|b| b.with_optimization_level(OPTIMIZATION).map_err(Into::into))
            .and_then(|mut b| b.commit_from_file(&path))
            .map_err(|e| session_failed(e.to_string()))
    }
}

fn version_refusal(reported: &str, named: &str) -> PluginError {
    failed(
        "version",
        format!("the ONNX Runtime library reports {reported:?}; the job's context names {named:?}"),
    )
}
