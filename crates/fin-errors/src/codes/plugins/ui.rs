//! The details of the UI contributions' codes (first-class spec §5, §9; plan 8K): what
//! `fin-plugin-api`'s validation of `contributes.ui` and the server's `plugin.ui.*` raise. The
//! validator's codes carry the relay keys of `plugins/manifest.rs` (`plugin`, `dir`, `problems`,
//! `errors`), each optional.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::ManifestProblem;
use crate::Details;

/// `UI_SPACE_UNKNOWN` (fc §5.12; 8K Task 3): a handle, tool or overlay names a coordinate space
/// outside the closed table (`canvas item source time itemTime track`), at JSON pointer `path`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct UiSpaceUnknown {
    pub space: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problems: Option<Vec<ManifestProblem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub errors: Option<Vec<ManifestProblem>>,
}

impl Details for UiSpaceUnknown {
    const CODE: &'static str = "UI_SPACE_UNKNOWN";
}

/// `UI_TOOL_GESTURE_UNSUPPORTED` (fc §5.12; 8K Task 3): a client that does not draw a tool's
/// gesture skips the tool and says so in `plugin.ui.contributions` (`fin-plugin-api`
/// `manifest::ui::tools::unsupported`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct UiToolGestureUnsupported {
    /// The tool's id.
    pub tool: String,
    /// The gesture (`point drag rect path range pick`).
    pub gesture: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
}

impl Details for UiToolGestureUnsupported {
    const CODE: &'static str = "UI_TOOL_GESTURE_UNSUPPORTED";
}

/// `UI_AGENT_PARITY` (fc §5.1 U7; 8K Task 6, Decision 4): a surface, tool, menu entry, card,
/// panel or keybinding (`surface`: its id, or its pointer under `contributes.ui` when it has
/// none) reaches `command`, which writes and which an agent cannot call; `path` is the JSON
/// pointer of the command's name. Refused at validation, for every source.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct UiAgentParity {
    pub surface: String,
    pub command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problems: Option<Vec<ManifestProblem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub errors: Option<Vec<ManifestProblem>>,
}

impl Details for UiAgentParity {
    const CODE: &'static str = "UI_AGENT_PARITY";
}

/// `UI_LABEL_MISSING` (fc §5.16; 8K Task 6): a button, tool, handle or rail item without a
/// `label` message key, at JSON pointer `path`; `surface` is the control's id, or the pane's or
/// card's that holds the button. Refused at validation (the accessibility lint).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct UiLabelMissing {
    pub surface: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problems: Option<Vec<ManifestProblem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub errors: Option<Vec<ManifestProblem>>,
}

impl Details for UiLabelMissing {
    const CODE: &'static str = "UI_LABEL_MISSING";
}

/// `UI_STATE_INVALID` (fc §5.4; 8K Task 8): the state document a `plugin.ui` render answered is
/// outside its surface's declared `state` schema, or over 64 KiB serialised (one problem, `path`
/// empty, `reason: size`). Nothing is cached or shown. The render's answer (people only) carries
/// every problem; the failed job's error, which any `jobs.read` caller sees, keeps each problem's
/// `reason` alone, its `path` and `message` empty (they name the document's keys and values).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct UiStateInvalid {
    /// The plugin's id.
    pub plugin: String,
    /// The surface's id.
    pub surface: String,
    pub problems: Vec<UiStateProblem>,
}

/// One way a state document (or a surface write's input, `UI_INPUT_INVALID`) misses its schema:
/// where (an RFC 6901 pointer into the document, or the command's arguments), why (the schema
/// subset's reason) and a message; never the value itself.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct UiStateProblem {
    pub path: String,
    pub reason: String,
    pub message: String,
}

impl Details for UiStateInvalid {
    const CODE: &'static str = "UI_STATE_INVALID";
}

/// `UI_SURFACE_UNKNOWN` (fc §5.4; 8K Task 8, the first to raise it): a request names a surface
/// the plugin's installed version does not declare (a status item or pane, by `id`; for
/// `ui.notify` a toast). `reason: notRevealable` (8K Task 9, fc §5.15): a reveal, or the open of
/// one, names a surface that does not declare `revealable: true` (any more).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct UiSurfaceUnknown {
    /// The plugin's id.
    pub plugin: String,
    pub surface: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<UiSurfaceReason>,
}

/// Why a surface that exists is refused (`UI_SURFACE_UNKNOWN`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum UiSurfaceReason {
    NotRevealable,
}

impl Details for UiSurfaceUnknown {
    const CODE: &'static str = "UI_SURFACE_UNKNOWN";
}

