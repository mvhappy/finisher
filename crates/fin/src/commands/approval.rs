//! `fin approval wait|ls` (plan 7B Task 5, Decision 11; spec §7.3, §11.2): an agent session's
//! approval cards. A command a rule asks about answers `APPROVAL_PENDING` (exit 8, "wait, then
//! repeat") with `details.approval`; the agent waits on that card and repeats the request once
//! it is allowed (the grant is one-time and exact: the same command and arguments).
//!
//! - `fin approval wait <id> [--timeout <dur>]` (default and most: 90 s, below every CLI tool
//!   timeout; a duration in the time grammar, a longer one is `USAGE`): `{approval}` (its
//!   `sessionId` as `session`, in `ls` too, #571) and exit 0 when a person allowed
//!   it; `APPROVAL_DENIED` (exit 7: do not retry) when denied or expired; `APPROVAL_PENDING`
//!   (exit 8) when no one answered in time, so the agent runs it again.
//! - `fin approval ls [--status open|answered|expired] [--session <id>]`: newest first; under a
//!   session's credential only its own cards.
//!
//! Both are `agent.approval.*` RPCs: offline they are `SERVER_UNAVAILABLE`.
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

const STATUSES: &[&str] = &["open", "answered", "expired"];

#[derive(Debug, Clone, Subcommand)]
pub enum ApprovalCmd {
    /// Waits at most 90 s for a person's answer to an approval.
    Wait(WaitArgs),
    /// This session's approvals, newest first.
    Ls(LsArgs),
}

#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WaitArgs {
    /// The approval's id (`details.approval` of an `APPROVAL_PENDING` answer).
    pub id: String,
    /// Seconds to wait (default and most: 90).
    #[arg(long, value_name = "s")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout: Option<String>,
}

#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LsArgs {
    /// Only approvals in this state: open, answered or expired.
    #[arg(long, value_name = "s")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// Only this session's (a session's own credential lists only its own anyway).
    #[arg(long, value_name = "id")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
}

fn offline(operation: &str) -> CoreError {
    unavailable(json!({ "mode": "offline", "operation": operation }))
        .with_fix("approvals are kept by the server: start finisherd and run it again")
}

/// The `agent.approval.wait` payload: the wait in ms, 1 s to 90 s (the budget table).
pub fn wait_payload(a: &WaitArgs) -> Result<Value, CoreError> {
    let max = crate::budget::approval_wait();
    let wait = crate::durations::timeout(a.timeout.as_deref(), max, max)?;
    Ok(json!({ "id": a.id, "timeoutMs": wait.as_millis() as u64 }))
}

fn ls_payload(a: &LsArgs) -> Result<Value, CoreError> {
    let mut p = json!({});
    if let Some(s) = &a.status {
        if !STATUSES.contains(&s.as_str()) {
            return Err(usage(
                format!("--status {s:?} is not an approval state"),
                json!({ "status": s, "states": STATUSES }),
                format!("use one of {}", STATUSES.join(", ")),
            ));
        }
        p["status"] = json!(s);
    }
    if let Some(s) = &a.session {
        p["sessionId"] = json!(s);
    }
    Ok(p)
}

pub fn run(backend: &dyn Backend, c: &ApprovalCmd) -> Result<Value, CoreError> {
    match c {
        ApprovalCmd::Ls(a) => {
            let payload = ls_payload(a)?;
            if backend.dry_run_only() {
                return Err(offline("agent.approval.list"));
            }
            let mut listed = backend.server_call("agent.approval.list", payload)?;
            for a in listed["approvals"].as_array_mut().into_iter().flatten() {
                session_key(a);
            }
            Ok(listed)
        }
        ApprovalCmd::Wait(a) => {
            if backend.dry_run_only() {
                return Err(offline("agent.approval.wait"));
            }
            let payload = wait_payload(a)?;
            let wait = Duration::from_millis(payload["timeoutMs"].as_u64().unwrap_or(0));
            // A long call with its own timeout: outside the overall deadline, as `fin wait` is.
            let mut client = Client::connect(&endpoint::resolve()?, wait + crate::budget::slack())?
                .without_deadline();
            let mut waited = client.call("agent.approval.wait", payload)?;
            session_key(&mut waited["approval"]);
            Ok(waited)
        }
    }
}

/// An approval card's `sessionId` (the server's record field) as `session`, the key every `fin`
/// output gives a session id (#571).
fn session_key(approval: &mut Value) {
    if let Some(m) = approval.as_object_mut()
        && let Some(id) = m.remove("sessionId")
    {
        m.insert("session".into(), id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wait_takes_the_time_grammar_up_to_90s() {
        let at = |timeout: Option<&str>| {
            wait_payload(&WaitArgs {
                id: "a1".into(),
                timeout: timeout.map(String::from),
            })
            .map(|p| p["timeoutMs"].as_u64().unwrap())
        };
        assert_eq!(at(None).unwrap(), 90_000);
        assert_eq!(at(Some("5")).unwrap(), 5_000);
        assert_eq!(at(Some("1:30")).unwrap(), 90_000);
        // Out of range is refused, as every --timeout (CLI-8), not clamped.
        assert_eq!(at(Some("600")).unwrap_err().code, "USAGE");
        assert_eq!(at(Some("0")).unwrap_err().code, "USAGE");
    }

    #[test]
    fn approval_codes_keep_their_exit_classes() {
        for (code, exit) in [
            ("APPROVAL_PENDING", 8),
            ("APPROVAL_DENIED", 7),
            ("APPROVAL_NOT_FOUND", 3),
            ("SCOPE_DENIED", 7),
        ] {
            assert_eq!(crate::output::exit_code(code), exit, "{code}");
        }
    }

    #[test]
    fn ls_checks_its_status_first() {
        let bad = LsArgs {
            status: Some("done".into()),
            session: None,
        };
        assert_eq!(ls_payload(&bad).unwrap_err().code, "USAGE");
        let good = LsArgs {
            status: Some("open".into()),
            session: Some("s1".into()),
        };
        assert_eq!(
            ls_payload(&good).unwrap(),
            json!({ "status": "open", "sessionId": "s1" })
        );
    }
}
