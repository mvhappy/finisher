//! Hooks (sub-project 7 spec §9; 7F plan Decisions 1 and 2): the events, the request a hook
//! reads and the reply it gives. One source for command hooks (stdin and stdout of a hook
//! process) and plugin handlers (a `plugin.hook` v1 job's params and result). A command hook
//! reads [`HookRequest`], whose project carries its folder; a plugin handler reads
//! [`PluginHookRequest`], the same request without it (no absolute host path reaches a plugin:
//! plugins spec D46, owner decision 2026-11-23, #439), mapped by its `From`.
//!
//! A reply is `allow`, `block {reason}` or `context {text}`: there is no `modify` (spec §9.1,
//! §1.6: cut from v1), so a `modify` reply does not decode and counts as a failed hook. The
//! request is host → hook and decodes leniently; the reply is hook → host and refuses unknown
//! fields.

use fin_core::events::payloads::{AgentMode, Harness};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The version of [`HookRequest`] this host sends (`v`).
pub const HOOK_PROTOCOL_VERSION: u32 = 1;

/// The job kind of a plugin hook handler's run (7F Decision 20): params [`HookRun`], result
/// [`HookOut`].
pub const HOOK_KIND: &str = "plugin.hook";
/// The version of [`HOOK_KIND`]'s params and result.
pub const HOOK_KIND_VERSION: u32 = 1;
/// A plugin hook's timeout when its manifest names none, in seconds.
pub const DEFAULT_HOOK_TIMEOUT_S: u16 = 10;
/// The longest timeout a manifest may name for a plugin hook, in seconds.
pub const MAX_HOOK_TIMEOUT_S: u16 = 60;

/// An event a hook can subscribe to (arch §10 without `PreOp`/`PostOp`, spec §9.1).
/// `PreRender` and `PostRender` are accepted and inert until a render job kind exists.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
pub enum HookEvent {
    SessionStart,
    SessionEnd,
    UserPrompt,
    PreCommand,
    PostCommand,
    BranchReady,
    PreMerge,
    PostMerge,
    PreRender,
    PostRender,
    JobDone,
    Approval,
    Notification,
}

/// How an event's hooks run and what their `block` does (Decision 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookClass {
    /// Awaited before the action; a `block` refuses it.
    BlockingBefore,
    /// `PostCommand`: after the command landed; a `block` stops the later handlers and is
    /// reported, but cannot undo the command.
    BlockingAfter,
    /// `SessionStart`: awaited for its context; a `block` is ignored with a notice.
    Awaited,
    /// Detached; a `block` is ignored with a notice.
    Observe,
}

impl HookEvent {
    /// Every event, in spec §9.1's order.
    pub const ALL: [HookEvent; 13] = [
        HookEvent::SessionStart,
        HookEvent::SessionEnd,
        HookEvent::UserPrompt,
        HookEvent::PreCommand,
        HookEvent::PostCommand,
        HookEvent::BranchReady,
        HookEvent::PreMerge,
        HookEvent::PostMerge,
        HookEvent::PreRender,
        HookEvent::PostRender,
        HookEvent::JobDone,
        HookEvent::Approval,
        HookEvent::Notification,
    ];

