//! The Rust SDK for Finisher code plugins (sub-project 8 spec §3, §7.1; plan 8B Task 12).
//!
//! A plugin process is a worker of 5C's `plugin` family: it speaks the `fin-jobs` envelope on
//! stdin and stdout and nothing else (plan 8B Decision 2). This crate implements the plugin side
//! of that envelope over `fin_jobs::worker` (Decision 21): `hello` with `v` 1, the SDK's
//! [`MINOR`] and no `envelope` hash; the job loop; `ready` after each job when started with a
//! trailing `--warm` (a cold process exits 0 after its job); `alive`; cancel; and a host message
//! of an unknown type (a newer host) dropped, never fatal. A job is a `plugin.command` v1 run
//! (params a [`CommandRun`](fin_plugin_api::protocol::CommandRun), result a [`CommandOut`]) or,
//! for a plugin with [`Plugin::HOOKS`], a `plugin.hook` v1 run (params a
//! [`HookRun`](fin_plugin_api::protocol::HookRun), result a [`HookReply`]; 7F Decision 20) or,
//! for a plugin with [`Plugin::ANALYZERS`], a cold `plugin.analyze` v1 run (params an
//! [`AnalyzeRun`], result an [`AnalyzeResult`]; 8C Task 26, [`analyzer`]) or, for a plugin with
//! [`Plugin::FILE_COMMANDS`], a cold `plugin.file` v1 run (params a [`FileRun`], result a
//! [`FileResult`]; 8L Task 3, [`file_command`]) or, for a plugin with [`Plugin::SURFACES`], a
//! warm `plugin.ui` v1 render (params a [`UiRender`](fin_plugin_api::protocol::UiRender), result
//! a [`UiRenderOut`](fin_plugin_api::protocol::UiRenderOut); 8K Task 8, [`surface`]); its
//! `start.extra` is the [`PluginContext`].
//!
//! Typed host calls (`project.snapshot` with its pages joined, `project.view`, `net.fetch` with
//! its body read through `net.read`, `log`) are [`Host`]'s methods. Plugins propose
//! transactions of fin-core ops; the host validates and commits them under the invoker.
//!
//! **Files** are named by handle and a relative path, never by a host path (plugin protocol
//! 1.0, arch D46): [`Host::open`], [`Host::list`] and [`Host::remove`] under the handles the
//! job's [`PluginContext::handles`] lists, their roots read from the spawn environment once
//! ([`roots`]); a cold job's own files are [`Host::input`] and [`Host::output`] (feature
//! `files`).
//!
//! **Codec backends** (feature `files`): [`codec`] runs a [`codec::CodecBackend`] as the job's
//! codec helper, serving the media worker's `codec.*` and `demux.*` requests through `fin-shm`
//! rings (pl §10.1, plan 8H Task 28).
//!
//! ```no_run
//! use fin_plugin_sdk::prelude::*;
//!
//! #[derive(Default)]
//! struct Tools;
//!
//! impl Plugin for Tools {
//!     fn command(&mut self, host: &Host, call: CommandCall) -> Result<CommandOut, PluginError> {
//!         match call.name.as_str() {
//!             "count-timelines" => {
//!                 let project = host.snapshot()?.into_project()?;
//!                 Ok(CommandOut::Data { value: json!(project.timelines.len()) })
//!             }
//!             _ => Err(call.unknown()),
//!         }
//!     }
//! }
//!
//! fin_plugin_sdk::main!(Tools);
//! ```
//!
//! **Errors.** A failed host call arrives as a `fin-jobs` `JobError` and is handed to the
//! command as a [`PluginError`] with the same `code`, `message` and `details`; a command's
//! `PluginError` goes back as the job's error the same way. The envelope's error has no `fix`,
//! so a `fix` travels as `details.fix` (a string) and is lifted back out on the other side
//! ([`command::error_from_job`], [`command::error_to_job`]).

pub mod analyzer;
#[cfg(feature = "files")]
pub mod codec;
pub mod command;
mod durable;
pub mod file_command;
#[cfg(feature = "files")]
pub mod files;
pub mod hook;
pub mod host;
mod macros;
pub mod model;
#[cfg(feature = "onnx")]
pub mod onnx;
pub mod onnx_telemetry;
mod open_at;
pub mod prelude;
pub mod roots;
pub mod runtime;
pub mod snapshot;
pub mod surface;

pub use analyzer::{AnalyzerCall, ProgressSink};
pub use command::{CommandCall, Plugin};
pub use file_command::FileCall;
pub use fin_jobs::ProgressUnit;
/// A hook handler's request: the plugin protocol's [`PluginHookRequest`], which names the project
/// by id only (no absolute host path reaches a plugin, #439). The command hooks' request, with
/// the project's folder, is `fin_plugin_api::protocol::HookRequest`.
///
/// [`PluginHookRequest`]: fin_plugin_api::protocol::PluginHookRequest
pub use fin_plugin_api::protocol::PluginHookRequest as HookRequest;
pub use fin_plugin_api::protocol::calls::{Header, HttpMethod, HttpRequest, LogLevel as Level};
pub use fin_plugin_api::protocol::errors::codes;
pub use fin_plugin_api::protocol::{
    AnalyzeResult, AnalyzeRun, ArtifactOut, CommandOut, FileInput, FileOutput, FileReceipt,
    FileResult, FileRun, FileTx, HookEvent, HookReply, PluginContext, PluginError,
};
pub use hook::HookCall;
pub use host::{Host, HttpResponse, http_get};
pub use roots::{DirEntry, EntryKind, FileMode, HandleFile};
pub use snapshot::{SetAside, Snapshot};
pub use surface::SurfaceCall;

/// The `fin-core` types a plugin builds ops and reads snapshots with are [`model`]'s, named one
/// by one (arch D45); these crates are re-exported whole.
pub use fin_plugin_api;
pub use serde_json;

/// The plugin protocol minor this SDK speaks (arch D46), sent in `hello.plugin.protocol` as
/// `1.<minor>` ([`fin_jobs::plugin_wire::PLUGIN_PROTOCOL`]). It is the plugin protocol's own,
/// never the envelope's (`fin_jobs::MINOR`): an envelope bump leaves a rebuilt plugin at 1.0,
/// and `hello.v`/`minor` are the frozen `PLUGIN_WIRE_V`/`PLUGIN_WIRE_MINOR`.
pub const PROTOCOL_MINOR: u32 = fin_jobs::plugin_wire::PLUGIN_PROTOCOL_MINOR;
