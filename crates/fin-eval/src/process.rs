//! The run record and the process metrics read from it (plan 7H Decisions 9, 10, 14, 15).
//!
//! [`RunRecord`] is what `packages/eval/src/record.ts` takes from `agent.session.get` and a
//! read-only read of the eval server's `control.db`: kinds, codes, call ids, counts and keyed
//! hashes, never text (no prompt, model output, tool input or output, message or title). Its
//! unknown keys are refused, so a field that could carry text cannot slip in unnoticed.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::task::{Process, ResultStatus, TaskError};

/// The one record version this crate reads.
pub const RECORD_VERSION: u32 = 1;

/// The codes that make a result `infra` (Decision 10): the provider or the server failed, not
/// the agent. `SERVER_RESTART` is the store's `serverRestart` (a server crash).
pub const INFRA_CODES: [&str; 7] = [
    "PROVIDER_AUTH",
    "PROVIDER_UNAVAILABLE",
    "PROVIDER_PROTOCOL",
    "PROVIDER_EXITED",
    "PROVIDER_OVERLOADED",
    "INTERNAL",
    "SERVER_RESTART",
];

/// The stops by a per-session cap, as the server writes them (Decisions 9, 11): the run caps a
/// turn completes with (`modelCallCap`, `toolCallCap`: `agent/builtin/loop.ts`,
/// `agent/claude/session.ts`) and the budget gate's `BUDGET_EXCEEDED` (a session's reason or a
/// run's stop), compared as codes (`modelCallCap` is `MODEL_CALL_CAP`). A closed list: a code
/// that merely mentions a timeout or a budget (`TOOL_TIMEOUT`, `JOB_TIMEOUT`, `WAIT_TIMEOUT`,
/// `MODEL_CONTEXT_EXCEEDED`) is not a cap.
// Task 8: the wall-clock stop code does not exist on the server yet; add it here (and to the
// fixture in `packages/eval/src/report.fixtures.ts`) when Task 8's subscription guard writes it.
pub const BUDGET_STOP_CODES: [&str; 3] = ["MODEL_CALL_CAP", "TOOL_CALL_CAP", "BUDGET_EXCEEDED"];

/// Codex's plan-limit stop (its `usageLimitExceeded`), as the server will write it.
// 7E Task 13: Codex's adapter names this code; replace the placeholder with it (and keep the
// test's list in `tests/process.rs` in step).
pub const CODEX_PLAN_LIMIT_CODE: &str = "PROVIDER_USAGE_LIMIT";

/// The stops by a plan or rate limit (plan 7H Decision 17, agreed with the agent runtime on
/// 2026-11-18): the provider's `PROVIDER_RATE_LIMITED` and Codex's plan limit, as the session's
/// reason or the last run's stop. The result is `infra` (never a task failure) with
/// `Process::plan_limit` set, and the subscription guard stops that CLI (`stopped: planLimit`).
pub const PLAN_LIMIT_CODES: [&str; 2] = ["PROVIDER_RATE_LIMITED", CODEX_PLAN_LIMIT_CODE];

/// The `notice` node `record.ts` keeps for Claude Code's `rateLimit` notice whose status does not
/// start with `allowed` (the plan's window is used up): a plan limit wherever it appears.
pub const PLAN_LIMIT_NOTICE: &str = "rateLimit";

/// One session's run record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RunRecord {
    pub v: u32,
    pub session: RecordSession,
    /// Oldest first.
    pub runs: Vec<RecordRun>,
    pub nodes: Vec<RecordNode>,
    /// The session's `session_txs` rows.
    pub txs: Vec<RecordTx>,
    /// The `session_tx_outcomes` rows of the session's transactions.
    pub outcomes: Vec<RecordOutcome>,
    pub approvals: Vec<RecordApproval>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecordSession {
    pub id: String,
    pub harness: String,
    pub provider: String,
    pub status: String,
    /// The code that interrupted or ended it (`BUDGET_EXCEEDED`, `serverRestart`, `userEnded`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_reason: Option<String>,
    pub created_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<u64>,
    pub usage: RecordUsage,
}