    /// The event's name, as manifests, permissions and the wire spell it.
    pub fn name(self) -> &'static str {
        match self {
            HookEvent::SessionStart => "SessionStart",
            HookEvent::SessionEnd => "SessionEnd",
            HookEvent::UserPrompt => "UserPrompt",
            HookEvent::PreCommand => "PreCommand",
            HookEvent::PostCommand => "PostCommand",
            HookEvent::BranchReady => "BranchReady",
            HookEvent::PreMerge => "PreMerge",
            HookEvent::PostMerge => "PostMerge",
            HookEvent::PreRender => "PreRender",
            HookEvent::PostRender => "PostRender",
            HookEvent::JobDone => "JobDone",
            HookEvent::Approval => "Approval",
            HookEvent::Notification => "Notification",
        }
    }

    /// The event named `name`, exactly.
    pub fn from_name(name: &str) -> Option<HookEvent> {
        HookEvent::ALL.into_iter().find(|e| e.name() == name)
    }

    pub fn class(self) -> HookClass {
        match self {
            HookEvent::UserPrompt
            | HookEvent::PreCommand
            | HookEvent::PreMerge
            | HookEvent::BranchReady
            | HookEvent::PreRender => HookClass::BlockingBefore,
            HookEvent::PostCommand => HookClass::BlockingAfter,
            HookEvent::SessionStart => HookClass::Awaited,
            HookEvent::SessionEnd
            | HookEvent::PostMerge
            | HookEvent::PostRender
            | HookEvent::JobDone
            | HookEvent::Approval
            | HookEvent::Notification => HookClass::Observe,
        }
    }

    /// Whether a command hook's timeout or other failure blocks when it names no `onTimeout`
    /// (Decision 3): `PreMerge`, and `PreRender` (owner, 2026-11-15; 6E owner question 10).
    pub fn default_on_timeout_blocks(self) -> bool {
        matches!(self, HookEvent::PreMerge | HookEvent::PreRender)
    }

    /// Whether a plugin handler's failure blocks when its manifest names no `onTimeout` (owner,
    /// 2026-11-15): on every [`HookClass::BlockingBefore`] event, so an agent cannot crash a
    /// plugin's guard to get its call through.
    pub fn plugin_default_on_timeout_blocks(self) -> bool {
        self.class() == HookClass::BlockingBefore
    }

    /// Whether a plugin handler's failure blocks whatever its manifest says: `PreMerge` and
    /// `PreRender` (plugins-first-class §4.6; `PLUGIN_ALWAYS_CLOSED` in `hooks/plugin-closed.ts`),
    /// where `onTimeout: allow` is not honoured.
    pub fn plugin_always_closed(self) -> bool {
        matches!(self, HookEvent::PreMerge | HookEvent::PreRender)
    }
}

/// What a hook's timeout or other failure answers (Decision 3; `HookSpec.onTimeout` in
/// `@finisher/contracts` for a command hook, `HookContribution.onTimeout` for a
/// plugin handler).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum HookOnTimeout {
    /// The action goes on; the failure is a notice.
    Allow,
    /// The failure blocks as a `block` reply would.
    Block,
}

/// A hook's answer (Decision 2): one JSON object on stdout, or a `plugin.hook` job's result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "reply", rename_all = "camelCase", deny_unknown_fields)]
pub enum HookReply {
    /// A struct variant, not a unit one: serde's internally tagged unit variants ignore unknown
    /// fields, and a reply refuses them.
    Allow {},
    Block {
        reason: String,
    },
    Context {
        text: String,
    },
}

/// The most bytes (UTF-8) of a `block` reason, after control characters are stripped
/// (Decision 2; `HOOK_LIMITS.reasonBytes` in `@finisher/contracts`).
pub const MAX_BLOCK_REASON_BYTES: usize = 1024;
/// The most bytes (UTF-8) of a `context` text, after control characters are stripped
/// (Decision 2; `HOOK_LIMITS.textBytes`).
pub const MAX_CONTEXT_TEXT_BYTES: usize = 16 * 1024;

/// A reply whose `reason` or `text` passes Decision 2's limit: a failed hook, not truncated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplyTooLarge {
    /// `reason` or `text`.
    pub field: &'static str,
    /// Its bytes after stripping.
    pub bytes: usize,
    pub max: usize,
}

/// `s` without control characters (C0 but `\n` and `\t`, DEL, C1), as the host strips a reply.
pub fn strip_control(s: &str) -> String {
    s.chars()
        .filter(|&c| !c.is_control() || c == '\n' || c == '\t')
        .collect()
}

