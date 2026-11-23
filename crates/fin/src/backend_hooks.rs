//! `backend`'s test hooks: read only in builds with the `test-hooks` feature (fin's own tests),
//! never in a release build (5A Decision 37).

use std::path::Path;

use fin_core::CoreError;
use serde_json::json;

use crate::output::internal;

/// A test hook's value (`FIN_OFFLINE_SNAPSHOT`, `FIN_TEST_COMMIT_GATE`, …).
pub fn test_hook(name: &str) -> Option<std::ffi::OsString> {
    read_hook(cfg!(feature = "test-hooks"), name)
}

pub(super) fn read_hook(enabled: bool, name: &str) -> Option<std::ffi::OsString> {
    if !enabled {
        return None;
    }
    std::env::var_os(name).filter(|v| !v.is_empty())
}

/// Test hook: `FIN_TEST_COMMIT_GATE=<file>` makes a commit (or a server plan of one) create
/// `<file>.ready.<pid>` and wait until `<file>` exists, so a test can line up concurrent
/// writers on the same snapshot, or move the head under one.
pub const COMMIT_GATE_ENV: &str = "FIN_TEST_COMMIT_GATE";

/// Waits at the [`COMMIT_GATE_ENV`] gate when the hook is set.
pub(super) fn commit_gate() -> Result<(), CoreError> {
    let Some(gate) = test_hook(COMMIT_GATE_ENV) else {
        return Ok(());
    };
    let gate = Path::new(&gate);
    let ready = format!("{}.ready.{}", gate.display(), std::process::id());
    std::fs::write(&ready, b"")
        .map_err(|e| internal(format!("{COMMIT_GATE_ENV}: {e}"), json!({ "path": ready })))?;
    let deadline = std::time::Instant::now() + crate::client::TIMEOUT;
    while !gate.exists() {
        if std::time::Instant::now() > deadline {
            return Err(internal(
                format!("{COMMIT_GATE_ENV} never opened"),
                json!({ "path": gate.display().to_string() }),
            ));
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    Ok(())
}
