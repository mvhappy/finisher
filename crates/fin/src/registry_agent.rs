//! The 7G commands' registry entries (plan 7G Task 1), listed after the agent commands and
//! before `batch` and `meta` in [`crate::registry::commands`]: `apply`, `asset update`,
//! `workspace ls|gc`, `note`, `context`, `budget` and `guide`. Each task adds its rows here (and
//! to `tests/cli_7g_flags.rs`, which pins `write`, `mutates` and the global flags per row).

use crate::registry::Command;

pub const AGENT7G_COMMANDS: &[Command] = &[];
