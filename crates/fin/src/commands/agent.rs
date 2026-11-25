//! `fin agent spawn|wait|ls|send|stop|rollback|resume|interrupt` (plan 7B Tasks 6, 8, Decisions 16–23; spec §5.3, §6.3, §11.2): a
//! running session's children. Each child is its own session on a child branch of the parent's
//! current branch, with its own credential, a mode at most the parent's and a role the parent's
//! role may spawn; the parent composes by `fin merge <child branch>` into its own branch.
//!
//! - `fin agent spawn --role <r> --brief <text|@file> [--mode <m>] [--budget <tokens|usd>]
//!   [--model <m>] [--co-writer]` → `{session, branch}` at once (the brief runs as the child's
//!   first run). A `@file` brief is read here, confined to the session's workspace and project
//!   folder under an agent credential. `--budget 50000` is tokens, `--budget 2usd` (or `$2`)
//!   money. `--co-writer` (arch D42): the child joins this session's own branch as a co-writer
//!   (`branch` is that branch) instead of forking one; not in `plan` mode.
//! - `fin agent wait <id>… [--any] [--timeout <s>]` (default and most: 90 s, a longer one is
//!   capped) → `{sessions: [{session, status, reason?, branch?, summary?}]}` once every child
//!   (or, with `--any`, one) is done; `WAIT_TIMEOUT` (exit 5) when none is, so wait again.
//!   (`agent.session.wait` answers `{children: [{child, …}]}`, the subagent node's payload;
//!   `fin` names a session id `session` in every output, #571 items 27 and 30.)
//! - `fin agent ls` → `{sessions}`: the caller's children (a person's `fin`: every session of
//!   the project).
//! - `fin agent send <id> <text>`: a prompt when the child is idle, a steer while it runs.
//! - `fin agent stop <id>`: ends the child (its branch stays).
//! - `fin agent rollback <id> --to-run <seq>`: the child back to the end of its run `<seq>`
//!   (0: before its first): its later transactions undone and its later undos and redos
//!   reversed on every branch, all or nothing (`CONFLICT` leaves them all as they were), then
//!   its conversation. A direct child only, and
//!   one that is not running and has no live child (`SESSION_BUSY`).
//! - `fin agent resume <id> [text…] [--resend-returned]`: resumes an interrupted session and,
//!   with text (each argument one text, joined by a blank line as held steers are) or the steers
//!   its last run handed back (`--resend-returned`, plan 7D Decision 13), starts a run at once.
//!   Under an agent credential: a direct child only, and only one the parent interrupted itself
//!   (7B Decision 16 as amended by the owner decision 2026-11-13; `SCOPE_DENIED` otherwise: a
//!   person resumes it). A person's `fin` resumes any session in reach.
//! - `fin agent interrupt <id>`: interrupts the child (its run stops, its branch stays); a
//!   parent's interrupt is recorded as its own (`reason: parentInterrupt`), so it may resume the
//!   child later. Under an agent credential a direct child only (`SESSION_NOT_FOUND`); a person's
//!   `fin` interrupts any session in reach.
//!
//! All are `agent.session.*` RPCs: offline they are `SERVER_UNAVAILABLE`.
use std::path::Path;
use std::time::Duration;

use clap::{Args, Subcommand};
use fin_core::CoreError;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::backend::Backend;
use crate::client::Client;
use crate::endpoint;
use crate::output::{unavailable, usage};

const MODES: &[&str] = &["plan", "draft", "auto"];
/// The longest brief read from a file, in bytes (the server takes 200,000 characters).
const BRIEF_FILE_MAX: u64 = 800_000;