impl HookReply {
    /// The reply as the host keeps it (Decision 2): control characters stripped from `reason`
    /// and `text`, then at most [`MAX_BLOCK_REASON_BYTES`] and [`MAX_CONTEXT_TEXT_BYTES`].
    pub fn checked(self) -> Result<HookReply, ReplyTooLarge> {
        let fit = |field, s: &str, max| {
            let s = strip_control(s);
            match s.len() {
                bytes if bytes > max => Err(ReplyTooLarge { field, bytes, max }),
                _ => Ok(s),
            }
        };
        Ok(match self {
            HookReply::Allow {} => HookReply::Allow {},
            HookReply::Block { reason } => HookReply::Block {
                reason: fit("reason", &reason, MAX_BLOCK_REASON_BYTES)?,
            },
            HookReply::Context { text } => HookReply::Context {
                text: fit("text", &text, MAX_CONTEXT_TEXT_BYTES)?,
            },
        })
    }
}

/// What a `plugin.hook` v1 job returns.
pub type HookOut = HookReply;

/// The session's harness as the hook protocol carries it: one this build knows, or a newer
/// host's kept as sent (review of audit PLUG-1: a new harness must not fail an older plugin's
/// decode, which would fail its blocking hooks closed). fin-core's [`Harness`] stays closed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum HookHarness {
    Known(Harness),
    Other(String),
}

/// The session's mode as the hook protocol carries it: as [`HookHarness`], for [`AgentMode`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum HookMode {
    Known(AgentMode),
    Other(String),
}

impl From<Harness> for HookHarness {
    fn from(h: Harness) -> Self {
        HookHarness::Known(h)
    }
}

impl From<AgentMode> for HookMode {
    fn from(m: AgentMode) -> Self {
        HookMode::Known(m)
    }
}

/// The session an event belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HookSession {
    pub id: String,
    /// The session's role name.
    pub role: String,
    pub mode: HookMode,
    pub harness: HookHarness,
    /// The branch the session's root works on, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_branch: Option<String>,
}

/// The project an event belongs to, as a command hook reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HookProject {
    pub id: String,
    /// The project folder (read-only to the hook). The host always sends it to a command hook
    /// (one whose project is not open on the server does not run); never to a plugin
    /// ([`PluginHookProject`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
}

/// The project an event belongs to, as a plugin handler reads it: its id, never its folder
/// (#439). An older host's `dir` is ignored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PluginHookProject {
    pub id: String,
}

/// What a command hook reads: one JSON line on stdin, then EOF (Decision 9).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HookRequest {
    pub event: HookEvent,
    /// [`HOOK_PROTOCOL_VERSION`].
    pub v: u32,
    /// Absent for events outside a session (`JobDone` of a job, a person's merge, `UserPrompt`
    /// before `agent.session.start` opens the session).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<HookSession>,
    /// Absent for a server-scoped event (a call or a job that names no project): only the
    /// managed, user and plugin layers run for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<HookProject>,
    /// The event's payload (over 1 MiB: `{payloadOmitted: true, bytes}`).
    pub payload: Value,
}

impl HookRequest {
    /// A request of this host's protocol version.
    pub fn new(
        event: HookEvent,
        session: Option<HookSession>,
        project: Option<HookProject>,
        payload: Value,
    ) -> Self {
        HookRequest {
            event,
            v: HOOK_PROTOCOL_VERSION,
            session,
            project,
            payload,
        }
    }
}

/// What a plugin handler reads (a [`HookRun`]'s request): [`HookRequest`] whose project is a
/// [`PluginHookProject`], without the folder (#439).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PluginHookRequest {
    pub event: HookEvent,
    /// [`HOOK_PROTOCOL_VERSION`].
    pub v: u32,
    /// As [`HookRequest::session`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<HookSession>,
    /// As [`HookRequest::project`], without its folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<PluginHookProject>,
    /// The event's payload (over the job envelope's limit: `{payloadOmitted: true, bytes}`).
    pub payload: Value,
}

/// The one mapping from a command hook's request to a plugin's: `project.dir` dropped, nothing
/// else changed.
impl From<HookRequest> for PluginHookRequest {
    fn from(r: HookRequest) -> Self {
        PluginHookRequest {
            event: r.event,
            v: r.v,
            session: r.session,
            project: r.project.map(|p| PluginHookProject { id: p.id }),
            payload: r.payload,
        }
    }
}

/// A `plugin.hook` v1 job's params: the manifest handler to call with the request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HookRun {
    pub handler: String,
    pub request: PluginHookRequest,
}
