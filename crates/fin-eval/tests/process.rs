//! Process metrics from the run record (plan 7H Decisions 9, 10, 14, 15): counts and codes read
//! from what `packages/eval/src/record.ts` takes out of the eval server's `control.db`.

use fin_eval::process::{
    CODEX_PLAN_LIMIT_CODE, INFRA_CODES, PLAN_LIMIT_CODES, PLAN_LIMIT_NOTICE, RunRecord, process,
    status,
};
use fin_eval::task::ResultStatus;
use serde_json::{Value, json};

/// A session that ran one turn and ended by itself, with no calls.
fn base() -> Value {
    json!({
        "v": 1,
        "session": {
            "id": "s1", "harness": "fake", "provider": "fake", "status": "idle",
            "createdAt": 1_000, "endedAt": 9_000,
            "usage": { "input": 100, "output": 20, "cacheRead": 50, "cacheWrite": 5, "reasoning": 3,
                       "moneyMicros": 0, "costBasis": "subscription" }
        },
        "runs": [
            { "seq": 1, "trigger": "prompt", "status": "completed", "startedAt": 1_000, "endedAt": 4_000, "stopReason": "endTurn" }
        ],
        "nodes": [],
        "txs": [],
        "outcomes": [],
        "approvals": []
    })
}

fn record(v: &Value) -> RunRecord {
    RunRecord::from_json(&v.to_string()).expect("a valid record")
}

/// A record with `nodes` in place of the base's.
fn with_nodes(nodes: Value) -> RunRecord {
    let mut v = base();
    v["nodes"] = nodes;
    record(&v)
}

/// A `toolCall` and its `toolResult` (seqs `seq`, `seq + 1`): a `fin` call when `argv` is given.
fn call(
    seq: u64,
    id: &str,
    tool: &str,
    argv: Option<&str>,
    ok: bool,
    code: Option<&str>,
) -> [Value; 2] {
    let mut c = json!({ "seq": seq, "kind": "toolCall", "callId": id, "tool": tool });
    if let Some(h) = argv {
        c["fin"] = json!({ "command": "item.trim", "argvHash": h });
    }
    let mut r = json!({ "seq": seq + 1, "kind": "toolResult", "callId": id, "ok": ok });
    if let Some(code) = code {
        r["code"] = json!(code);
    }
    [c, r]
}

fn calls(list: &[[Value; 2]]) -> Value {
    Value::Array(list.iter().flat_map(|p| p.iter().cloned()).collect())
}

#[test]
fn retry_is_same_command_after_failure() {
    let fail = |s, id, h| call(s, id, "fin", Some(h), false, Some("ITEM_NOT_FOUND"));
    let pass = |s, id, h| call(s, id, "fin", Some(h), true, None);
    // The same argv right after its failure: a retry, also with a non-`fin` call between.
    let r = with_nodes(calls(&[fail(1, "c1", "h-a"), pass(3, "c2", "h-a")]));
    assert_eq!(process(&r, true).retries, 1);
    let r = with_nodes(calls(&[
        fail(1, "c1", "h-a"),
        call(3, "c2", "Read", None, true, None),
        fail(5, "c3", "h-a"),
        pass(7, "c4", "h-a"),
    ]));
    assert_eq!(
        process(&r, true).retries,
        2,
        "each repeat of the failed argv counts, a non-fin call between is ignored"
    );
    // Not a retry: the same command after a success, another argv after a failure, or the
    // failed argv again only after a different `fin` command.
    let r = with_nodes(calls(&[pass(1, "c1", "h-a"), pass(3, "c2", "h-a")]));
    assert_eq!(process(&r, true).retries, 0);
    let r = with_nodes(calls(&[fail(1, "c1", "h-a"), pass(3, "c2", "h-b")]));
    assert_eq!(process(&r, true).retries, 0);
    let r = with_nodes(calls(&[
        fail(1, "c1", "h-a"),
        pass(3, "c2", "h-b"),
        pass(5, "c3", "h-a"),
    ]));
    assert_eq!(process(&r, true).retries, 0);
    // Order is the calls' order, whatever order the rows came in.
    let mut nodes = calls(&[fail(1, "c1", "h-a"), pass(3, "c2", "h-a")]);
    nodes.as_array_mut().unwrap().reverse();
    assert_eq!(process(&with_nodes(nodes), true).retries, 1);
}

