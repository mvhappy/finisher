//! Role schema v1 (agent spec §6.2; plan 7B Decision 14; 8J Task 5's `critic`):
//!
//! ```text
//! {name, title, prompt: {text, skills: [topic…]}, modeCeiling, defaultMode,
//!  models: {builtin?, claudeCode?, codex?, local?}, rules: [{id, effect, command, where?}…],
//!  tools: {allow: [tool…]}, budget, spawn?: {roles: [name…], maxChildren?}, critic?: true}
//! ```
//!
//! A `spawn.roles` entry is a local name (the role's own pack) or another pack's qualified id
//! (8J Task 9, [`role_ref`]); whether it names a role is checked when a child is started.
//!
//! A role narrows, never widens: `defaultMode` sits at or below `modeCeiling`; `tools.allow`
//! names tools of [`ROLE_TOOLS`] only; a rule may not take a `default.` id, `allow` a scope no
//! session may hold, or name `where.costOver` (#185); the budget's limits are at least 1.

use fin_core::events::payloads::AgentMode;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::check::{
    Check, MODES, SLUG_PATTERN, array, budget, fail, index, int, is_slug, join, mode_rank, object,
    one_of, slug, string,
};
use super::rule::check_rule;
use super::{AGENT_TEXT_MAX, Parsed, Problem, RoleRule, read, typed};
use crate::manifest::PluginId;

/// The tool names a role may allow: the built-in agent's, and the Claude Code vocabulary its
/// adapter builds `--tools` from (a tool a newer CLI adds stays off).
pub const ROLE_TOOLS: &[&str] = &[
    "fin",
    "workspace_read",
    "workspace_write",
    "workspace_list",
    "Read",
    "Edit",
    "Write",
    "Grep",
    "Glob",
    "Bash",
    "WebFetch",
    "WebSearch",
];

/// The most rules, skills and spawnable roles a role names.
const ROLE_LIST_MAX: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RolePrompt {
    #[schemars(length(min = 1))]
    pub text: String,
    /// `fin guide` topics.
    pub skills: Vec<String>,
}

/// The model a session of the role uses when the starter names none, per harness (and preset).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RoleModels {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 200))]
    pub builtin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 200))]
    pub claude_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 200))]
    pub codex: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 200))]
    pub local: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RoleTools {
    /// Names of [`ROLE_TOOLS`], at least one (checked).
    pub allow: Vec<String>,
}

/// The role's budget: lower than the server's defaults, never higher.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RoleBudget {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1))]
    pub tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1))]
    pub money_micros: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1))]
    pub wall_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1))]
    pub model_calls_per_run: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1))]
    pub tool_calls_per_run: Option<u64>,
}

/// The roles a session of this one may start as children.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RoleSpawn {
    pub roles: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 8))]
    pub max_children: Option<u8>,
}

/// A role definition as its file writes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RoleDefinition {
    /// The local name (`<pack>:<name>` is its qualified id).
    #[schemars(
        length(min = 1, max = 64),
        regex(pattern = r"^[a-z][a-z0-9]*(-[a-z0-9]+)*$")
    )]
    pub name: String,
    #[schemars(length(min = 1, max = 200))]
    pub title: String,
    pub prompt: RolePrompt,
    pub mode_ceiling: AgentMode,
    pub default_mode: AgentMode,
    pub models: RoleModels,
    pub rules: Vec<RoleRule>,
    pub tools: RoleTools,
    pub budget: RoleBudget,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spawn: Option<RoleSpawn>,
    /// Declares the critic (8J Task 5): only ever `true`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(extend("const" = true))]
    pub critic: Option<bool>,
}

const ROLE_KEYS: &[&str] = &[
    "name",
    "title",
    "prompt",
    "modeCeiling",
    "defaultMode",
    "models",
    "rules",
    "tools",
    "budget",
    "spawn",
    "critic",
];
const ROLE_REQUIRED: &[&str] = &[
    "name",
    "title",
    "prompt",
    "modeCeiling",
    "defaultMode",
    "models",
    "rules",
    "tools",
    "budget",
];

