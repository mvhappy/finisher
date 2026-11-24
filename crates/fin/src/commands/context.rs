//! `fin context` and `fin budget` (plan 7G Task 6, Decision 15; spec 7 §11.2): one server view,
//! `agent.context`, of where the caller is and what is open.
//!
//! - `fin context`: for a session, its project, default branch and head, the session itself,
//!   its budget left per kind, its open approval cards, its children and its notes (counts and
//!   the newest five of each), and its tries (the branch is the server's: a session's
//!   `--branch` is `USAGE`); for a person, the project, the default branch
//!   (`--branch`, else `fin-config.json`'s, else `main`) and the tries `fin try` recorded. The
//!   answer is printed in at most [`MAX_TOKENS`] tokens (its bytes and newline ÷ 4, rounded up):
//!   when it is longer, whole entries are left out of the lists, the longest list first, never a
//!   cut inside a field, and `truncated` says how many each list lost (`open`/`count` stay
//!   totals).
//! - `fin budget`: the budget part in full (`agent.context {only: "budget"}`): `limit`, `used`,
//!   `reserved` and `left` of tokens, money (micros), wall clock (ms) and the run's model and
//!   tool calls. There is no render-minute budget (OD10): renders are bounded by the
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

/// The lists `fin context` may shorten: (answer key, the list inside it). Each is newest first,
/// so an entry left out is always an older one.
const LISTS: &[(&str, Option<&str>)] = &[
    ("notes", Some("newest")),
    ("approvals", Some("newest")),
    ("children", Some("newest")),
    ("tries", None),
];

/// No input besides the global flags.
#[derive(Debug, Clone, Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoArgs {}

/// `fin context`'s answer (arch D54 output, #325): the server's `agent.context` view
/// (`AgentContextSuccess` in `@finisher/contracts`), with a person's branch and tries from
/// `fin-config.json`, and `truncated` when [`fit`] left entries out. A session gets every part;
/// a person the project, the branch and the tries.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ContextOutput {
    #[serde(default)]
    pub project: Option<ProjectRef>,
    /// The branch the caller's commands act on by default.
    #[serde(default)]
    pub branch: Option<BranchHead>,
    #[serde(default)]
    pub session: Option<SessionView>,
    #[serde(default)]
    pub budget: Option<Budget>,
    #[serde(default)]
    pub approvals: Option<Approvals>,
    #[serde(default)]
    pub children: Option<Children>,
    #[serde(default)]
    pub notes: Option<Notes>,
    /// The recorded tries' branch references, newest first.
    #[serde(default)]
    pub tries: Option<Vec<String>>,
    #[serde(default)]
    pub truncated: Option<Truncated>,
}

/// `fin budget`'s answer: the budget part (none for a person).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BudgetOutput {
    #[serde(default)]
    pub budget: Option<Budget>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProjectRef {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BranchHead {
    /// Its reference as people name it.
    pub name: String,
    pub head: u64,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SessionView {
    pub id: String,
    pub mode: String,
    pub role: String,
    pub harness: String,
    pub model: String,
    #[serde(default)]
    pub parent: Option<String>,
}

/// Each budget kind: `left` is `limit − used − reserved`, never below 0. No render minutes
/// (OD10).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Budget {
    pub tokens: BudgetLine,
    pub money_micros: BudgetLine,
    pub wall_ms: BudgetLine,
    /// The current run's model calls against the per-run cap.
    pub model_calls: BudgetLine,
    pub tool_calls: BudgetLine,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BudgetLine {
    pub limit: u64,
    pub used: u64,
    pub reserved: u64,
    pub left: u64,
}

/// The session's own open cards: how many, and the newest.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Approvals {
    pub open: u64,
    pub newest: Vec<Card>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Card {
    pub id: String,
    pub kind: String,
    #[serde(default)]
    pub command: Option<String>,
}

/// The session's own children: how many, and the newest.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Children {
    pub count: u64,
    pub newest: Vec<Child>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Child {
    pub id: String,
    pub role: String,
    pub status: String,
}

/// The session's notes: how many, and the newest (text at most 200 characters).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Notes {
    pub count: u64,
    pub newest: Vec<Note>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Note {
    pub node: String,
    /// Unix ms.
    pub at: crate::registry_output::UnixMs,
    pub text: String,
}

/// How many entries [`fit`] left out of each list.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Truncated {
    #[serde(default)]
    pub notes: Option<u64>,
    #[serde(default)]
    pub approvals: Option<u64>,
    #[serde(default)]
    pub children: Option<u64>,
    #[serde(default)]
    pub tries: Option<u64>,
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
    v["branch"] = json!({ "name": view["display"], "head": view["head"] });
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
    Ok(())
}

/// Tokens as printed: compact JSON and its newline, bytes ÷ 4 rounded up (bytes, newline included).
fn size(v: &Value) -> usize {
    (v.to_string().len() + 1).div_ceil(4)
}

fn list_mut<'a>(v: &'a mut Value, key: &str, inner: Option<&str>) -> Option<&'a mut Vec<Value>> {
    let at = v.get_mut(key)?;
    match inner {
        Some(i) => at.get_mut(i)?.as_array_mut(),
        None => at.as_array_mut(),
    }
}