#[test]
fn undo_counts_agent_outcomes_only() {
    let mut v = base();
    v["outcomes"] = json!([
        { "via": "undo", "verdict": "undone", "by": "agent" },
        { "via": "revert", "verdict": "reverted", "by": "agent" },
        // A person's undo, a rollback by the console, a critic's and a merge: not the session's own.
        { "via": "undo", "verdict": "undone", "by": "user" },
        { "via": "undo", "verdict": "undone", "by": "user" },
        { "via": "critic", "verdict": "undone", "by": "critic" },
        { "via": "merge", "verdict": "merged", "by": "agent" },
        { "via": "archive", "verdict": "abandoned", "by": "user" },
        { "via": "autoMerge", "verdict": "merged", "by": "policy" }
    ]);
    assert_eq!(process(&record(&v), true).undos, 2);
}

#[test]
fn fin_errors_by_code() {
    let r = with_nodes(calls(&[
        call(1, "c1", "fin", Some("h-a"), false, Some("ITEM_NOT_FOUND")),
        call(3, "c2", "fin", Some("h-b"), false, Some("CAPTION_OVERFLOW")),
        call(5, "c3", "fin", Some("h-c"), false, Some("ITEM_NOT_FOUND")),
        // A failed `fin` with no code it could read.
        call(7, "c4", "fin", Some("h-d"), false, None),
        call(9, "c5", "fin", Some("h-e"), true, None),
        // Not `fin`: never a `fin` error.
        call(11, "c6", "Bash", None, false, Some("PATH_NOT_ALLOWED")),
    ]));
    let p = process(&r, true);
    let want: Vec<(&str, u64)> = vec![("CAPTION_OVERFLOW", 1), ("ITEM_NOT_FOUND", 2), ("OTHER", 1)];
    assert_eq!(
        p.fin_errors
            .iter()
            .map(|(k, n)| (k.as_str(), *n))
            .collect::<Vec<_>>(),
        want
    );
    assert_eq!(p.tool_calls, 6);
}

#[test]
fn budget_stop_is_scored_not_infra() {
    let mut v = base();
    v["session"]["status"] = json!("interrupted");
    v["session"]["statusReason"] = json!("BUDGET_EXCEEDED");
    v["runs"][0]["status"] = json!("interrupted");
    v["runs"][0]["stopReason"] = json!("BUDGET_EXCEEDED");
    v["nodes"] = json!([
        { "seq": 1, "kind": "usage" },
        { "seq": 2, "kind": "error", "code": "BUDGET_EXCEEDED" }
    ]);
    v["approvals"] = json!([{ "kind": "budget", "status": "open" }]);
    let r = record(&v);
    assert_eq!(status(&r), ResultStatus::Ok);
    let p = process(&r, false);
    assert!(!p.success, "scored as it stands: the checks decide");
    assert_eq!(p.stop_reason.as_deref(), Some("BUDGET_EXCEEDED"));
    assert_eq!(p.approvals_asked, 1, "the budget card asked a person");
}

#[test]
fn infra_codes_mark_infra() {
    assert_eq!(
        INFRA_CODES,
        [
            "PROVIDER_AUTH",
            "PROVIDER_UNAVAILABLE",
            "PROVIDER_PROTOCOL",
            "PROVIDER_EXITED",
            "PROVIDER_OVERLOADED",
            "INTERNAL",
            "SERVER_RESTART"
        ]
    );
    for code in INFRA_CODES {
        // As the run's stop, as the session's reason, and as an error node.
        let mut v = base();
        v["runs"][0]["stopReason"] = json!(code);
        assert_eq!(
            status(&record(&v)),
            ResultStatus::Infra,
            "{code} as a run's stop"
        );
        let mut v = base();
        v["session"]["status"] = json!("interrupted");
        v["session"]["statusReason"] = json!(code);
        assert_eq!(
            status(&record(&v)),
            ResultStatus::Infra,
            "{code} as the session's reason"
        );
    }
    // The store writes a server restart in camel case.
    let mut v = base();
    v["session"]["status"] = json!("interrupted");
    v["session"]["statusReason"] = json!("serverRestart");
    assert_eq!(status(&record(&v)), ResultStatus::Infra);
    // Not infra: a clean end, a task-level stop, and an infra code met by a `fin` call (a tool
    // result, not the provider or the server). An `error` node alone is not either
    // (`recovered_provider_error_is_ok`).
    assert_eq!(status(&record(&base())), ResultStatus::Ok);
    let mut v = base();
    v["session"]["status"] = json!("ended");
    v["session"]["statusReason"] = json!("userEnded");
    v["runs"][0]["stopReason"] = json!("MODEL_CONTEXT_EXCEEDED");
    assert_eq!(status(&record(&v)), ResultStatus::Ok);
    let r = with_nodes(calls(&[call(
        1,
        "c1",
        "fin",
        Some("h"),
        false,
        Some("INTERNAL"),
    )]));
    assert_eq!(status(&r), ResultStatus::Ok);
}

