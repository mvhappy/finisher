//! The process: a `fin_jobs::worker` family named `plugin` serving `plugin.command` v1 (and
//! `plugin.hook` v1 for a plugin with [`Plugin::HOOKS`], 7F Decision 20; `plugin.analyze` v1
//! for one with [`Plugin::ANALYZERS`], 8C Task 26; `plugin.file` v1 for one with
//! [`Plugin::FILE_COMMANDS`], 8L Task 3; `plugin.ui` v1 for one with [`Plugin::SURFACES`], 8K
//! Task 8), run in the runtime's
//! plugin mode (plan 8B Decision 21). `fin_jobs` owns the wire: `hello`, the
//! reader and its cancel routing, `alive`, `call`/`reply`, `result`/`error`, `ready` when warm,
//! exit 0 after a cold job, exit 70 when the host is gone, a caught panic answered
//! `WORKER_CRASHED` and exit 101. This module adds the plugin's own rules: a cancelled job
//! ends `JOB_CANCELLED` whatever the command returns, and a result or error is checked
//! against the 1 MiB line before `fin_jobs` sends it (`PLUGIN_PROTOCOL {reason: tooLarge}`).

use std::sync::{Arc, OnceLock};

use fin_jobs::codec::{self, CodecError};
use fin_jobs::worker::{Channel, Family, JobCtx};
use fin_jobs::{JobError, KindVersion, StartJob, WorkerMsg};
use fin_plugin_api::features::TX_FLOOR;
use fin_plugin_api::protocol::{
    ANALYZE_KIND, ANALYZE_KIND_VERSION, AnalyzeRun, COMMAND_KIND, COMMAND_KIND_VERSION, CommandOut,
    CommandRun, FILE_KIND, FILE_KIND_VERSION, FileResult, FileRun, HOOK_KIND, HOOK_KIND_VERSION,
    HookRun, PluginContext, UI_KIND, UI_KIND_VERSION, UiRender, UiRenderOut,
};
use serde::Serialize;
use serde_json::Value;

use crate::analyzer::AnalyzerCall;
use crate::command::{CommandCall, Plugin, cancelled, error_to_job, protocol};
use crate::file_command::{FileCall, check_result};
use crate::hook::HookCall;
use crate::host::Host;
use crate::roots::Roots;
use crate::surface::SurfaceCall;

/// The family every plugin process names in `hello` (Decision 3: one family for all plugins).
pub const FAMILY: &str = "plugin";

/// The argument that makes a process warm (Decision 21): the last one.
pub const WARM_ARG: &str = "--warm";

const COMMAND: KindVersion = KindVersion::new(COMMAND_KIND, COMMAND_KIND_VERSION);
const HOOK: KindVersion = KindVersion::new(HOOK_KIND, HOOK_KIND_VERSION);
const ANALYZE: KindVersion = KindVersion::new(ANALYZE_KIND, ANALYZE_KIND_VERSION);
const FILE: KindVersion = KindVersion::new(FILE_KIND, FILE_KIND_VERSION);
const UI: KindVersion = KindVersion::new(UI_KIND, UI_KIND_VERSION);

/// The kinds `hello` announces: `plugin.command` v1, then `plugin.hook` v1 with
/// [`Plugin::HOOKS`], `plugin.analyze` v1 with [`Plugin::ANALYZERS`] and `plugin.file` v1 with
/// [`Plugin::FILE_COMMANDS`].
pub fn kinds_for(hooks: bool, analyzers: bool, files: bool) -> &'static [KindVersion] {
    kinds_with(hooks, analyzers, files, false)
}