#[derive(Debug, Clone, Subcommand)]
pub enum AgentCmd {
    /// Starts a child session on a child branch of this session's branch (or, with --co-writer, on it).
    Spawn(SpawnArgs),
    /// Waits at most 90 s for children to be done.
    Wait(WaitArgs),
    /// This session's children.
    Ls(LsArgs),
    /// Prompts an idle child, or steers a running one.
    Send(SendArgs),
    /// Ends a child; its branch stays.
    Stop(StopArgs),
    /// Rolls a child back to the end of one of its runs.
    Rollback(RollbackArgs),
    /// Resumes a child it interrupted (a person: any session), with text or the steers handed back.
    Resume(ResumeArgs),
    /// Interrupts a child; its branch stays, and its parent may resume it.
    Interrupt(InterruptArgs),
}

#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpawnArgs {
    /// The child's role (one the parent's role may spawn).
    #[arg(long, value_name = "r")]
    pub role: String,
    /// The brief: the text, or `@` and a file holding it.
    #[arg(long, value_name = "brief")]
    pub brief: String,
    /// plan, draft or auto (default: the role's, at most the parent's).
    #[arg(long, value_name = "m")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// The child's budget: tokens (`50000`) or money (`2usd`, `$2`).
    #[arg(long, value_name = "tokens|usd")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget: Option<String>,
    /// The child's model (default: the role's).
    #[arg(long, value_name = "m")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Join this session's own branch as a co-writer instead of a child branch: for work on the
    /// same edit (each writer is its own author and rolls back only its own). Without it the
    /// child forks a branch of its own, for an independent variant you merge or drop.
    #[arg(long = "co-writer")]
    #[serde(default, rename = "coWriter")]
    pub co_writer: bool,
}

#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WaitArgs {
    /// The children to wait for (1 to 16).
    #[arg(required = true, value_name = "id")]
    pub ids: Vec<String>,
    /// Return once any one of them is done.
    #[arg(long)]
    #[serde(default)]
    pub any: bool,
    /// Seconds to wait (default and most: 90).
    #[arg(long, value_name = "s")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout: Option<String>,
}

#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LsArgs {}

#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SendArgs {
    /// The child's session id.
    pub id: String,
    /// What to tell it.
    pub text: String,
}

#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StopArgs {
    /// The child's session id.
    pub id: String,
}

#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RollbackArgs {
    /// The child's session id.
    pub id: String,
    /// The run to go back to the end of (its seq; 0: before the first).
    #[arg(long = "to-run", value_name = "seq")]
    #[serde(rename = "toRun")]
    pub to_run: u64,
}

#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ResumeArgs {
    /// The session's id.
    pub id: String,
    /// What to tell it at once (each argument one text, joined by a blank line).
    #[serde(default)]
    pub text: Vec<String>,
    /// Send again the steers its last run handed back (`notice {steerReturned}`).
    #[arg(long = "resend-returned", conflicts_with = "text")]
    #[serde(default, rename = "resendReturned")]
    pub resend_returned: bool,
}

#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InterruptArgs {
    /// The child's session id.
    pub id: String,
}

/// The `agent.session.resume` payload: the texts joined by a blank line (as held steers are).
pub fn resume_payload(a: &ResumeArgs) -> Value {
    let mut p = json!({ "sessionId": a.id });
    if a.resend_returned {
        p["resendReturned"] = json!(true);
    } else if !a.text.is_empty() {
        p["prompt"] = json!(a.text.join("\n\n"));
    }
    p
}

fn offline(operation: &str) -> CoreError {
    unavailable(json!({ "mode": "offline", "operation": operation }))
        .with_fix("agent sessions run on the server: start finisherd and run it again")
}

/// `--budget`: whole tokens, or money as `<x>usd` / `$<x>` (in millionths of a USD).
pub fn parse_budget(s: &str) -> Result<Value, CoreError> {
    let t = s.trim();
    let bad = || {
        usage(
            format!("--budget {s:?} is neither tokens nor money"),
            json!({ "budget": s }),
            "give tokens (`--budget 50000`) or money (`--budget 2usd`)",
        )
    };
    let money = t
        .strip_suffix("usd")
        .or_else(|| t.strip_suffix("USD"))
        .or_else(|| t.strip_prefix('$'));
    if let Some(m) = money {
        let v: f64 = m.trim().parse().map_err(|_| bad())?;
        if !v.is_finite() || v <= 0.0 || v > 1_000_000.0 {
            return Err(bad());
        }
        return Ok(json!({ "moneyMicros": (v * 1_000_000.0).round() as u64 }));
    }
    let n: u64 = t.parse().map_err(|_| bad())?;
    if n == 0 {
        return Err(bad());
    }
    Ok(json!({ "tokens": n }))
}

