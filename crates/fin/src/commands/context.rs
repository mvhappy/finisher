//! `fin context` and `fin budget` (plan 7G Task 6, Decision 15; spec 7 §11.2): one server view,
//! `agent.context`, of where the caller is and what is open.
//!
//! - `fin context`: for a session, its project, default branch and head, the session (its id,
//!   mode, role, harness, model and parent), its budget left per kind, its open approval cards,
//!   its children and its notes (the newest five of each, `<list>Total` how many there are), and
//!   its tries (the branch is the server's: a session's `--branch` is `USAGE`); for a person,
//!   the project, the default branch (`--branch`, else `fin-config.json`'s, else `main`) and the
//!   tries `fin try` recorded. The answer is printed in at most [`MAX_TOKENS`] tokens (its bytes
//!   and newline ÷ 4, rounded up): when it is longer, whole entries are left out of the lists,
//!   the longest list first, never a cut inside a field; each `<list>Total` stays the count, so
//!   a list shorter than its total was cut (#571: a count beside its list).
//! - `fin budget`: the budget part in full (`agent.context {only: "budget"}`), one line per
//!   kind: `limit`, `used`, `reserved` and `left` of tokens, money (micros), wall clock (ms) and
//!   the run's model and tool calls. There is no render-minute budget (OD10): renders are bounded by the
//!   `default.render-long-draft` rule only.
//!
//! Both are reads (neither `write` nor `mutates`): `--dry-run` changes nothing, `--idem-key` is
//! refused by the flag guard. Offline they are `SERVER_UNAVAILABLE`.

use clap::Args;
use fin_core::CoreError;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::backend::Backend;
use crate::commands::{Globals, branch, configured_branch};
use crate::output::{unavailable, usage};

/// The most `fin context` prints, in tokens (printed bytes ÷ 4, rounded up).
pub const MAX_TOKENS: usize = 800;

/// The lists `fin context` may shorten. Each is newest first, so an entry left out is always an
/// older one.
const LISTS: &[&str] = &["notes", "approvals", "children", "tries"];

/// No input besides the global flags.
#[derive(Debug, Clone, Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoArgs {}

/// `fin context`'s answer (arch D54 output, #325): the server's `agent.context` view
/// (`AgentContextSuccess` in `@finisher/contracts`), with a person's branch and tries from
/// `fin-config.json`. A session gets every part; a person the project, the branch, its head and
/// the tries. Each list is the newest first; `<list>Total` counts them all.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ContextOutput {
    #[serde(default)]
    pub project: Option<ProjectRef>,
    /// The branch the caller's commands act on by default (its reference as people name it).
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub head: Option<u64>,
    /// The calling session's id, and the session's mode, role, harness, model and parent.
    #[serde(default)]
    pub session: Option<String>,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub harness: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub budget: Option<Vec<BudgetLine>>,
    /// The session's own open cards.
    #[serde(default)]
    pub approvals: Option<Vec<Card>>,
    #[serde(default)]
    pub approvals_total: Option<u64>,
    /// The session's own children.
    #[serde(default)]
    pub children: Option<Vec<Child>>,
    #[serde(default)]
    pub children_total: Option<u64>,
    /// The session's notes (text at most 200 characters).
    #[serde(default)]
    pub notes: Option<Vec<Note>>,
    #[serde(default)]
    pub notes_total: Option<u64>,
    /// The recorded tries' branch references.
    #[serde(default)]
    pub tries: Option<Vec<String>>,
    #[serde(default)]
    pub tries_total: Option<u64>,
}

/// `fin budget`'s answer: the budget part (none for a person).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BudgetOutput {
    #[serde(default)]
    pub budget: Option<Vec<BudgetLine>>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProjectRef {
    pub id: String,
    pub name: String,
}

/// A budget kind's line: `left` is `limit − used − reserved`, never below 0. No render minutes
/// (OD10); `modelCalls` and `toolCalls` are the current run's against the per-run caps.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BudgetLine {
    pub kind: BudgetKind,
    pub limit: u64,
    pub used: u64,
    pub reserved: u64,
    pub left: u64,
}

/// The budget's kinds, in the order the answer lists them (`CONTEXT_BUDGET_KINDS`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BudgetKind {
    Tokens,
    MoneyMicros,
    WallMs,
    ModelCalls,
    ToolCalls,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Card {
    pub id: String,
    pub kind: String,
    #[serde(default)]
    pub command: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Child {
    pub session: String,
    pub role: String,
    pub status: String,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Note {
    pub node: String,
    pub created_at: crate::registry_output::UnixMs,
    pub text: String,
}

fn offline(operation: &str) -> CoreError {
    unavailable(json!({ "mode": "offline", "operation": operation }))
        .with_fix("the context is the server's: start finisherd and run it again")
}

/// `fin context`.
pub fn context(backend: &dyn Backend, g: &Globals) -> Result<Value, CoreError> {
    if backend.dry_run_only() {
        return Err(offline("agent.context"));
    }
    let session = crate::agent_session::session_state(backend)?;
    if session.is_some() && g.branch.is_some() {
        return Err(usage(
            "fin context shows the session's own branch: it takes no --branch",
            json!({ "command": "context", "flag": "branch" }),
            "run fin context without --branch; fin branch ls lists the branches",
        ));
    }
    let mut v = backend.project_call("agent.context", json!({}))?;
    if session.is_none() {
        person(backend, g, &mut v)?;
    }
    Ok(fit(v, MAX_TOKENS))
}

/// `fin budget`.
pub fn budget(backend: &dyn Backend) -> Result<Value, CoreError> {
    if backend.dry_run_only() {
        return Err(offline("agent.context"));
    }
    backend.project_call("agent.context", json!({ "only": "budget" }))
}

/// A person's branch and tries are `fin`'s own (`fin-config.json`): the server answers `main`.
fn person(backend: &dyn Backend, g: &Globals, v: &mut Value) -> Result<(), CoreError> {
    let (reference, _) = configured_branch(backend, g)?;
    let tries = match backend.config_scope()? {
        Some((sd, project_id)) => crate::config::tries(&sd, &project_id)?,
        None => Vec::new(),
    };
    if reference == "main" && tries.is_empty() {
        return Ok(());
    }
    let views = branch::list(backend, true)?;
    let view = branch::find(&views, &reference).map_err(|e| {
        if g.branch.is_none() {
            crate::commands::stale_default(&reference, &views)
        } else {
            e
        }
    })?;
    v["branch"] = view["display"].clone();
    v["head"] = view["head"].clone();
    let display = |id: &str| {
        views
            .iter()
            .find(|b| b["id"] == json!(id))
            .and_then(|b| b["display"].as_str())
            .unwrap_or(id)
            .to_string()
    };
    // Newest first, as every list of the answer.
    v["tries"] = json!(tries.iter().map(|t| display(t)).collect::<Vec<_>>());
    v["triesTotal"] = json!(tries.len());
    Ok(())
}

/// Tokens as printed: compact JSON and its newline, bytes ÷ 4 rounded up (bytes, newline included).
fn size(v: &Value) -> usize {
    (v.to_string().len() + 1).div_ceil(4)
}

fn list_mut<'a>(v: &'a mut Value, key: &str) -> Option<&'a mut Vec<Value>> {
    v.get_mut(key)?.as_array_mut()
}