#[test]
fn recovered_provider_error_is_ok() {
    // A transient overload mid-session, retried by the harness, then a clean end: only the
    // session's reason and the last run's stop classify the result.
    let mut v = base();
    v["runs"] = json!([
        { "seq": 1, "trigger": "prompt", "status": "completed", "startedAt": 1_000, "endedAt": 2_000, "stopReason": "PROVIDER_OVERLOADED" },
        { "seq": 2, "trigger": "prompt", "status": "completed", "startedAt": 2_000, "endedAt": 4_000, "stopReason": "endTurn" }
    ]);
    v["nodes"] = json!([
        { "seq": 1, "kind": "usage" },
        { "seq": 2, "kind": "error", "code": "PROVIDER_OVERLOADED" },
        { "seq": 3, "kind": "usage" }
    ]);
    assert_eq!(status(&record(&v)), ResultStatus::Ok);
    // The same error as the last run's stop is infra.
    v["runs"][1]["stopReason"] = json!("PROVIDER_OVERLOADED");
    assert_eq!(status(&record(&v)), ResultStatus::Infra);
}

#[test]
fn counts_tokens_wall_and_cost_basis() {
    let mut v = base();
    v["runs"] = json!([
        { "seq": 1, "trigger": "prompt", "status": "completed", "startedAt": 1_000, "endedAt": 4_000, "stopReason": "endTurn" },
        // A run with no end (the server stopped): it ran until the session ended.
        { "seq": 2, "trigger": "steer", "status": "interrupted", "startedAt": 5_000 }
    ]);
    v["nodes"] = json!([
        { "seq": 1, "kind": "userMessage" },
        { "seq": 2, "kind": "usage" },
        { "seq": 3, "kind": "assistantMessage" },
        { "seq": 4, "kind": "usage" },
        { "seq": 5, "kind": "notice" }
    ]);
    let p = process(&record(&v), true);
    assert!(p.success);
    assert_eq!(p.model_calls, 2);
    assert_eq!(p.tool_calls, 0);
    assert_eq!(p.tokens, 100 + 20 + 50 + 5);
    assert_eq!(p.cost_basis.as_deref(), Some("subscription"));
    assert_eq!(p.wall_ms, 3_000 + 4_000);
    assert_eq!(
        p.stop_reason, None,
        "the last run has no stop and the session no reason"
    );
}

#[test]
fn approvals_asked_counts_person_facing_cards_only() {
    let mut v = base();
    v["approvals"] = json!([
        { "kind": "rule", "status": "open" },
        { "kind": "rule", "status": "expired" },
        { "kind": "provider", "status": "answered", "decision": "deny", "by": "console" },
        { "kind": "rule", "status": "answered", "decision": "allow", "by": "local" },
        { "kind": "rule", "status": "answered", "decision": "allow", "by": "device" },
        // A CLI's classifier or guardian (7E-2), a parent agent, and a value this code does not know.
        { "kind": "provider", "status": "answered", "decision": "allow", "by": "harness" },
        { "kind": "rule", "status": "answered", "decision": "allow", "by": "agent" },
        { "kind": "rule", "status": "answered", "decision": "allow", "by": "someNewPrincipal" }
    ]);
    assert_eq!(process(&record(&v), true).approvals_asked, 5);
}