/// [`kinds_for`], then `plugin.ui` v1 with [`Plugin::SURFACES`] (8K Task 8).
pub fn kinds_with(
    hooks: bool,
    analyzers: bool,
    files: bool,
    surfaces: bool,
) -> &'static [KindVersion] {
    static TABLE: OnceLock<Vec<Vec<KindVersion>>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        (0..16u8)
            .map(|bits| {
                let mut kinds = vec![COMMAND];
                for (bit, kind) in [(1, HOOK), (2, ANALYZE), (4, FILE), (8, UI)] {
                    if bits & bit != 0 {
                        kinds.push(kind);
                    }
                }
                kinds
            })
            .collect()
    });
    let bits =
        u8::from(hooks) | u8::from(analyzers) << 1 | u8::from(files) << 2 | u8::from(surfaces) << 3;
    &table[usize::from(bits)]
}

/// [`kinds_for`] of a plugin without file commands.
pub fn kinds_of(hooks: bool, analyzers: bool) -> &'static [KindVersion] {
    kinds_for(hooks, analyzers, false)
}

/// Whether the process was started warm: its last argument is [`WARM_ARG`].
pub fn warm_from_args(args: impl IntoIterator<Item = String>) -> bool {
    args.into_iter().last().as_deref() == Some(WARM_ARG)
}

/// Runs `P` over stdin and stdout and exits ([`crate::main!`]). The handles' roots are read
/// from the environment once, here ([`Roots::from_process_env`]).
pub fn run<P: Plugin + Send>() -> ! {
    let warm = warm_from_args(std::env::args().skip(1));
    let family = PluginFamily::<P>::new(warm, Roots::from_process_env());
    fin_jobs::worker::run_plugin(family, crate::PROTOCOL_MINOR)
}

/// Runs `P` over `chan` and returns the exit code (in-memory tests); the roots are this
/// process's environment's.
pub fn run_on<P: Plugin + Send>(chan: Channel, warm: bool) -> i32 {
    run_on_with::<P>(chan, warm, Roots::from_process_env())
}

/// [`run_on`] with the handles' roots `roots` (in-memory tests).
pub fn run_on_with<P: Plugin + Send>(chan: Channel, warm: bool, roots: Roots) -> i32 {
    fin_jobs::worker::run_plugin_on(
        PluginFamily::<P>::new(warm, roots),
        chan,
        crate::PROTOCOL_MINOR,
    )
}

struct PluginFamily<P> {
    plugin: P,
    warm: bool,
    roots: Arc<Roots>,
}

impl<P: Plugin> PluginFamily<P> {
    fn new(warm: bool, roots: Roots) -> PluginFamily<P> {
        PluginFamily {
            plugin: P::default(),
            warm,
            roots: Arc::new(roots),
        }
    }
}

impl<P: Plugin + Send> Family for PluginFamily<P> {
    fn name(&self) -> &'static str {
        FAMILY
    }

    fn kinds(&self) -> &'static [KindVersion] {
        kinds_with(P::HOOKS, P::ANALYZERS, P::FILE_COMMANDS, P::SURFACES)
    }

    fn warm(&self) -> bool {
        self.warm
    }

    fn run(&mut self, job: &StartJob, ctx: &mut JobCtx<'_>) -> Result<Value, JobError> {
        let outcome = self.serve(job, ctx);
        if ctx.cancel_token().is_cancelled() {
            return Err(error_to_job(cancelled()));
        }
        fit(&job.id, outcome)
    }
}

impl<P: Plugin> PluginFamily<P> {
    fn serve(&mut self, job: &StartJob, ctx: &mut JobCtx<'_>) -> Result<Value, JobError> {
        let (call, context) = decode::<P>(job).map_err(error_to_job)?;
        let rev = match &call {
            Call::Command(c) => Some(c.rev),
            // A file run reads the snapshot held at submit: its pages are of that rev.
            Call::File(f) => f.run.snapshot.as_ref().map(|s| s.rev),
            Call::Hook(_) | Call::Analyze(_) | Call::Surface(_) => None,
        };
        let host = Host::new(
            ctx.reporter(),
            ctx.cancel_token(),
            context,
            rev,
            Arc::clone(&self.roots),
            ctx.plugin_files().to_vec(),
        );
        if host.cancelled() {
            return Err(error_to_job(cancelled()));
        }
        match call {
            Call::Command(c) => {
                let floor = host.has_feature(TX_FLOOR.id().as_str());
                encode(self.plugin.command(&host, c).map(|o| stamp(o, floor)))
            }
            Call::Hook(h) => encode(self.plugin.hook(&host, h)),
            Call::Surface(c) => encode(
                self.plugin
                    .surface(&host, c)
                    .map(|state| UiRenderOut { state }),
            ),
            Call::Analyze(a) => encode(self.plugin.analyzer(&host, *a)),
            Call::File(f) => {
                let floor = host.has_feature(TX_FLOOR.id().as_str());
                let run = f.run.clone();
                let out = self
                    .plugin
                    .file_commands(&host, *f)
                    .and_then(|out| check_result(&out, &run).map(|()| out));
                encode(out.map(|o| stamp_file(o, floor)))
            }
        }
    }
}