/// `v` in at most `max` tokens: the oldest entry of the longest list goes first, one at a
/// time, until it fits (or no list has an entry left). Fields are never shortened: an entry is
/// printed whole or not at all; each `<list>Total` stays the count of them all.
pub fn fit(mut v: Value, max: usize) -> Value {
    while size(&v) > max {
        let longest = LISTS
            .iter()
            .filter_map(|k| {
                let l = list_mut(&mut v, k)?;
                (!l.is_empty()).then(|| (*k, Value::Array(l.clone()).to_string().len()))
            })
            .max_by_key(|(_, len)| *len);
        let Some((key, _)) = longest else {
            break;
        };
        if let Some(l) = list_mut(&mut v, key) {
            l.pop();
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn big() -> Value {
        let approvals: Vec<Value> = (0..5)
            .map(|i| json!({ "id": format!("01APPROVAL{i:016}"), "kind": "rule", "command": "clip.insert" }))
            .collect();
        let children: Vec<Value> = (0..5)
            .map(|i| json!({ "session": format!("01CHILD{i:019}"), "role": "fixer", "status": "running" }))
            .collect();
        let notes: Vec<Value> = (0..5)
            .map(|i| json!({ "node": format!("n{i}"), "createdAt": 1_700_000_000_000u64 + i, "text": format!("{i}{}", "x".repeat(199)) }))
            .collect();
        let tries: Vec<Value> = (0..100)
            .map(|i| json!(format!("agent.editor-1.try-{i}")))
            .collect();
        json!({
            "project": { "id": "01PROJECT0000000000000000", "name": "Film" },
            "branch": "agent.editor-1", "head": 42,
            "session": "01SESSION0000000000000000", "mode": "draft", "role": "editor",
            "harness": "builtin", "model": "m",
            "approvals": approvals, "approvalsTotal": 300,
            "children": children, "childrenTotal": 64,
            "notes": notes, "notesTotal": 1000,
            "tries": tries, "triesTotal": 100,
        })
    }

    /// Every entry left in `cut` is one of `full`'s, whole and in order.
    fn entries_whole(full: &Value, cut: &Value) {
        for key in LISTS {
            let (mut f, mut c) = (full.clone(), cut.clone());
            let (Some(f), Some(c)) = (list_mut(&mut f, key), list_mut(&mut c, key)) else {
                continue;
            };
            assert_eq!(&f[..c.len()], &c[..], "{key}: a prefix of whole entries");
        }
    }

    #[test]
    fn fit_keeps_whole_entries_and_counts() {
        let full = big();
        assert!(size(&full) > MAX_TOKENS, "the fixture must need a cut");
        let cut = fit(full.clone(), MAX_TOKENS);
        assert!(size(&cut) <= MAX_TOKENS, "{} tokens", size(&cut));
        entries_whole(&full, &cut);
        // The totals stay the counts: a list shorter than its total was cut.
        assert_eq!(cut["approvalsTotal"], 300);
        assert_eq!(cut["childrenTotal"], 64);
        assert_eq!(cut["notesTotal"], 1000);
        assert_eq!(cut["triesTotal"], 100);
        assert!(cut["tries"].as_array().unwrap().len() < 100, "{cut}");
        assert!(cut.get("truncated").is_none(), "{cut}");
    }

    /// 3,200 bytes of JSON print as 3,201 with the newline: 801 tokens, so it is cut.
    #[test]
    fn fit_counts_the_newline() {
        let entry = "b".repeat(40);
        let base = json!({ "pad": "", "tries": [entry] }).to_string().len();
        let v = json!({ "pad": "a".repeat(MAX_TOKENS * 4 - base), "tries": [entry] });
        assert_eq!(v.to_string().len(), MAX_TOKENS * 4);
        let cut = fit(v, MAX_TOKENS);
        assert_eq!(cut["tries"], json!([]), "{cut}");
        assert!(size(&cut) <= MAX_TOKENS);
    }

    #[test]
    fn fit_leaves_a_short_answer_alone() {
        let v = json!({ "project": { "id": "p", "name": "n" }, "tries": ["a"] });
        assert_eq!(fit(v.clone(), MAX_TOKENS), v);
    }
}