/// The brief's text: `@<file>` is read (confined under an agent credential), else as given.
fn brief_text(project: Option<&Path>, brief: &str) -> Result<String, CoreError> {
    let Some(file) = brief.strip_prefix('@') else {
        return Ok(brief.to_string());
    };
    crate::agent_paths::check(file, project)?;
    let path = crate::paths::expand_home(Path::new(file));
    let unreadable = |e: std::io::Error| {
        usage(
            format!("cannot read the brief file {file}: {e}"),
            json!({ "brief": file }),
            "give the brief as text, or @ and a readable file",
        )
    };
    let len = std::fs::metadata(&path).map_err(unreadable)?.len();
    if len > BRIEF_FILE_MAX {
        return Err(usage(
            format!("the brief file {file} is larger than {BRIEF_FILE_MAX} bytes"),
            json!({ "brief": file, "size": len, "max": BRIEF_FILE_MAX }),
            "write a shorter brief",
        ));
    }
    std::fs::read_to_string(&path).map_err(unreadable)
}

/// The `agent.session.start` payload of a spawn (without `projectId`, which the backend adds).
pub fn spawn_payload(a: &SpawnArgs, brief: String) -> Result<Value, CoreError> {
    let mut p = json!({ "role": a.role, "prompt": brief });
    if let Some(m) = &a.mode {
        if !MODES.contains(&m.as_str()) {
            return Err(usage(
                format!("--mode {m:?} is not a mode"),
                json!({ "mode": m, "modes": MODES }),
                format!("use one of {}", MODES.join(", ")),
            ));
        }
        p["mode"] = json!(m);
    }
    if let Some(b) = &a.budget {
        p["budget"] = parse_budget(b)?;
    }
    if let Some(m) = &a.model {
        p["model"] = json!(m);
    }
    if a.co_writer {
        p["coWriter"] = json!(true);
    }
    Ok(p)
}

/// `fin agent wait`'s answer: `agent.session.wait`'s `{children: [{child, …}]}` as
/// `{sessions: [{session, …}]}` (#571 items 27 and 30).
fn wait_view(answer: Value) -> Value {
    let sessions: Vec<Value> = answer["children"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|c| {
                    let mut c = c.clone();
                    if let Some(m) = c.as_object_mut()
                        && let Some(id) = m.remove("child")
                    {
                        m.insert("session".into(), id);
                    }
                    c
                })
                .collect()
        })
        .unwrap_or_default();
    json!({ "sessions": sessions })
}

/// The `agent.session.wait` payload: the wait in ms, 1 s to 90 s (the budget table).
pub fn wait_payload(a: &WaitArgs) -> Result<Value, CoreError> {
    let max = crate::budget::agent_wait();
    let wait = crate::durations::timeout(a.timeout.as_deref(), max, max)?;
    let mut p = json!({ "ids": a.ids, "timeoutMs": wait.as_millis() as u64 });
    if a.any {
        p["any"] = json!(true);
    }
    Ok(p)
}

/// A session as `fin agent` shows it: what a parent needs, no budgets or usage.
fn brief_view(s: &Value) -> Value {
    let mut v =
        json!({ "session": s["id"], "role": s["role"], "mode": s["mode"], "status": s["status"] });
    for (from, to) in [
        ("statusReason", "reason"),
        ("rootBranch", "branch"),
        ("parent", "parent"),
        ("title", "title"),
    ] {
        if let Some(x) = s.get(from).filter(|x| !x.is_null()) {
            v[to] = x.clone();
        }
    }
    v
}