#[test]
fn record_refuses_other_versions_and_unknown_keys() {
    let mut v = base();
    v["v"] = json!(2);
    assert!(RunRecord::from_json(&v.to_string()).is_err());
    let mut v = base();
    v["nodes"] = json!([{ "seq": 1, "kind": "assistantMessage", "text": "hello" }]);
    assert!(
        RunRecord::from_json(&v.to_string()).is_err(),
        "a record has no room for text"
    );
    let mut v = base();
    v["session"]["title"] = json!("a title");
    assert!(RunRecord::from_json(&v.to_string()).is_err());
}

#[test]
fn budget_stop_is_a_closed_list_of_cap_codes() {
    // The server's per-session cap stops: the run caps (`modelCallCap`, `toolCallCap`, which
    // the loop writes as a turn's stop) and the gate's `BUDGET_EXCEEDED`.
    for code in ["modelCallCap", "toolCallCap", "BUDGET_EXCEEDED"] {
        let mut v = base();
        v["runs"][0]["stopReason"] = json!(code);
        assert!(
            process(&record(&v), false).budget_stop,
            "{code} as a run's stop"
        );
        let mut v = base();
        v["session"]["status"] = json!("interrupted");
        v["session"]["statusReason"] = json!(code);
        assert!(
            process(&record(&v), false).budget_stop,
            "{code} as the session's reason"
        );
    }
    // Codes that merely look like a stop by time or budget, and ordinary ends.
    for code in [
        "TOOL_TIMEOUT",
        "JOB_TIMEOUT",
        "WAIT_TIMEOUT",
        "endTurn",
        "interrupted",
        "MODEL_CONTEXT_EXCEEDED",
        "userEnded",
    ] {
        let mut v = base();
        v["runs"][0]["stopReason"] = json!(code);
        assert!(
            !process(&record(&v), true).budget_stop,
            "{code} is not a budget stop"
        );
    }
    assert!(!process(&record(&base()), true).budget_stop);
}

#[test]
fn plan_limit_is_infra_and_flagged() {
    // Task 8: a plan or rate limit stops that CLI; its result is infra, never a task failure.
    assert_eq!(
        PLAN_LIMIT_CODES,
        ["PROVIDER_RATE_LIMITED", CODEX_PLAN_LIMIT_CODE]
    );
    for code in PLAN_LIMIT_CODES {
        let mut v = base();
        v["runs"][0]["stopReason"] = json!(code);
        let r = record(&v);
        assert_eq!(status(&r), ResultStatus::Infra, "{code} as a run's stop");
        assert!(process(&r, false).plan_limit, "{code} as a run's stop");
        let mut v = base();
        v["session"]["status"] = json!("interrupted");
        v["session"]["statusReason"] = json!(code);
        let r = record(&v);
        assert_eq!(
            status(&r),
            ResultStatus::Infra,
            "{code} as the session's reason"
        );
        assert!(process(&r, false).plan_limit);
    }
    // Claude Code's refusing `rateLimit` notice (`record.ts` keeps only those), whatever the end.
    let r = with_nodes(json!([
        { "seq": 1, "kind": "usage" },
        { "seq": 2, "kind": "notice", "code": PLAN_LIMIT_NOTICE }
    ]));
    assert_eq!(status(&r), ResultStatus::Infra);
    assert!(process(&r, true).plan_limit);
    // Not a plan limit: a clean end, another notice, a rate limit a run recovered from.
    let r = with_nodes(json!([{ "seq": 1, "kind": "notice" }]));
    assert_eq!(status(&r), ResultStatus::Ok);
    assert!(!process(&r, true).plan_limit);
    let mut v = base();
    v["runs"] = json!([
        { "seq": 1, "trigger": "prompt", "status": "completed", "startedAt": 1_000, "endedAt": 2_000, "stopReason": "PROVIDER_RATE_LIMITED" },
        { "seq": 2, "trigger": "prompt", "status": "completed", "startedAt": 2_000, "endedAt": 4_000, "stopReason": "endTurn" }
    ]);
    assert_eq!(status(&record(&v)), ResultStatus::Ok);
    assert!(!process(&record(&v), true).plan_limit);
    // Serialised only when set, so earlier results read the same.
    let p = serde_json::to_value(process(&record(&base()), true)).unwrap();
    assert!(p.get("planLimit").is_none());
}
