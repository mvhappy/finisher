//! The plugin protocol's types (spec §3.4 as 8B builds it, plan Decision 2): a plugin process
//! is a worker of 5C's `plugin` family and speaks the `fin-jobs` envelope and nothing else.
//! These are the typed payloads inside that envelope:
//! - [`PluginContext`] ([`context`]): the job's `start.extra` (host API, plugin, grants,
//!   handles, locale, limits), in place of spec §3.4's `initialize`;
//! - [`handles`]: the named handles files, model folders and runtimes are reached by
//!   (plugin protocol 1.0, arch D46): no host path crosses the protocol;
//! - [`CommandRun`] and [`CommandOut`] ([`command`]): the params and result of a
//!   `plugin.command` v1 job (spec §3.6's `command.run`);
//! - [`hook`]: the hook events, [`HookRequest`] and [`HookReply`] (7F), shared by command hooks
//!   and a `plugin.hook` v1 job's params ([`HookRun`], whose request is [`PluginHookRequest`]:
//!   no project folder, #439) and result;
//! - [`calls`]: the plugin → host calls (`call {id, method, params}` → `reply`) of host API 1.1,
//!   and [`calls_analysis`]: 8C's (`media.pcm`, `analysis.get|find`, `job.submit`);
//! - [`codec`]: the process codec backend's `codec.*` and `demux.*` requests and replies, which
//!   travel through two `fin-shm` rings in the job directory, never the envelope (8H Task 28);
//! - [`AnalyzeRun`] and [`AnalyzeResult`] ([`analyze`]): an `analyze` v1 job's params and
//!   result (8C; its params are the engine's, so they refuse unknown fields);
//! - [`FileRun`] and [`FileResult`] ([`file`]): a `plugin.file` v1 job's params and answer (8L:
//!   a file command's import, export or publish; the params refuse unknown fields, as analyze's);
//! - [`JobRights`] ([`rights`]): a plugin job's invoker ∩ grants (Decision 8);
//! - the client RPCs of commands ([`rpc`]): `plugin.commands`, `plugin.command.run`, and of file
//!   commands ([`file_rpc`]): `plugin.file.list`, `plugin.file.run`;
//! - [`UiRender`] and [`UiRenderOut`] ([`ui`]): a `plugin.ui` v1 job's params and result (8K
//!   Task 8: a surface's state document), and its client RPC, `plugin.ui.render`;
//! - [`PluginError`] ([`errors`]): the `{code, message, details, fix?}` a failed call, job or
//!   command answers.
//!
//! Host → plugin payloads ([`PluginContext`] and its parts, [`CommandRun`], the replies in
//! [`calls`]) ignore unknown fields, so a newer host can add one; plugin → host payloads (call
//! params, [`CommandOut`], `log`) refuse them.
//!
//! Every line of the envelope is at most [`MAX_MESSAGE_BYTES`] (5C's cap; **deviation from
//! spec §3.3**'s 16 MiB), so larger payloads are paged in [`PAGE_BYTES`] pages (Decision 5).

pub mod analyze;
pub mod calls;
pub mod calls_analysis;
pub mod codec;
pub mod command;
pub mod context;
pub mod errors;
pub mod file;
pub mod file_rpc;
pub mod handles;
pub mod hook;
pub mod rights;
pub mod rpc;
pub mod ui;
pub mod ui_act;
pub mod ui_calls;