/// `UI_RATE_LIMITED` (fc §6.4, §9; 8K Task 9): a plugin's `ui.state.set` passed 4 a second for one
/// surface, or its `ui.notify` and `ui.reveal` passed their shared budget (1 per 10 s, 6 a minute).
/// The call is dropped and counted; `retryAfterMs` says when one would be taken. Also a surface
/// write (`plugin.ui.act`, 8K Task 10) on a connection whose 32 confirmation tokens are all
/// confirmed and still answering: nothing is reserved until one ends.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct UiRateLimited {
    /// The plugin's id.
    pub plugin: String,
    /// The host call (`ui.state.set`, `ui.notify`, `ui.reveal`) or RPC (`plugin.ui.reveal`, `plugin.ui.act`).
    pub method: String,
    pub retry_after_ms: u64,
}

impl Details for UiRateLimited {
    const CODE: &'static str = "UI_RATE_LIMITED";
}

/// `UI_CONFIRMATION_REQUIRED` (fc §5.4; 8K Task 10): a write a surface started (`plugin.ui.act`)
/// that the host confirms with the person: a `writes: true` command from a surface of a plugin
/// without the project's surfaces-edit record, or of an agent's origin (a reveal it raised, a
/// card on a result its call produced) whatever the record says. The client draws the
/// confirmation from these fields (the command's own `title` message key and the resolved
/// `args`, never the button's label) and, on the person's yes, sends `plugin.ui.confirm` with
/// `token` on the same connection; nothing ran.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct UiConfirmationRequired {
    /// The plugin that owns the command.
    pub plugin: String,
    /// The command's name in its manifest.
    pub command: String,
    /// The command's `title`, a message key of the plugin's catalogue.
    pub title: String,
    /// The arguments the write would run with, resolved from the reference's record and the inputs.
    pub args: serde_json::Value,
    /// One-use, 60 s.
    pub token: String,
    /// Who the write comes from, by the server's record.
    pub origin: UiActionOrigin,
    /// Where it was started, for display only: `<kind>:<id, pointer or job>` (`pane:takes`,
    /// `statusItem:level`, `menus:/menus/0`, `card:<job id>`, `panel:<command>`).
    pub via: String,
}

/// Who a surface write comes from: a person, or an agent (a reveal it raised, a card on its result).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum UiActionOrigin {
    Person,
    Agent,
}

impl Details for UiConfirmationRequired {
    const CODE: &'static str = "UI_CONFIRMATION_REQUIRED";
}

/// `UI_CONFIRMATION_INVALID` (fc §5.4; 8K Task 10): a `plugin.ui.confirm` whose token is unknown,
/// past its 60 s, or bound to another action reference, instance, connection or principal.
/// Nothing ran; act again for a new token.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct UiConfirmationInvalid {
    pub reason: UiConfirmationReason,
}

/// Why a token is refused.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum UiConfirmationReason {
    Expired,
    Unknown,
    Mismatch,
}

impl Details for UiConfirmationInvalid {
    const CODE: &'static str = "UI_CONFIRMATION_INVALID";
}

/// `UI_ACTION_REF_INVALID` (fc §5.4, §5.14; 8K Task 10): a surface write with no action
/// reference (`missing`), one the server never minted or no longer knows (`unknown`), one ended
/// (a fifth render since, the surface withdrawn, the plugin disabled, updated or its grants
/// changed, the connection closed, or minted on a history generation the branch has left, also
/// when the store answers `HISTORY_REWOUND`: `ended`), or one minted for another connection, or
/// for a panel a command or target its instance holds none for (`mismatch`, `field`). Nothing
/// ran; re-render the surface.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct UiActionRefInvalid {
    pub reason: UiActionRefReason,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<UiActionRefField>,
}

/// Why a reference is refused.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum UiActionRefReason {
    Missing,
    Unknown,
    Ended,
    Mismatch,
}

/// What a `mismatch` is about.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum UiActionRefField {
    Connection,
    Command,
    Target,
}

impl Details for UiActionRefInvalid {
    const CODE: &'static str = "UI_ACTION_REF_INVALID";
}

/// `UI_INPUT_INVALID` (fc §5.4; 8K Task 10): a surface write's gesture input `name` that its
/// action does not declare, or whose value is outside the declared schema (`problems`, as the
/// argument schema subset reports them, pointers into the command's arguments), or an id that
/// does not resolve on the reference's branch. Nothing ran.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct UiInputInvalid {
    pub name: String,
    pub problems: Vec<UiStateProblem>,
}

impl Details for UiInputInvalid {
    const CODE: &'static str = "UI_INPUT_INVALID";
}