/// An import's transaction is stamped as a command's is ([`stamp`]); the other answers are
/// unchanged.
fn stamp_file(out: FileResult, host_reads_floor: bool) -> FileResult {
    match out {
        FileResult::Import { mut tx } => {
            let schema = tx.schema_version.unwrap_or(fin_core::model::SCHEMA_VERSION);
            let ours = schema == fin_core::model::SCHEMA_VERSION;
            tx.min_schema_version = match (host_reads_floor, tx.min_schema_version) {
                (false, _) => None,
                (true, None) if ours => fin_core::upgrade::floor_for(schema),
                (true, set) => set,
            };
            tx.schema_version = Some(schema);
            FileResult::Import { tx }
        }
        out => out,
    }
}

/// A transaction without a model schema gets this build's: its ops are fin-core's as this
/// plugin was built (audit PLUG-1). Its floor goes beside it only to a host that announces it
/// reads one (`host_reads_floor`, `wire:tx.minSchemaVersion`, #720): a host built before the key
/// refuses it, so it gets the form it always read.
fn stamp(out: CommandOut, host_reads_floor: bool) -> CommandOut {
    let out = match out {
        CommandOut::Tx {
            ops,
            schema_version: None,
            min_schema_version,
        } => CommandOut::Tx {
            ops,
            schema_version: Some(fin_core::model::SCHEMA_VERSION),
            min_schema_version,
        },
        out => out,
    };
    out.with_floor_for(host_reads_floor)
}

/// A handler's answer as the job's result value.
fn encode<T: Serialize>(out: Result<T, crate::PluginError>) -> Result<Value, JobError> {
    let out = out.map_err(error_to_job)?;
    serde_json::to_value(out).map_err(|e| {
        error_to_job(protocol(
            "badResult",
            format!("the result does not encode: {e}"),
        ))
    })
}

/// The longest message an oversized error keeps, in bytes.
const SHORT_MESSAGE: usize = 1024;

/// `outcome` as it fits one envelope line: a result over the cap becomes `PLUGIN_PROTOCOL
/// {reason: tooLarge, bytes}`; an error over it is retried with its message cut to 1 KiB and
/// no details, then becomes that fixed error.
fn fit(job: &str, outcome: Result<Value, JobError>) -> Result<Value, JobError> {
    let error = match outcome {
        Ok(value) => {
            let msg = WorkerMsg::Result {
                job: job.to_owned(),
                value,
            };
            return match (oversize(&msg), msg) {
                (None, WorkerMsg::Result { value, .. }) => Ok(value),
                (Some(bytes), _) => Err(too_large(bytes)),
                (None, _) => unreachable!("a result message"),
            };
        }
        Err(error) => error,
    };
    let as_msg = |error| WorkerMsg::Error {
        job: job.to_owned(),
        error,
        item_errors: None,
    };
    let msg = as_msg(error);
    let Some(bytes) = oversize(&msg) else {
        return Err(error_of(msg));
    };
    let mut short = error_of(msg);
    short.message = cut(short.message, SHORT_MESSAGE);
    short.details = Value::Object(Default::default());
    let msg = as_msg(short);
    match oversize(&msg) {
        None => Err(error_of(msg)),
        Some(_) => Err(too_large(bytes)),
    }
}