pub use analyze::{
    ANALYZE_KIND, ANALYZE_KIND_VERSION, AnalyzeInput, AnalyzeResult, AnalyzeRun, ArtifactOut,
    ModelPath, output_name_ok,
};
pub use calls::HostMethod;
pub use codec::{
    CODEC_PROTOCOL, CodecCaps, CodecFrames, CodecKind, CodecOpen, CodecOutput, CodecPackets,
    CodecRequest, CodecSession, CodecStream, DemuxOpen, DemuxRead, DemuxStream, FrameFormat,
    FrameInfo, PacketInfo, ReplyHeader, RequestHeader, TimeBase,
};
pub use command::{CommandOut, CommandRun};
pub use context::{CallLimits, PluginContext, PluginRefFull, RuntimeInfo};
pub use errors::PluginError;
pub use file::{
    FILE_KIND, FILE_KIND_VERSION, FileExported, FileInput, FileOutput, FilePlaced, FilePlacedAt,
    FileReceipt, FileResult, FileRun, FileSnapshot, FileTx, MAX_EXPORT_BYTES, MAX_EXPORT_FILES,
    MAX_FILE_INPUT_BYTES, MAX_FILE_NAME_BYTES, MAX_RECEIPT_TEXT_BYTES, file_name_ok,
    receipt_url_ok,
};
pub use file_rpc::{
    PluginFileImported, PluginFileInfo, PluginFileList, PluginFileRunRequest, PluginFileRunResult,
};
pub use handles::{FileRef, Handle, HandleAccess, HandleInfo, HandleKind};
pub use hook::{
    DEFAULT_HOOK_TIMEOUT_S, HOOK_KIND, HOOK_KIND_VERSION, HookClass, HookEvent, HookHarness,
    HookMode, HookOnTimeout, HookOut, HookProject, HookReply, HookRequest, HookRun, HookSession,
    MAX_BLOCK_REASON_BYTES, MAX_CONTEXT_TEXT_BYTES, MAX_HOOK_TIMEOUT_S, PluginHookProject,
    PluginHookRequest, ReplyTooLarge,
};
pub use rights::{JobRights, PluginScope, Reach, ReachAll, RightsBranch, RightsPrincipal};
pub use rpc::{
    CommandDeprecated, CommandOutcome, PluginCommandInfo, PluginCommandList,
    PluginCommandRunRequest, PluginCommandRunResult, SeenGeneration, SpilledData,
};
pub use ui::{
    PluginUiRenderRequest, PluginUiRenderResult, UI_KIND, UI_KIND_VERSION, UI_RENDER_GAP_MS,
    UI_RENDER_TIMEOUT_S, UiRender, UiRenderOut, render_context,
};
pub use ui_act::{
    ACTION_RENDERS_KEPT, CONFIRM_TOKEN_TTL_MS, ClientContext, ClientSelected, ClientSelectedKind,
    ClientVisible, MAX_ACTIONS_PER_RENDER, PluginUiActRequest, PluginUiActions,
    PluginUiActionsRequest, PluginUiCard, PluginUiCardRequest, PluginUiConfirmRequest,
    PluginUiEditList, PluginUiEditListRequest, PluginUiEditSetRequest, UiActionRef,
    UiConfirmInstance, UiConfirmRef, UiEditRecord,
};
pub use ui_calls::{
    PluginUiRevealRequest, PluginUiStreamItem, PluginUiSubscribeRequest, RevealArg, RevealArgs,
    RevealMode, UiNotify, UiOrigin, UiReveal, UiStateSet,
};

/// The job kind of a command run (Decision 7).
pub const COMMAND_KIND: &str = "plugin.command";
/// The version of [`COMMAND_KIND`]'s params and result.
pub const COMMAND_KIND_VERSION: u32 = 1;
/// A command's timeout when its manifest names none, in seconds (spec §3.3).
pub const DEFAULT_COMMAND_TIMEOUT_S: u16 = 10;
/// The longest timeout a manifest may name for a command, in seconds.
pub const MAX_COMMAND_TIMEOUT_S: u16 = 60;
/// The largest envelope line, in bytes (5C's cap).
pub const MAX_MESSAGE_BYTES: u32 = 1 << 20;
/// The largest page of a paged reply (`project.snapshot`, `net.read`; `project.view` is one reply,
/// not paged), in
/// bytes before base64: 756 KiB (774,144 bytes), whose 1,032,192 base64 characters leave room
/// for the reply's JSON in a [`MAX_MESSAGE_BYTES`] line. It is the SDKs' ceiling: a plugin asks
/// for at most the context's `pageBytes`, which finisherd sends as 768,000.
pub const PAGE_BYTES: u32 = 756 * 1024;
