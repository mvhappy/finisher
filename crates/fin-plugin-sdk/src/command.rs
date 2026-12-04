//! What a plugin implements ([`Plugin`]), the call it gets ([`CommandCall`]) and the mapping
//! between the protocol's [`PluginError`] and the envelope's `JobError`.

use fin_jobs::JobError;
use fin_plugin_api::protocol::errors::codes;
use fin_plugin_api::protocol::{
    AnalyzeResult, CommandOut, CommandRun, FileResult, HookReply, PluginError,
};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use crate::analyzer::AnalyzerCall;
use crate::file_command::FileCall;
use crate::hook::HookCall;
use crate::host::Host;
use crate::surface::SurfaceCall;

/// A plugin: one value per process, made with `Default` before `hello`, serving every command,
/// hook and analyzer job the process gets (a warm process serves many, one at a time; an
/// analyzer's process is cold).
pub trait Plugin: Default {
    /// Whether the plugin has hook handlers (its manifest's `contributes.hooks`): `hello` then
    /// announces `plugin.hook` v1 beside `plugin.command` v1, and hook jobs reach [`Plugin::hook`].
    const HOOKS: bool = false;

    /// Whether the plugin has analyzers (its manifest's `contributes.analyzers`): `hello` then
    /// announces `plugin.analyze` v1, and analyze jobs reach [`Plugin::analyzer`].
    const ANALYZERS: bool = false;

    /// Whether the plugin has file commands (its manifest's `contributes.fileCommands`): `hello`
    /// then announces `plugin.file` v1, and file jobs reach [`Plugin::file_commands`].
    const FILE_COMMANDS: bool = false;

    /// Whether the plugin renders surfaces (a status item or pane of its `contributes.ui` that
    /// declares `state`): `hello` then announces `plugin.ui` v1, and render jobs reach
    /// [`Plugin::surface`].
    const SURFACES: bool = false;

    /// Runs the manifest command `call.name`. A name the plugin does not implement answers
    /// [`CommandCall::unknown`] (the default, for a plugin with hooks only).
    fn command(&mut self, host: &Host, call: CommandCall) -> Result<CommandOut, PluginError> {
        let _ = host;
        Err(call.unknown())
    }

    /// Runs the manifest hook handler `call.handler` for `call.request`, dispatching by name as
    /// commands do. A name the plugin does not implement answers [`HookCall::unknown`] (the
    /// default). An error is a failed hook, which the host resolves by the event's `onTimeout`.
    fn hook(&mut self, host: &Host, call: HookCall) -> Result<HookReply, PluginError> {
        let _ = host;
        Err(call.unknown())
    }

    /// Runs the manifest analyzer `call.run.analyzer` (a cold job: its artifact written to
    /// `out/` with [`AnalyzerCall::artifact`]). A name the plugin does not implement answers
    /// [`AnalyzerCall::unknown`] (the default).
    fn analyzer(&mut self, host: &Host, call: AnalyzerCall) -> Result<AnalyzeResult, PluginError> {
        let _ = host;
        Err(call.unknown())
    }

    /// Runs the manifest file command `call.command()` (a cold job: its input read from `in/`
    /// with [`FileCall::read_input`], its outputs written to `out/` with
    /// [`FileCall::write_output`]). It answers the [`FileResult`] of its run's direction, which
    /// the SDK checks before it sends it. A name the plugin does not implement answers
    /// [`FileCall::unknown`] (the default).
    fn file_commands(&mut self, host: &Host, call: FileCall) -> Result<FileResult, PluginError> {
        let _ = host;
        Err(call.unknown())
    }

    /// Renders the surface `call.surface` (a warm job, at most 2 s): its state document, which
    /// the host checks against the surface's `state` schema. A surface the plugin does not
    /// implement answers [`SurfaceCall::unknown`] (the default).
    fn surface(&mut self, host: &Host, call: SurfaceCall) -> Result<Value, PluginError> {
        let _ = host;
        Err(call.unknown())
    }
}

/// A command run: the host has checked `args` against the command's schema and pinned `rev` to
/// the head of `branch` ([`CommandRun`]).
#[derive(Debug, Clone, PartialEq)]
pub struct CommandCall {
    /// The command's name in the manifest (not the `plugin:<id>/` registry name).
    pub name: String,
    pub args: Value,
    pub project: String,
    pub branch: String,
    pub rev: u64,
}

impl From<CommandRun> for CommandCall {
    fn from(r: CommandRun) -> CommandCall {
        CommandCall {
            name: r.command,
            args: r.args,
            project: r.project,
            branch: r.branch,
            rev: r.rev,
        }
    }
}

impl CommandCall {
    /// The arguments as `T`. They passed the manifest schema already, so a failure here is the
    /// plugin's own type disagreeing with its schema: `PLUGIN_PROTOCOL {reason: args, message}`.
    pub fn args<T: DeserializeOwned>(&self) -> Result<T, PluginError> {
        serde_json::from_value(self.args.clone()).map_err(|e| {
            let message = format!("the arguments of {:?} do not decode: {e}", self.name);
            protocol("args", message.clone()).with("message", message)
        })
    }

    /// The answer to a command this plugin does not implement (its manifest names one its code
    /// lacks, a plugin bug the caller can see): `PLUGIN_PROTOCOL {reason: unknownCommand,
    /// command}`.
    pub fn unknown(&self) -> PluginError {
        protocol(
            "unknownCommand",
            format!("the plugin does not implement the command {:?}", self.name),
        )
        .with("command", self.name.clone())
    }
}

/// `JOB_CANCELLED`: what a command returns once [`Host::cancelled`] is set (host calls return it
/// by themselves after a cancel).
pub fn cancelled() -> PluginError {
    PluginError::new("JOB_CANCELLED", "the command was cancelled")
}

/// `PLUGIN_PROTOCOL {reason, …}`: a job or reply this SDK cannot use.
pub(crate) fn protocol(reason: &str, message: impl Into<String>) -> PluginError {
    PluginError::new(codes::PLUGIN_PROTOCOL, message).with("reason", reason)
}

/// A host call's `JobError` as a [`PluginError`]: the same `code` and `message`; `details` an
/// object (a non-object is kept under `details.value`) with a string `details.fix` lifted into
/// `fix`.
pub fn error_from_job(e: JobError) -> PluginError {
    let mut details = match e.details {
        Value::Object(m) => m,
        Value::Null => Map::new(),
        other => Map::from_iter([("value".to_owned(), other)]),
    };
    let fix = match details.remove("fix") {
        Some(Value::String(f)) => Some(f),
        Some(other) => {
            details.insert("fix".into(), other);
            None
        }
        None => None,
    };
    PluginError {
        code: e.code,
        message: e.message,
        details,
        fix,
    }
}

/// A command's [`PluginError`] as the job's `JobError` (`retry: never`: a command is never
/// retried, Decision 7), its `fix` as `details.fix`.
pub fn error_to_job(e: PluginError) -> JobError {
    let mut details = e.details;
    if let Some(fix) = e.fix {
        details.insert("fix".into(), Value::String(fix));
    }
    JobError::new(e.code, e.message).with_details(Value::Object(details))
}