/// The session's running total (contracts `Usage`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecordUsage {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub reasoning: u64,
    pub money_micros: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_basis: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecordRun {
    pub seq: u64,
    pub trigger: String,
    pub status: String,
    pub started_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<String>,
}

/// One conversation node: its kind and, for calls and errors, what can be counted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecordNode {
    pub seq: u64,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call_id: Option<String>,
    /// A `toolCall`'s tool name (`other` when it is not a plain name).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    /// A `toolCall` that runs `fin`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fin: Option<RecordFinCall>,
    /// A `toolResult`'s outcome.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ok: Option<bool>,
    /// A failed `toolResult`'s or an `error` node's code (`OTHER` when it is not one); for a
    /// `notice`, its name ([`PLAN_LIMIT_NOTICE`], the only notice a record keeps).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

/// A `fin` call without its arguments.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecordFinCall {
    /// The command words (`item.trim`), when the argv starts with some.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// A hash of the whole argv, keyed per record: equal within one record exactly when the
    /// argv is, and never reversible to the text.
    pub argv_hash: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecordTx {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call_id: Option<String>,
    pub attribution: String,
}

/// What became of one of the session's transactions (`via`, `verdict`, `by` as the store has them).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecordOutcome {
    pub via: String,
    pub verdict: String,
    pub by: String,
}

/// One approval card. `by` is the answering principal's kind (`console`, `local`, …) or the
/// store's own value for a decision no principal made (`harness`); absent while unanswered.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecordApproval {
    pub kind: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
}

impl RunRecord {
    /// Parses a record, refusing unknown keys and other versions.
    pub fn from_json(text: &str) -> Result<Self, TaskError> {
        let r: RunRecord = serde_json::from_str(text).map_err(TaskError::Parse)?;
        if r.v != RECORD_VERSION {
            return Err(TaskError::Invalid(format!(
                "unsupported record version {} (this harness reads version {RECORD_VERSION})",
                r.v
            )));
        }
        Ok(r)
    }
}

/// The principal kinds that answer as a person (the console, the local user, a paired device).
/// Any other `by` (`harness`, `agent`, a value added later) is not a card a person was asked.
const PERSON_PRINCIPALS: [&str; 3] = ["console", "local", "device"];

/// The process metrics of `record` (Decision 9); `success` comes from the checks. A budget stop
/// is scored as it stands: its `stopReason` says so and nothing else changes.
pub fn process(record: &RunRecord, success: bool) -> Process {
    let mut nodes: Vec<&RecordNode> = record.nodes.iter().collect();
    nodes.sort_by_key(|n| n.seq);
    let calls = fin_calls(&nodes);
    let mut fin_errors = std::collections::BTreeMap::new();
    for c in calls.iter().filter(|c| c.ok == Some(false)) {
        *fin_errors
            .entry(c.code.unwrap_or("OTHER").to_owned())
            .or_insert(0) += 1;
    }
    let u = &record.session.usage;
    Process {
        success,
        model_calls: count(&nodes, "usage"),
        tool_calls: count(&nodes, "toolCall"),
        fin_errors,
        retries: retries(&calls),
        undos: record
            .outcomes
            .iter()
            .filter(|o| o.by == "agent" && matches!(o.verdict.as_str(), "undone" | "reverted"))
            .count() as u64,
        tokens: u.input + u.output + u.cache_read + u.cache_write,
        cost_basis: u.cost_basis.clone(),
        wall_ms: wall_ms(record),
        approvals_asked: record.approvals.iter().filter(|a| asks_person(a)).count() as u64,
        stop_reason: last_run(record)
            .and_then(|r| r.stop_reason.clone())
            .or_else(|| record.session.status_reason.clone()),
        budget_stop: stop_codes(record).any(|c| BUDGET_STOP_CODES.contains(&c.as_str())),
        plan_limit: plan_limit(record),
    }
}