/// `project`: the global `--project` (an agent credential confines a `@file` brief by it).
pub fn run(
    backend: &dyn Backend,
    c: &AgentCmd,
    project: Option<&Path>,
) -> Result<Value, CoreError> {
    if backend.dry_run_only() {
        let op = match c {
            AgentCmd::Spawn(_) => "agent.session.start",
            AgentCmd::Wait(_) => "agent.session.wait",
            AgentCmd::Ls(_) => "agent.session.list",
            AgentCmd::Send(_) => "agent.session.steer",
            AgentCmd::Stop(_) => "agent.session.end",
            AgentCmd::Rollback(_) => "agent.session.rollback",
            AgentCmd::Resume(_) => "agent.session.resume",
            AgentCmd::Interrupt(_) => "agent.session.interrupt",
        };
        return Err(offline(op));
    }
    match c {
        AgentCmd::Spawn(a) => {
            let payload = spawn_payload(a, brief_text(project, &a.brief)?)?;
            let started = backend.project_call("agent.session.start", payload)?;
            let s = &started["sessionInfo"];
            let mut out = json!({ "session": s["id"] });
            if let Some(b) = s.get("rootBranch").filter(|b| !b.is_null()) {
                out["branch"] = b.clone();
            }
            Ok(out)
        }
        AgentCmd::Wait(a) => {
            let payload = wait_payload(a)?;
            let wait = Duration::from_millis(payload["timeoutMs"].as_u64().unwrap_or(0));
            // A long call with its own timeout: outside the overall deadline, as `fin wait` is.
            let mut client = Client::connect(&endpoint::resolve()?, wait + crate::budget::slack())?
                .without_deadline();
            client.call("agent.session.wait", payload).map(wait_view)
        }
        AgentCmd::Ls(_) => {
            let listed = backend.project_call("agent.session.list", json!({}))?;
            let sessions: Vec<Value> = listed["sessions"]
                .as_array()
                .map(|a| a.iter().map(brief_view).collect())
                .unwrap_or_default();
            Ok(json!({ "sessions": sessions }))
        }
        AgentCmd::Send(a) => backend.server_call(
            "agent.session.steer",
            json!({ "sessionId": a.id, "text": a.text }),
        ),
        AgentCmd::Stop(a) => {
            let ended = backend.server_call("agent.session.end", json!({ "sessionId": a.id }))?;
            Ok(brief_view(&ended["sessionInfo"]))
        }
        AgentCmd::Rollback(a) => {
            let r = backend.server_call(
                "agent.session.rollback",
                json!({ "sessionId": a.id, "toRun": a.to_run }),
            )?;
            let mut out = brief_view(&r["sessionInfo"]);
            for k in ["undone", "branches", "conversation"] {
                out[k] = r[k].clone();
            }
            // Present only when there is something to say (7B Task 8).
            for k in ["restored", "archivedBranches", "warnings"] {
                if !r[k].is_null() {
                    out[k] = r[k].clone();
                }
            }
            Ok(out)
        }
        AgentCmd::Resume(a) => {
            let r = backend.server_call("agent.session.resume", resume_payload(a))?;
            let mut out = brief_view(&r["sessionInfo"]);
            if let Some(run) = r.get("run").filter(|x| !x.is_null()) {
                out["run"] = run["id"].clone();
            }
            Ok(out)
        }
        AgentCmd::Interrupt(a) => {
            let r = backend.server_call("agent.session.interrupt", json!({ "sessionId": a.id }))?;
            Ok(brief_view(&r["sessionInfo"]))
        }
    }
}

