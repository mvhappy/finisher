//! Role schema v1 (agent spec §6.2; plan 7B Decision 14; 8J Task 5's `critic`):
//!
//! ```text
//! {name, title, prompt: {text, skills: [topic…]}, modeCeiling, defaultMode,
//!  models: {builtin?, claudeCode?, codex?, local?}, rules: [{id, effect, command, where?}…],
//!  tools: {allow: [tool…]}, budget, spawn?: {roles: [name…], maxChildren?}, critic?: true}
//! ```
//!
//! A role narrows, never widens: `defaultMode` sits at or below `modeCeiling`; `tools.allow`
//! names tools of [`ROLE_TOOLS`] only; a rule may not take a `default.` id, `allow` a scope no
//! session may hold, or name `where.costOver` (#185); the budget's limits are at least 1.

use fin_core::events::payloads::AgentMode;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::check::{
    Check, MODES, array, budget, fail, index, int, join, mode_rank, object, one_of, slug,
    string,
};
use super::rule::check_rule;
use super::{AGENT_TEXT_MAX, Parsed, Problem, RoleRule, read, typed};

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
    #[schemars(length(min = 1, max = 64), regex(pattern = r"^[a-z][a-z0-9]*(-[a-z0-9]+)*$"))]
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

/// A `prompt.skills` entry: a bundled topic's slug, or a pack topic's qualified id
/// (`@publisher/pack:slug`, §4.4). Whether the topic exists is checked at use, never here.
fn skill_ref(v: &Value, at: &str) -> Check<()> {
    let s = string(v, at, 1, 200)?;
    let Some(rest) = s.strip_prefix('@') else {
        return slug(v, at).map(|_| ());
    };
    let named = |part: &str| {
        let b = part.as_bytes();
        !b.is_empty()
            && b.len() <= 64
            && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
            && b.iter()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
    };
    let ok = rest.split_once(':').is_some_and(|(pack, local)| {
        pack.split_once('/')
            .is_some_and(|(publisher, name)| named(publisher) && named(name))
            && super::check::is_slug(local)
            && local.len() <= 64
    });
    if ok {
        Ok(())
    } else {
        fail(
            at,
            "pattern",
            format!("{s:?} is neither a topic slug nor a qualified id (@publisher/pack:slug)"),
        )
    }
}

fn check_role(v: &Value) -> Check<()> {
    let m = object(v, "", ROLE_KEYS, ROLE_REQUIRED)?;
    slug(&m["name"], "name")?;
    string(&m["title"], "title", 1, 200)?;
    let p = object(&m["prompt"], "prompt", &["text", "skills"], &["text", "skills"])?;
    string(&p["text"], "prompt.text", 1, AGENT_TEXT_MAX)?;
    for (i, s) in array(&p["skills"], "prompt.skills", 0, ROLE_LIST_MAX)?.iter().enumerate() {
        skill_ref(s, &index("prompt.skills", i))?;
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
    let models = object(&m["models"], "models", &["builtin", "claudeCode", "codex", "local"], &[])?;
    for (k, x) in models {
        string(x, &join("models", k), 1, 200)?;
    }
    let mut seen = Vec::new();
    for (i, r) in array(&m["rules"], "rules", 0, ROLE_LIST_MAX)?.iter().enumerate() {
        check_rule(r, &index("rules", i), &mut seen)?;
    }
    let tools = object(&m["tools"], "tools", &["allow"], &["allow"])?;
    for (i, t) in array(&tools["allow"], "tools.allow", 1, ROLE_TOOLS.len())?.iter().enumerate() {
        let at = index("tools.allow", i);
        let t = string(t, &at, 1, 64)?;
        if !ROLE_TOOLS.contains(&t) {
            return fail(
                &at,
                "unknownTool",
                format!("{t} is not a tool name (allowed: {})", ROLE_TOOLS.join(", ")),
            );
        }
    }
    budget(&m["budget"], "budget", 1)?;
    if let Some(s) = m.get("spawn") {
        let s = object(s, "spawn", &["roles", "maxChildren"], &["roles"])?;
        for (i, r) in array(&s["roles"], "spawn.roles", 0, ROLE_LIST_MAX)?.iter().enumerate() {
            slug(r, &index("spawn.roles", i))?;
        }
        if let Some(n) = s.get("maxChildren") {
            int(n, "spawn.maxChildren", 1, 8)?;
        }
    }
    if let Some(c) = m.get("critic")
        && c != &Value::Bool(true)
    {
        return fail("critic", "notOneOf", "is true when present (a role declares the critic)");
    }
    Ok(())
}
