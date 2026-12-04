//! `fin plugin plan <id>[@v] [--registry r] [--update]` (8J Task 14): the install plan a person
//! would approve, line by line, and nothing approved. The server makes the plan (`plugin.plan`,
//! an `unusable` one for a non-person, which expires unused); `fin` prints what it says: the
//! package and its permissions, then what the plan says of agent-facing content (a role's tools,
//! models, budget, spawn and whether it declares the critic, saved prompts, skills and, on an
//! update, the text diff of every agent-facing file) and of hooks (the handlers that can refuse
//! an action with the policy a failure follows, and the events whose handlers add text an agent
//! reads). The wording matches the console's (`plugin-render.ts`).
//!
//! Every text a package wrote reaches the terminal through [`plain`]: a control or bidirectional
//! character is shown as `\u{…}`, never passed on, so a role's title or a line of a diff cannot
//! rewrite what the person reads.

use clap::Args;
use fin_core::CoreError;
use fin_plugin_api::validate::forbidden_char;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::backend::Backend;
use crate::output::internal;

/// A plan for a plugin, read only: nothing is approved or installed.
#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanArgs {
    /// `@publisher/name` or `@publisher/name@<version>`.
    #[arg(value_name = "id[@v]")]
    pub id: String,
    /// The registry to plan from, when several list the plugin.
    #[arg(long, value_name = "r")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registry: Option<String>,
    /// Plan an update of the installed version (its diff of agent-facing files is shown).
    #[arg(long)]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub update: bool,
}

/// `fin plugin plan`: the plan's ids and the lines a person reads.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlanOutput {
    pub plan_id: String,
    pub digest: String,
    pub lines: Vec<String>,
}

pub fn show(backend: &dyn Backend, a: &PlanArgs) -> Result<Value, CoreError> {
    let (id, version) = super::plugin::split_version(&a.id);
    let mut req = json!({ "id": id });
    if let Some(v) = version {
        req["version"] = json!(v);
    }
    if let Some(r) = &a.registry {
        req["registry"] = json!(r);
    }
    if a.update {
        req["update"] = json!(true);
    }
    let plan = backend.server_call("plugin.plan", req)?;
    let (Some(plan_id), Some(digest)) = (plan["planId"].as_str(), plan["digest"].as_str()) else {
        return Err(internal(
            "plugin.plan answered without a planId and digest",
            crate::error_bounds::describe(&plan),
        ));
    };
    Ok(json!({ "planId": plan_id, "digest": digest, "lines": plan_lines(&plan) }))
}

/// `s` as one line of plain text: a control or bidirectional character (and a line break) is
/// shown as `\u{…}`, a tab as two spaces.
fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\t' => out.push_str("  "),
            c if forbidden_char(c) => out.push_str(&format!("\\u{{{:x}}}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => plain(s),
        Value::Null => String::new(),
        other => plain(&other.to_string()),
    }
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| a.iter().map(text).collect())
        .unwrap_or_default()
}