#[path = "agent_out.rs"]
pub mod out;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budget_is_tokens_or_money() {
        assert_eq!(parse_budget("50000").unwrap(), json!({ "tokens": 50000 }));
        assert_eq!(
            parse_budget("2usd").unwrap(),
            json!({ "moneyMicros": 2_000_000 })
        );
        assert_eq!(
            parse_budget("$0.25").unwrap(),
            json!({ "moneyMicros": 250_000 })
        );
        for bad in ["", "0", "-5", "ten", "1.5", "0usd", "$x"] {
            assert_eq!(parse_budget(bad).unwrap_err().code, "USAGE", "{bad}");
        }
    }

    #[test]
    fn wait_takes_the_time_grammar_up_to_90s() {
        let at = |timeout: Option<&str>| {
            wait_payload(&WaitArgs {
                ids: vec!["s1".into()],
                any: false,
                timeout: timeout.map(String::from),
            })
            .map(|p| p["timeoutMs"].as_u64().unwrap())
        };
        assert_eq!(at(None).unwrap(), 90_000);
        assert_eq!(at(Some("5s")).unwrap(), 5_000);
        assert_eq!(at(Some("600")).unwrap_err().code, "USAGE");
    }

    #[test]
    fn spawn_checks_its_mode_first() {
        let mut a = SpawnArgs {
            role: "fixer".into(),
            brief: "fix it".into(),
            mode: Some("wild".into()),
            budget: None,
            model: None,
            co_writer: false,
        };
        assert_eq!(spawn_payload(&a, "x".into()).unwrap_err().code, "USAGE");
        a.mode = Some("draft".into());
        a.budget = Some("1000".into());
        assert_eq!(
            spawn_payload(&a, "fix it".into()).unwrap(),
            json!({ "role": "fixer", "prompt": "fix it", "mode": "draft", "budget": { "tokens": 1000 } })
        );
    }

    #[test]
    fn spawn_co_writer_joins_the_parents_branch() {
        use clap::Parser;
        #[derive(Parser)]
        struct Cli {
            #[command(subcommand)]
            agent: AgentCmd,
        }
        let parsed = |argv: &[&str]| match Cli::try_parse_from(argv).unwrap().agent {
            AgentCmd::Spawn(a) => a,
            _ => unreachable!(),
        };
        let a = parsed(&[
            "fin",
            "spawn",
            "--role",
            "fixer",
            "--brief",
            "b",
            "--co-writer",
        ]);
        assert!(a.co_writer);
        assert_eq!(
            spawn_payload(&a, "b".into()).unwrap(),
            json!({ "role": "fixer", "prompt": "b", "coWriter": true })
        );
        // Without the flag: a fork, and the payload names no coWriter.
        let a = parsed(&["fin", "spawn", "--role", "fixer", "--brief", "b"]);
        assert!(!a.co_writer);
        assert_eq!(
            spawn_payload(&a, "b".into()).unwrap(),
            json!({ "role": "fixer", "prompt": "b" })
        );
    }

    #[test]
    fn resume_joins_texts_by_a_blank_line() {
        let a = |text: &[&str], resend_returned| ResumeArgs {
            id: "s1".into(),
            text: text.iter().map(|t| t.to_string()).collect(),
            resend_returned,
        };
        assert_eq!(resume_payload(&a(&[], false)), json!({ "sessionId": "s1" }));
        assert_eq!(
            resume_payload(&a(&["one", "two"], false)),
            json!({ "sessionId": "s1", "prompt": "one\n\ntwo" })
        );
        assert_eq!(
            resume_payload(&a(&[], true)),
            json!({ "sessionId": "s1", "resendReturned": true })
        );
    }

    #[test]
    fn subagent_codes_keep_their_exit_classes() {
        for (code, exit) in [
            ("WAIT_TIMEOUT", 5),
            ("DEPTH_EXCEEDED", 7),
            ("ROLE_UNKNOWN", 3),
            ("MODE_INVALID", 3),
            ("SESSION_NOT_FOUND", 3),
            ("SCOPE_DENIED", 7),
        ] {
            assert_eq!(crate::output::exit_code(code), exit, "{code}");
        }
    }
}
