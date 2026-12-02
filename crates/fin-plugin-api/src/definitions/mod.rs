//! Agent definitions as data (8J Task 7; plugins-first-class spec §3.2 "Where the schemas live"):
//! the role and saved-prompt schemas, their validation and their content hash, here so that the
//! server (through `fin-node`), install validation of a pack and `@finisher/core-types` (the
//! JSON Schema export) share one definition.
//!
//! A skill (a `fin guide` topic, 8J Task 8) is a Markdown file with a front matter: [`parse_skill`].
//!
//! A definition is parsed from its file's text: [`parse_role`] and [`parse_saved_prompt`] answer
//! the typed definition and its SHA-256 (RFC 8785, [`crate::canonical_sha256`]), or the first
//! [`Problem`]: the field (`rules[0].id`, `""` for the file) and a stable reason (`reservedId`,
//! `unknownSlot`, ...) with words for people. What needs more than the one file stays with the
//! reader: a role file's name matching its `name`, `spawn.roles` naming roles that exist, a saved
//! prompt's `role` existing and its `mode` within that role's ceiling.
//!
//! The scopes no agent session may hold (a role cannot `allow` one) and the agent's text limit
//! are the contracts' (`@finisher/contracts`), mirrored into [`host_gen`] by
//! `scripts/registries/role-scopes.mjs`: one source, so a pack's role is refused at install for
//! what the server would refuse.

mod check;
mod host_gen;
mod role;
mod rule;
mod saved_prompt;
mod skill;

use serde::Serialize;

/// The session mode a role's ceiling and a saved prompt's `mode` name (so a crate that reads
/// definitions needs no `fin-core` of its own).
pub use fin_core::events::payloads::AgentMode;
pub use host_gen::{AGENT_TEXT_MAX, NEVER_SESSION_SCOPES};
pub use role::{
    ROLE_TOOLS, RoleBudget, RoleDefinition, RoleModels, RolePrompt, RoleSpawn, RoleTools,
    parse_role,
};
pub use rule::{DEFAULT_RULE_PREFIX, PluginHold, RoleRule, RuleEffect, RuleWhere};
pub use saved_prompt::{
    PROMPT_PARAMS_MAX, PROMPT_STRING_MAX, PROMPT_TEMPLATE_MAX, PROMPT_VALUES_MAX, PromptBudget,
    PromptDefault, SavedPrompt, SavedPromptParam, SavedPromptParamType, parse_saved_prompt,
};
pub use skill::{SKILL_MAX_TOKENS, SKILL_SUMMARY_MAX, Skill, parse_skill, skill_tokens};

/// Why a definition file is refused: the first problem found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Problem {
    /// The field's path, `a.b[0].c`; `""` for the file as a whole.
    pub field: String,
    /// A stable reason: `notJson`, `duplicateKey`, `type`, `missing`, `unknownField`, `empty`,
    /// `tooShort`, `tooLong`, `pattern`, `notInt`, `range`, `notOneOf`, `duplicate`, and the
    /// definitions' own (`aboveCeiling`, `unknownTool`, `reservedId`, `neverSessionScope`,
    /// `notSupported`, `prototypeName`, `notForType`, `minAboveMax`, `badDefault`,
    /// `unknownSlot`, `strayBraces`, `expandsTooLong`).
    pub reason: String,
    /// The problem in words.
    pub message: String,
}

/// A definition and its content hash.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Parsed<T> {
    pub definition: T,
    /// The SHA-256 (hex) of the file's RFC 8785 canonical JSON.
    pub sha256: String,
}

/// The file's value and hash, or `notJson` / `duplicateKey` for the file.
fn read(json: &str) -> Result<(serde_json::Value, String), Problem> {
    let sha256 = crate::canonical_sha256(json).map_err(|e| Problem {
        field: String::new(),
        reason: match e {
            crate::CanonicalError::NotJson(_) => "notJson",
            crate::CanonicalError::DuplicateKey(_) => "duplicateKey",
        }
        .into(),
        message: e.to_string(),
    })?;
    let v = serde_json::from_str(json).map_err(|e| Problem {
        field: String::new(),
        reason: "notJson".into(),
        message: format!("not JSON: {e}"),
    })?;
    Ok((v, sha256))
}

/// The checked value as its typed definition (the checks admit only what the type reads).
fn typed<T: serde::de::DeserializeOwned>(v: serde_json::Value) -> Result<T, Problem> {
    serde_json::from_value(v).map_err(|e| Problem {
        field: String::new(),
        reason: "type".into(),
        message: e.to_string(),
    })
}