/// A role file's text, checked: the definition and its hash, or the first problem.
pub fn parse_role(json: &str) -> Result<Parsed<RoleDefinition>, Problem> {
    let (v, sha256) = read(json)?;
    check_role(&v)?;
    Ok(Parsed {
        definition: typed(v)?,
        sha256,
    })
}

/// A role another names (`spawn.roles`): a local name, its own pack's, or a qualified id
/// `@<publisher>/<name>:<local>`, another pack's (plugins-first-class §3.2: references between
/// packs are by qualified id and checked at use, so the target need not exist here).
pub fn role_ref(v: &Value, at: &str) -> Check<()> {
    let s = string(v, at, 1, 200)?;
    let Some((pack, local)) = s.split_once(':') else {
        slug(v, at)?;
        return Ok(());
    };
    if PluginId::parse(pack).is_err() || !is_slug(local) || local.len() > 64 {
        return fail(
            at,
            "pattern",
            format!(
                "{s:?} is neither a role's local name nor its qualified id (@publisher/name:{SLUG_PATTERN})"
            ),
        );
    }
    Ok(())
}

fn check_role(v: &Value) -> Check<()> {
    let m = object(v, "", ROLE_KEYS, ROLE_REQUIRED)?;
    slug(&m["name"], "name")?;
    string(&m["title"], "title", 1, 200)?;
    let p = object(
        &m["prompt"],
        "prompt",
        &["text", "skills"],
        &["text", "skills"],
    )?;
    string(&p["text"], "prompt.text", 1, AGENT_TEXT_MAX)?;
    for (i, s) in array(&p["skills"], "prompt.skills", 0, ROLE_LIST_MAX)?
        .iter()
        .enumerate()
    {
        slug(s, &index("prompt.skills", i))?;
    }
    let ceiling = one_of(&m["modeCeiling"], "modeCeiling", MODES)?;
    let default = one_of(&m["defaultMode"], "defaultMode", MODES)?;
    if mode_rank(default) > mode_rank(ceiling) {
        return fail(
            "defaultMode",
            "aboveCeiling",
            format!("{default} is above the role's modeCeiling ({ceiling})"),
        );
    }
    let models = object(
        &m["models"],
        "models",
        &["builtin", "claudeCode", "codex", "local"],
        &[],
    )?;
    for (k, x) in models {
        string(x, &join("models", k), 1, 200)?;
    }
    let mut seen = Vec::new();
    for (i, r) in array(&m["rules"], "rules", 0, ROLE_LIST_MAX)?
        .iter()
        .enumerate()
    {
        check_rule(r, &index("rules", i), &mut seen)?;
    }
    let tools = object(&m["tools"], "tools", &["allow"], &["allow"])?;
    for (i, t) in array(&tools["allow"], "tools.allow", 1, ROLE_TOOLS.len())?
        .iter()
        .enumerate()
    {
        let at = index("tools.allow", i);
        let t = string(t, &at, 1, 64)?;
        if !ROLE_TOOLS.contains(&t) {
            return fail(
                &at,
                "unknownTool",
                format!(
                    "{t} is not a tool name (allowed: {})",
                    ROLE_TOOLS.join(", ")
                ),
            );
        }
    }
    budget(&m["budget"], "budget", 1)?;
    if let Some(s) = m.get("spawn") {
        let s = object(s, "spawn", &["roles", "maxChildren"], &["roles"])?;
        for (i, r) in array(&s["roles"], "spawn.roles", 0, ROLE_LIST_MAX)?
            .iter()
            .enumerate()
        {
            role_ref(r, &index("spawn.roles", i))?;
        }
        if let Some(n) = s.get("maxChildren") {
            int(n, "spawn.maxChildren", 1, 8)?;
        }
    }
    if let Some(c) = m.get("critic")
        && c != &Value::Bool(true)
    {
        return fail(
            "critic",
            "notOneOf",
            "is true when present (a role declares the critic)",
        );
    }
    Ok(())
}
