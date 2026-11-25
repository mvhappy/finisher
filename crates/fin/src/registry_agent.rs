//! The 7G commands' registry entries (plan 7G Task 1), listed after the agent commands and
//! before `batch` and `meta` in [`crate::registry::commands`]: `apply`, `asset update`,
//! `workspace ls|gc`, `note`, `context`, `budget` and `guide`. Each task adds its rows here (and
//! to `registry_agent_tests.rs`, which pins `write`, `mutates` and the global flags per row and
//! fails a row it does not list).

use crate::registry::Command;

pub const AGENT7G_COMMANDS: &[Command] = &[
    // One row per line until the rows move (arch D54 Task 6).
];

#[cfg(test)]
#[path = "registry_agent_tests.rs"]
mod tests;
