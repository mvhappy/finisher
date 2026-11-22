//! The approval policy engine of one thread (Task 9S, §3.5 items 2 and 3): whether an action
//! asks, and who answers. Shaped after 0.167.0's source (`core/src/exec_policy.rs`,
//! `core/src/safety.rs`), not run signed in:
//!
//! - **`untrusted`** asks for every command (0.167.0 has no built-in known-safe list: a command
//!   no exec-policy rule matches prompts) and every patch.
//! - **`on-request`** (and a granular policy) asks for a command only when it needs more than the
//!   sandbox gives (`outsideWrite`, `network`) and the sandbox is not full access; for a patch,
//!   always under `read-only`, outside the cwd under `workspace-write`, never under full access.
//! - **`never`** never asks.
//!
//! Routing: a thread whose reviewer is `auto_review` (or the legacy `guardian_subagent`) with
//! `guardian_approval` on goes to the guardian, never the client ("permission requests are
//! routed directly to Guardian"); with the feature off the fake routes to the client and records
//! `guardianFallback` (UNOBSERVED(7E Task 0): what 0.167.0 does there; Finisher never sends it).

use serde_json::Value;

use super::script::Needs;

/// Who decides an action that asks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Route {
    /// Runs with no request and no review.
    Run,
    Guardian,
    User,
    /// The guardian's feature is off under `auto_review`: the client is asked (recorded).
    UserFallback,
}

fn policy_name(approval: &Value) -> &str {
    match approval {
        Value::String(s) => s.as_str(),
        // A granular policy is `on-request` for these decisions.
        Value::Object(_) => "on-request",
        _ => "on-request",
    }
}

pub fn command_asks(approval: &Value, sandbox: &str, needs: Needs) -> bool {
    match policy_name(approval) {
        "untrusted" => true,
        "never" => false,
        _ => {
            sandbox != "danger-full-access" && matches!(needs, Needs::OutsideWrite | Needs::Network)
        }
    }
}

pub fn patch_asks(approval: &Value, sandbox: &str, outside: bool) -> bool {
    match policy_name(approval) {
        "untrusted" => true,
        "never" => false,
        _ => match sandbox {
            "read-only" => true,
            "workspace-write" => outside,
            _ => false,
        },
    }
}

/// Who answers an action that `asks` on a thread with `reviewer`.
pub fn route(asks: bool, reviewer: &str, guardian_on: bool) -> Route {
    if !asks {
        return Route::Run;
    }
    match (reviewer, guardian_on) {
        ("auto_review" | "guardian_subagent", true) => Route::Guardian,
        ("auto_review" | "guardian_subagent", false) => Route::UserFallback,
        _ => Route::User,
    }
}

/// A patch writes outside `cwd` when a path climbs out (`..`) or is absolute and not under it,
/// compared by path components (`<cwd>x/…` is a sibling, not inside).
pub fn patch_outside(cwd: &str, changes: &[Value]) -> bool {
    let cwd = std::path::Path::new(cwd);
    changes.iter().any(|c| {
        let paths = [c["path"].as_str(), c["kind"]["move_path"].as_str()];
        paths.into_iter().flatten().any(|p| {
            let climbs = p.split(['/', '\\']).any(|seg| seg == "..");
            let path = std::path::Path::new(p);
            // A Windows absolute path (`C:\x`, `\\server\x`, `\x`) is absolute on every host
            // (Gitea #294: on a Unix host `Path` reads it as relative).
            let b = p.as_bytes();
            let windows_abs = (b.len() >= 3
                && b[0].is_ascii_alphabetic()
                && b[1] == b':'
                && (b[2] == b'\\' || b[2] == b'/'))
                || p.starts_with('\\');
            climbs || ((path.is_absolute() || windows_abs) && !path.starts_with(cwd))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_windows_absolute_path_is_outside_on_every_host() {
        // Gitea #294: `C:\x` and `\\server\x` were read as relative on a Unix host.
        for p in [
            "C:\\Windows\\x.txt",
            "c:/x.txt",
            "\\\\server\\share\\x",
            "\\x",
        ] {
            assert!(
                patch_outside("/w", &[json!({"path": p, "kind": {"type": "add"}})]),
                "{p}"
            );
        }
        assert!(!patch_outside(
            "/w",
            &[json!({"path": "notes.txt", "kind": {"type": "add"}})]
        ));
        assert!(!patch_outside(
            "/w",
            &[json!({"path": "/w/notes.txt", "kind": {"type": "add"}})]
        ));
        assert!(patch_outside(
            "/w",
            &[json!({"path": "a.txt", "kind": {"type": "update", "move_path": "..\\b.txt"}})]
        ));
    }
}
