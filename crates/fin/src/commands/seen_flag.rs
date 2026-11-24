//! `--seen-rev <rev>` (arch D41, #303; plan `2026-11-23-arch-seen-rev.md` Task 8 point 3): the
//! rev a person's write says its author last read on the branch, for one command, in place of
//! the cursor `fin` keeps in `fin-config.json` (a stateless script's). It is judged at the
//! generation of the snapshot the write was planned from, and the file cursor is left as it is.
//! Under an agent or MCP credential it is ignored: the server keeps that cursor and stamps it.
//!
//! The flag is flattened into `crate::Cli` beside `Globals` (whose file is at its cap) and read
//! by the write path through [`get`]. Only a command that sends `tx.commit` takes it
//! ([`check`]): a composable write, `batch` and `apply`. A history record (undo, merge, …) is
//! judged over its whole span by the server and carries no `seenRev`.

use std::sync::OnceLock;

use clap::Args;
use fin_core::CoreError;
use serde_json::json;

use crate::output::usage;
use crate::registry;

#[derive(Debug, Clone, Copy, Default, Args)]
pub struct SeenFlag {
    /// The rev this write's author last read on the branch, in place of the cursor fin keeps
    /// (fin-config.json), for this command only; a write is refused when another author
    /// changed what it touches since. A person's edits, batch and apply only.
    #[arg(long = "seen-rev", global = true, value_name = "rev")]
    pub seen_rev: Option<u64>,
}

static FLAG: OnceLock<Option<u64>> = OnceLock::new();

/// The run's `--seen-rev`, once [`check`]ed (set once per process).
pub fn set(flag: SeenFlag) {
    let _ = FLAG.set(flag.seen_rev);
}

/// The run's `--seen-rev`, if given.
pub fn get() -> Option<u64> {
    FLAG.get().copied().flatten()
}

/// Whether the command named `name` sends a `tx.commit` the flag applies to.
pub fn takes_seen_rev(name: &str) -> bool {
    matches!(name, "batch" | "apply") || registry::find(name).is_some_and(|c| c.composable)
}

/// `USAGE`: `--seen-rev` given where nothing would judge it: offline (no server), or a server
/// that does not announce `tx.seenRev`.
pub fn unjudged(offline: bool) -> CoreError {
    if offline {
        return usage(
            "--seen-rev needs the Finisher server: offline, nothing judges what was read",
            json!({ "flag": "seen-rev", "offline": true }),
            "leave --seen-rev out offline, or run the edit with the server running",
        );
    }
    usage(
        "this server does not judge --seen-rev: the write would go unchecked",
        json!({ "flag": "seen-rev", "feature": crate::seen::FEATURE }),
        "leave --seen-rev out, or update the Finisher server",
    )
}

/// `USAGE` when `--seen-rev` is given to a command that sends no `tx.commit`.
pub fn check(flag: &SeenFlag, name: Option<&str>) -> Result<(), CoreError> {
    let Some(name) = name.filter(|_| flag.seen_rev.is_some()) else {
        return Ok(());
    };
    if takes_seen_rev(name) {
        return Ok(());
    }
    let words = name.replace('.', " ");
    Err(usage(
        format!("fin {words} sends no edit the server judges by --seen-rev"),
        json!({ "command": name, "flag": "seen-rev" }),
        "give --seen-rev to an edit, fin batch or fin apply; reads and history commands take none",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_tx_commit_writes_take_the_flag() {
        let flag = SeenFlag { seen_rev: Some(3) };
        for name in ["clip.trim", "marker.add", "batch", "apply"] {
            assert!(check(&flag, Some(name)).is_ok(), "{name}");
        }
        for name in ["view", "undo", "merge", "render"] {
            let e = check(&flag, Some(name)).unwrap_err();
            assert_eq!(e.code, "USAGE", "{name}");
            assert_eq!(e.details["flag"], "seen-rev", "{name}");
        }
        assert!(check(&SeenFlag::default(), Some("view")).is_ok());
        assert!(check(&flag, None).is_ok());
    }
}
