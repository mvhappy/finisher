//! The store's `PROJECT_READ_ONLY` builders for the project's reasons, `CATCHING_UP` on a
//! differing seed and a failed lease check (spec §3.7, §3.10).

use fin_core::CoreError;
use serde_json::json;

use super::ReadOnlyReason;
use crate::StoreError;

/// `PROJECT_READ_ONLY` for `reason`.
pub(crate) fn read_only_error(project_id: &str, reason: ReadOnlyReason) -> StoreError {
    read_only_core(project_id, reason).into()
}

/// [`read_only_error`] as a [`CoreError`] (`details {reason, projectId}`).
pub(crate) fn read_only_core(project_id: &str, reason: ReadOnlyReason) -> CoreError {
    CoreError::new(
        "PROJECT_READ_ONLY",
        format!("the project is read-only ({})", reason.code()),
    )
    .with_details(json!({ "reason": reason, "projectId": project_id }))
    .with_fix(reason.fix())
}

/// `PROJECT_READ_ONLY` (`CATCHING_UP`) for a write to `branch`, or one that reads it as a
/// merge, pick, drop or fork source, while it rests on `seed`'s differing seed (#578, spec
/// §3.8): retryable until the rebuilt database is swapped in, unless that rebuild `failed`
/// (an error code), which only `fin project rebuild` clears.
pub(crate) fn catching_up_error(
    project_id: &str,
    branch: &str,
    seed: &str,
    failed: Option<&str>,
) -> StoreError {
    let reason = ReadOnlyReason::CatchingUp;
    let fix = match failed {
        Some(_) => "the rebuild of this branch's database from the log failed: run fin project rebuild (it takes no snapshot)".to_string(),
        None => "wait: the project database is being rebuilt from the log, as a folder snapshot it was seeded from differs from it; the branch is writable again once the rebuilt database is in place".to_string(),
    };
    let mut details = json!({
        "reason": reason, "projectId": project_id, "branch": branch, "seedBranch": seed,
    });
    if let Some(code) = failed {
        details["seedRebuildFailed"] = json!(code);
    }
    CoreError::new(
        "PROJECT_READ_ONLY",
        format!(
            "branch {branch} is read-only ({}): the folder snapshot its state rests on differs from the log",
            reason.code()
        ),
    )
    .with_details(details)
    .with_fix(fix)
    .into()
}

/// `PROJECT_READ_ONLY` (`LEASE_LOST`) for a failed lease check `cause`.
pub(crate) fn lease_lost_error(project_id: &str, cause: &CoreError) -> StoreError {
    let reason = ReadOnlyReason::LeaseLost;
    CoreError::new(
        "PROJECT_READ_ONLY",
        format!(
            "the project is read-only ({}): {}",
            reason.code(),
            cause.message
        ),
    )
    .with_details(
        json!({ "reason": reason, "projectId": project_id, "cause": cause.details.get("cause") }),
    )
    .with_fix(reason.fix())
    .into()
}
