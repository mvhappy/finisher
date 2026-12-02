//! A role's rules as its file writes them: `{id, effect, command, where?}` (agent spec §7.2).
//! The reader fills `layer: role`, `source` and `createdAt`; a file naming them is refused.

use fin_core::events::payloads::AgentMode;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::NEVER_SESSION_SCOPES;
use super::check::{Check, MODES, SAFE_INT, array, fail, index, int, join, object, one_of, string};

/// The server's own rules (the `default` layer, `agent/default-rules.ts`) take ids with this
/// prefix; every role inherits them, so a role may neither drop nor redefine one (`reservedId`).
pub const DEFAULT_RULE_PREFIX: &str = "default.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum RuleEffect {
    Allow,
    Ask,
    Deny,
}

/// A permission that lets a plugin send data out (`where.pluginHolds`, 8J Task 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PluginHold {
    Net,
    Secrets,
}

/// The conditions a rule applies under; all that are present must hold.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RuleWhere {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 200))]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<AgentMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub preset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes_over: Option<u64>,
    /// Never in a role (`notSupported`, #185: no per-call cost estimate yet); kept in the type
    /// because the other layers read it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_over: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minutes_over: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// At least one, each once (checked).
    pub plugin_holds: Option<Vec<PluginHold>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RoleRule {
    #[schemars(length(min = 1, max = 128))]
    pub id: String,
    pub effect: RuleEffect,
    /// A command glob (`render`, `asset.*`, `plugin:@acme/*`, `tool:Bash(curl *)`).
    #[schemars(
        length(min = 1, max = 200),
        regex(pattern = r"^[A-Za-z0-9_.:@/*() -]+$")
    )]
    pub command: String,
    #[serde(default, rename = "where", skip_serializing_if = "Option::is_none")]
    pub where_: Option<RuleWhere>,
}

const RULE_KEYS: &[&str] = &["id", "effect", "command", "where"];
const WHERE_KEYS: &[&str] = &[
    "branch",
    "mode",
    "preset",
    "bytesOver",
    "costOver",
    "minutesOver",
    "pluginHolds",
];

/// `RuleCommand`'s charset, lower-case outside a `tool:` rule.
fn command_ok(c: &str) -> bool {
    c.chars()
        .all(|ch| ch.is_ascii_alphanumeric() || "_.:@/*() -".contains(ch))
        && (c.starts_with("tool:") || !c.chars().any(|ch| ch.is_ascii_uppercase()))
}

/// Whether `command` names a scope no session may hold, or a command under one.
fn never_session(command: &str) -> bool {
    NEVER_SESSION_SCOPES
        .iter()
        .any(|s| command == *s || command.strip_prefix(*s).is_some_and(|r| r.starts_with('.')))
}

/// Rule `i` of a role's `rules`; `seen` holds the ids before it.
pub(super) fn check_rule(v: &Value, at: &str, seen: &mut Vec<String>) -> Check<()> {
    let m = object(v, at, RULE_KEYS, &["id", "effect", "command"])?;
    let at_id = join(at, "id");
    let id = string(&m["id"], &at_id, 1, 128)?;
    if seen.iter().any(|s| s == id) {
        return fail(&at_id, "duplicate", format!("{id} is used twice"));
    }
    if id.starts_with(DEFAULT_RULE_PREFIX) {
        return fail(
            &at_id,
            "reservedId",
            format!(
                "{id} is a server default rule's id: every role inherits the default layer, and no role may hold a default.* rule"
            ),
        );
    }
    seen.push(id.to_owned());
    let effect = one_of(&m["effect"], &join(at, "effect"), &["allow", "ask", "deny"])?;
    let at_cmd = join(at, "command");
    let command = string(&m["command"], &at_cmd, 1, 200)?;
    if !command_ok(command) {
        return fail(
            &at_cmd,
            "pattern",
            format!(
                "{command:?} is not a command pattern (letters, digits and _.:@/*() -; lower-case outside a tool: rule)"
            ),
        );
    }
    if effect == "allow" && never_session(command) {
        return fail(
            &at_cmd,
            "neverSessionScope",
            format!("a role cannot allow {command}: no session may hold it"),
        );
    }
    if let Some(w) = m.get("where") {
        check_where(w, &join(at, "where"), id)?;
    }
    Ok(())
}

fn check_where(v: &Value, at: &str, id: &str) -> Check<()> {
    let m = object(v, at, WHERE_KEYS, &[])?;
    for (k, x) in m {
        let f = join(at, k);
        match k.as_str() {
            "branch" => {
                string(x, &f, 1, 200)?;
            }
            "preset" => {
                string(x, &f, 1, 64)?;
            }
            "mode" => {
                one_of(x, &f, MODES)?;
            }
            "pluginHolds" => {
                let a = array(x, &f, 1, 2)?;
                let mut held: Vec<&str> = Vec::new();
                for (i, p) in a.iter().enumerate() {
                    let p = one_of(p, &index(&f, i), &["net", "secrets"])?;
                    if held.contains(&p) {
                        return fail(
                            &index(&f, i),
                            "duplicate",
                            "pluginHolds names each permission once",
                        );
                    }
                    held.push(p);
                }
            }
            _ => {
                int(x, &f, 0, SAFE_INT)?;
            }
        }
    }
    if m.contains_key("costOver") {
        return fail(
            &join(at, "costOver"),
            "notSupported",
            format!(
                "rule {id:?} names where.costOver, and Finisher has no per-call cost estimate yet; leave it out"
            ),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands() {
        for ok in [
            "render",
            "asset.*",
            "plugin:@acme/*",
            "tool:Bash(curl *)",
            "**",
        ] {
            assert!(command_ok(ok), "{ok}");
        }
        for bad in ["Render", "a;b", "plugin:@Acme/*"] {
            assert!(!command_ok(bad), "{bad}");
        }
    }

    #[test]
    fn never_session_names_scopes_and_below() {
        assert!(never_session("agent.approve"));
        assert!(never_session("agent.approve.x"));
        assert!(!never_session("agent.approvex"));
        assert!(!never_session("render"));
    }
}