/// `{k: v, …}` as `k v, …` in the object's order; empty for anything else.
fn pairs(v: &Value) -> String {
    v.as_object()
        .map(|m| {
            m.iter()
                .map(|(k, x)| match (k.as_str(), x.as_u64()) {
                    ("moneyMicros", Some(n)) => format!("money {}", usd(n)),
                    _ => format!("{} {}", plain(k), text(x)),
                })
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default()
}

/// Micro-USD as money: `$5.00`, `$0.0015` (cents at least, up to the micro).
fn usd(micros: u64) -> String {
    let s = format!("{}.{:06}", micros / 1_000_000, micros % 1_000_000);
    let s = s.trim_end_matches('0');
    let (whole, frac) = s.split_once('.').unwrap_or((s, ""));
    format!("${whole}.{frac:0<2}")
}

/// The plan as lines: the package, its permissions, the warnings and the agent-facing content.
pub fn plan_lines(plan: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let p = &plan["plugin"];
    let verb = match plan["action"].as_str() {
        Some("update") => "Update",
        Some("downgrade") => "DOWNGRADE",
        _ => "Install",
    };
    let version = match plan["from"].as_str() {
        Some(from) => format!("{} → {}", plain(from), text(&p["version"])),
        None => text(&p["version"]),
    };
    out.push(format!("{verb} {} {version}", text(&p["id"])));
    out.push(format!("  Risk: {}", text(&plan["risk"])));
    let perms = plan["permissions"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    if perms.is_empty() {
        out.push("Permissions: none".into());
    } else {
        out.push(format!("Permissions ({}):", perms.len()));
        for x in perms {
            let perm = x["permission"].as_object().map_or_else(String::new, |m| {
                let rest: Vec<String> = m
                    .iter()
                    .filter(|(k, _)| k.as_str() != "perm")
                    .map(|(k, v)| format!("{}: {}", plain(k), text(v)))
                    .collect();
                let name = m.get("perm").map_or_else(String::new, text);
                if rest.is_empty() {
                    name
                } else {
                    format!("{name} ({})", rest.join("; "))
                }
            });
            out.push(format!("  [{}] {perm}", text(&x["risk"])));
        }
    }
    out.extend(hook_lines(plan));
    out.extend(content_lines(plan));
    if plan["agentFacing"] == json!(true) && plan["action"] == json!("update") {
        out.push(
            "Agent-facing: an update of this plugin is never installed without your approval."
                .into(),
        );
    }
    out
}

/// The `blockingHooks` and `addsAgentContext` warnings, in words.
fn hook_lines(plan: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for w in plan["warnings"].as_array().into_iter().flatten() {
        match w["code"].as_str() {
            Some("blockingHooks") => {
                out.push("Hooks that can refuse an action:".to_string());
                for h in w["details"]["handlers"].as_array().into_iter().flatten() {
                    let on = h["onTimeout"].as_str();
                    let policy = if on == Some("allow") {
                        "if it fails, the action goes on"
                    } else {
                        "if it fails, the action is refused"
                    };
                    out.push(format!(
                        "  {} {} (onTimeout {}): {policy}",
                        text(&h["event"]),
                        text(&h["handler"]),
                        on.map_or_else(String::new, plain),
                    ));
                }
            }
            Some("addsAgentContext") => out.push(format!(
                "Adds text agents read: on {}",
                strings(&w["details"]["events"]).join(", ")
            )),
            _ => {}
        }
    }
    out
}

/// The roles, saved prompts and skills, and an update's diff.
fn content_lines(plan: &Value) -> Vec<String> {
    let c = &plan["agentContent"];
    if !c.is_object() {
        return Vec::new();
    }
    let mut out = vec!["Agent-facing content:".to_string()];
    for r in c["roles"].as_array().into_iter().flatten() {
        out.push(format!("  Role {} — {}", text(&r["id"]), text(&r["title"])));
        out.push(if r["critic"] == json!(true) {
            "    critic: yes — it declares itself the critic, so what it approves counts as a review".into()
        } else {
            "    critic: no".into()
        });
        out.push(format!("    tools: {}", strings(&r["tools"]).join(", ")));
        out.push(format!("    models: {}", or_none(pairs(&r["models"]))));
        out.push(format!("    budget: {}", or_none(pairs(&r["budget"]))));
        out.push(match r.get("spawn").filter(|s| s.is_object()) {
            Some(s) => format!(
                "    may start roles: {}{}",
                strings(&s["roles"]).join(", "),
                s["maxChildren"]
                    .as_u64()
                    .map_or_else(String::new, |n| format!(" (at most {n} at once)")),
            ),
            None => "    may start roles: none".into(),
        });
        out.push(format!("    mode: up to {}", text(&r["modeCeiling"])));
    }
    for q in c["prompts"].as_array().into_iter().flatten() {
        let budget = q.get("budget").map(pairs).filter(|b| !b.is_empty());
        out.push(format!(
            "  Prompt {} — starts role {} in {} mode{}",
            text(&q["id"]),
            text(&q["role"]),
            text(&q["mode"]),
            budget.map_or_else(String::new, |b| format!(", budget {b}")),
        ));
    }
    for s in c["skills"].as_array().into_iter().flatten() {
        out.push(format!(
            "  Skill {} — {}",
            text(&s["id"]),
            text(&s["title"])
        ));
    }
    if let Some(diff) = c["diff"].as_str() {
        out.push(format!(
            "Changes to agent-facing files since {}:",
            plan["from"]
                .as_str()
                .map_or_else(|| "the installed version".into(), plain)
        ));
        if c["diffTooLarge"] == json!(true) {
            out.push("  (too large to show: the changed files and their sizes)".into());
        }
        // Split on `\n` alone: a `\r` stays on its line and is shown, so a change of line
        // ending is seen.
        out.extend(
            diff.split('\n')
                .filter(|l| !l.is_empty())
                .map(|l| format!("  {}", plain(l))),
        );
    } else if let Some(w) = c.get("diffWithheld").filter(|w| w.is_object()) {
        out.push(format!(
            "Changes to agent-facing files are not shown to this caller ({} bytes): a person present sees them.",
            w["bytes"].as_u64().unwrap_or(0)
        ));
    } else if plan["action"] != json!("install") {
        out.push("No agent-facing file changed.".into());
    }
    out
}

fn or_none(s: String) -> String {
    if s.is_empty() { "none".into() } else { s }
}

#[cfg(test)]
#[path = "plugin_plan_tests.rs"]
mod tests;