/// `v` in at most `max` tokens: the oldest entry of the longest list goes first, one at a
/// time, until it fits (or no list has an entry left); `truncated` counts what each list lost.
/// Fields are never shortened: an entry is printed whole or not at all.
pub fn fit(mut v: Value, max: usize) -> Value {
    let mut dropped: Map<String, Value> = Map::new();
    while size(&v) > max {
        let longest = LISTS
            .iter()
            .filter_map(|(k, inner)| {
                let l = list_mut(&mut v, k, *inner)?;
                (!l.is_empty()).then(|| (*k, *inner, Value::Array(l.clone()).to_string().len()))
            })
            .max_by_key(|(_, _, len)| *len);
        let Some((key, inner, _)) = longest else {
            break;
        };
        if let Some(l) = list_mut(&mut v, key, inner) {
            l.pop();
        }
        let n = dropped.get(key).and_then(Value::as_u64).unwrap_or(0) + 1;
        dropped.insert(key.to_string(), json!(n));
        v["truncated"] = Value::Object(dropped.clone());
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
            .map(|i| json!({ "id": format!("01CHILD{i:019}"), "role": "fixer", "status": "running" }))
            .collect();
        let notes: Vec<Value> = (0..5)
            .map(|i| json!({ "node": format!("n{i}"), "at": 1_700_000_000_000u64 + i, "text": format!("{i}{}", "x".repeat(199)) }))
            .collect();
        let tries: Vec<Value> = (0..100)
            .map(|i| json!(format!("agent.editor-1.try-{i}")))
            .collect();
        json!({
            "project": { "id": "01PROJECT0000000000000000", "name": "Film" },
            "branch": { "name": "agent.editor-1", "head": 42 },
            "session": { "id": "01SESSION0000000000000000", "mode": "draft", "role": "editor", "harness": "builtin", "model": "m" },
            "approvals": { "open": 300, "newest": approvals },
            "children": { "count": 64, "newest": children },
            "notes": { "count": 1000, "newest": notes },
            "tries": tries,
        })
    }

    /// Every entry left in `cut` is one of `full`'s, whole and in order.
    fn entries_whole(full: &Value, cut: &Value) {
        for (key, inner) in LISTS {
            let (mut f, mut c) = (full.clone(), cut.clone());
            let (Some(f), Some(c)) = (list_mut(&mut f, key, *inner), list_mut(&mut c, key, *inner))
            else {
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
        assert_eq!(cut["approvals"]["open"], 300);
        assert_eq!(cut["children"]["count"], 64);
        assert_eq!(cut["notes"]["count"], 1000);
        // What was left out is counted, list by list.
        for (key, inner) in LISTS {
            let (mut f, mut c) = (full.clone(), cut.clone());
            let lost = list_mut(&mut f, key, *inner).unwrap().len()
                - list_mut(&mut c, key, *inner).unwrap().len();
            assert_eq!(
                cut["truncated"][key].as_u64().unwrap_or(0) as usize,
                lost,
                "{key}"
            );
        }
        assert!(cut["truncated"]["tries"].as_u64().unwrap() > 0, "{cut}");
    }

    /// 3,200 bytes of JSON print as 3,201 with the newline: 801 tokens, so it is cut.
    #[test]
    fn fit_counts_the_newline() {
        let entry = "b".repeat(40);
        let base = json!({ "pad": "", "tries": [entry] }).to_string().len();
        let v = json!({ "pad": "a".repeat(MAX_TOKENS * 4 - base), "tries": [entry] });
        assert_eq!(v.to_string().len(), MAX_TOKENS * 4);
        let cut = fit(v, MAX_TOKENS);
        assert_eq!(cut["truncated"]["tries"], 1, "{cut}");
        assert!(size(&cut) <= MAX_TOKENS);
    }

    #[test]
    fn fit_leaves_a_short_answer_alone() {
        let v = json!({ "project": { "id": "p", "name": "n" }, "tries": ["a"] });
        assert_eq!(fit(v.clone(), MAX_TOKENS), v);
    }
}