/// Whether a plan or rate limit stopped the session ([`PLAN_LIMIT_CODES`], [`PLAN_LIMIT_NOTICE`]).
pub fn plan_limit(record: &RunRecord) -> bool {
    stop_codes(record).any(|c| PLAN_LIMIT_CODES.contains(&c.as_str()))
        || record
            .nodes
            .iter()
            .any(|n| n.kind == "notice" && n.code.as_deref() == Some(PLAN_LIMIT_NOTICE))
}

/// The codes that stopped the session: its status reason and the last run's stop.
fn stop_codes(record: &RunRecord) -> impl Iterator<Item = String> + '_ {
    record
        .session
        .status_reason
        .iter()
        .chain(last_run(record).and_then(|r| r.stop_reason.as_ref()))
        .map(|r| code_of(r))
}

/// Whether the run is a result (`ok`) or failed for a reason outside the agent (`infra`,
/// Decision 10): an infra code as the session's status reason or as the last run's stop, or a
/// plan limit ([`plan_limit`]: the subscription guard stops that CLI rather than retrying). An
/// `error` node or an earlier run's stop the session recovered from is not (the harness
/// retried, and the session went on), and a `fin` call's own failure is the agent's to handle,
/// whatever its code.
pub fn status(record: &RunRecord) -> ResultStatus {
    let infra = stop_codes(record).any(|c| INFRA_CODES.contains(&c.as_str())) || plan_limit(record);
    if infra {
        ResultStatus::Infra
    } else {
        ResultStatus::Ok
    }
}

/// A reason as a code: `serverRestart` → `SERVER_RESTART`; a code stays as it is.
fn code_of(reason: &str) -> String {
    let mut out = String::with_capacity(reason.len() + 4);
    let mut prev_lower = false;
    for ch in reason.chars() {
        if ch.is_ascii_uppercase() && prev_lower {
            out.push('_');
        }
        prev_lower = ch.is_ascii_lowercase() || ch.is_ascii_digit();
        out.push(ch.to_ascii_uppercase());
    }
    out
}

/// A card a person was asked: still unanswered (open or expired), or answered by a person.
fn asks_person(a: &RecordApproval) -> bool {
    match &a.by {
        None => true,
        Some(by) => PERSON_PRINCIPALS.contains(&by.as_str()),
    }
}

fn count(nodes: &[&RecordNode], kind: &str) -> u64 {
    nodes.iter().filter(|n| n.kind == kind).count() as u64
}

fn last_run(record: &RunRecord) -> Option<&RecordRun> {
    record.runs.iter().max_by_key(|r| r.seq)
}

/// The time with a run active: each run's span, a run with no end counted to the session's end.
fn wall_ms(record: &RunRecord) -> u64 {
    record
        .runs
        .iter()
        .map(|r| {
            let end = r
                .ended_at
                .or(record.session.ended_at)
                .unwrap_or(r.started_at);
            end.saturating_sub(r.started_at)
        })
        .sum()
}

/// One `fin` call, in call order, with its result.
struct FinCall<'a> {
    argv_hash: &'a str,
    ok: Option<bool>,
    code: Option<&'a str>,
}

fn fin_calls<'a>(nodes: &[&'a RecordNode]) -> Vec<FinCall<'a>> {
    nodes
        .iter()
        .filter(|n| n.kind == "toolCall")
        .filter_map(|n| {
            let fin = n.fin.as_ref()?;
            let result = n.call_id.as_ref().and_then(|id| {
                nodes
                    .iter()
                    .find(|r| r.kind == "toolResult" && r.call_id.as_ref() == Some(id))
            });
            Some(FinCall {
                argv_hash: &fin.argv_hash,
                ok: result.and_then(|r| r.ok),
                code: result.and_then(|r| r.code.as_deref()),
            })
        })
        .collect()
}

/// The `fin` calls that repeat the argv of the `fin` call right before them, when that one
/// failed (other tools between them do not matter).
fn retries(calls: &[FinCall<'_>]) -> u64 {
    calls
        .windows(2)
        .filter(|w| w[0].ok == Some(false) && w[0].argv_hash == w[1].argv_hash)
        .count() as u64
}
