//! Workflows' error codes (plan 8L Task 11, fc §3.9, §9): each row exists in the `plugins`
//! feature at its class and its details are typed.

use fin_errors::{Class, find};
use serde_json::json;

#[test]
fn workflow_codes_registered() {
    use Class::*;
    for (code, class) in [
        ("WORKFLOW_UNKNOWN", Validation),
        ("WORKFLOW_STEP_FAILED", Conflict),
        ("WORKFLOW_NOT_ENABLED", Unavailable),
        ("WORKFLOW_CHANGED", Unavailable),
    ] {
        let e = find(code).unwrap_or_else(|| panic!("{code} has no row"));
        assert_eq!(e.feature, "plugins", "{code}");
        assert_eq!(e.class, class, "{code}");
        assert!(!e.retired, "{code}");
        assert!(!e.open, "{code}");
    }
}

#[test]
fn workflow_details_are_typed() {
    let ok = |code: &str, v: serde_json::Value| {
        (find(code).unwrap().check)(&v).unwrap_or_else(|m| panic!("{code} {v}: {m}"));
    };
    let bad = |code: &str, v: serde_json::Value| {
        assert!(
            (find(code).unwrap().check)(&v).is_err(),
            "{code} accepted {v}"
        );
    };

    ok("WORKFLOW_UNKNOWN", json!({}));
    ok("WORKFLOW_UNKNOWN", json!({ "id": "@acme/tools:auto" }));
    ok("WORKFLOW_UNKNOWN", json!({ "workflow": "auto" }));
    bad("WORKFLOW_UNKNOWN", json!({ "unknown": 1 }));

    ok(
        "WORKFLOW_STEP_FAILED",
        json!({ "step": 2, "code": "APPROVAL_REQUIRED" }),
    );
    ok(
        "WORKFLOW_STEP_FAILED",
        json!({ "step": 0, "code": "CONFLICT", "run": "branch.new" }),
    );
    bad("WORKFLOW_STEP_FAILED", json!({ "step": 0 }));
    bad("WORKFLOW_STEP_FAILED", json!({ "code": "CONFLICT" }));
    bad(
        "WORKFLOW_STEP_FAILED",
        json!({ "step": "0", "code": "CONFLICT" }),
    );

    ok("WORKFLOW_NOT_ENABLED", json!({}));
    ok("WORKFLOW_NOT_ENABLED", json!({ "reason": "enabler" }));
    ok(
        "WORKFLOW_NOT_ENABLED",
        json!({ "id": "@acme/tools:auto", "project": "p1", "reason": "baseReach" }),
    );
    bad("WORKFLOW_NOT_ENABLED", json!({ "extra": true }));

    ok("WORKFLOW_CHANGED", json!({ "id": "@acme/tools:auto" }));
    ok(
        "WORKFLOW_CHANGED",
        json!({ "id": "@acme/tools:auto", "project": "p1" }),
    );
    bad("WORKFLOW_CHANGED", json!({}));
    bad(
        "WORKFLOW_CHANGED",
        json!({ "id": "@acme/tools:auto", "extra": 1 }),
    );
}