/// The length of `msg`'s line when it passes the envelope's cap (`seq` counted at its widest).
fn oversize(msg: &WorkerMsg) -> Option<usize> {
    match codec::encode(u64::MAX, msg) {
        Err(CodecError::TooLong { len }) => Some(len),
        _ => None,
    }
}

fn error_of(msg: WorkerMsg) -> JobError {
    match msg {
        WorkerMsg::Error { error, .. } => error,
        _ => unreachable!("an error message"),
    }
}

/// `text` cut to at most `max` bytes, on a character boundary.
fn cut(mut text: String, max: usize) -> String {
    if text.len() > max {
        let end = (0..=max)
            .rev()
            .find(|&i| text.is_char_boundary(i))
            .unwrap_or(0);
        text.truncate(end);
    }
    text
}

fn too_large(bytes: usize) -> JobError {
    error_to_job(
        protocol(
            "tooLarge",
            format!("the answer is a line of {bytes} bytes, over 1 MiB"),
        )
        .with("bytes", bytes),
    )
}

/// What a job asks for.
enum Call {
    Command(CommandCall),
    Hook(HookCall),
    Analyze(Box<AnalyzerCall>),
    File(Box<FileCall>),
    Surface(SurfaceCall),
}

/// The job's call and context; `PLUGIN_PROTOCOL {reason: kind | params | context}`. A
/// `plugin.hook` job is a `kind` error for a plugin without hooks, a `plugin.analyze` job for
/// one without analyzers, a `plugin.file` job for one without file commands, a `plugin.ui` job
/// for one without surfaces.
fn decode<P: Plugin>(job: &StartJob) -> Result<(Call, PluginContext), crate::PluginError> {
    let v = job.kind_version;
    let bad_params = |what: &str, e: serde_json::Error| {
        protocol("params", format!("the {what} does not decode: {e}"))
    };
    let call = if job.kind == COMMAND_KIND && v == COMMAND_KIND_VERSION {
        let run: CommandRun =
            serde_json::from_value(job.params.clone()).map_err(|e| bad_params("command run", e))?;
        Call::Command(run.into())
    } else if P::HOOKS && job.kind == HOOK_KIND && v == HOOK_KIND_VERSION {
        let run: HookRun =
            serde_json::from_value(job.params.clone()).map_err(|e| bad_params("hook run", e))?;
        Call::Hook(run.into())
    } else if P::ANALYZERS && job.kind == ANALYZE_KIND && v == ANALYZE_KIND_VERSION {
        let run: AnalyzeRun =
            serde_json::from_value(job.params.clone()).map_err(|e| bad_params("analyze run", e))?;
        Call::Analyze(Box::new(run.into()))
    } else if P::FILE_COMMANDS && job.kind == FILE_KIND && v == FILE_KIND_VERSION {
        let run: FileRun =
            serde_json::from_value(job.params.clone()).map_err(|e| bad_params("file run", e))?;
        Call::File(Box::new(run.into()))
    } else if P::SURFACES && job.kind == UI_KIND && v == UI_KIND_VERSION {
        let run: UiRender =
            serde_json::from_value(job.params.clone()).map_err(|e| bad_params("render", e))?;
        Call::Surface(run.into())
    } else {
        let serves: Vec<String> = kinds_with(P::HOOKS, P::ANALYZERS, P::FILE_COMMANDS, P::SURFACES)
            .iter()
            .map(|k| format!("{} v{}", k.kind, k.version))
            .collect();
        return Err(protocol(
            "kind",
            format!(
                "a plugin serves {}, not {} v{v}",
                serves.join(" and "),
                job.kind
            ),
        )
        .with("kind", job.kind.clone()));
    };
    let extra = job.extra.clone().unwrap_or(Value::Null);
    let context: PluginContext = serde_json::from_value(extra)
        .map_err(|e| protocol("context", format!("start.extra is no plugin context: {e}")))?;
    Ok((call, context))
}
