//! The 5D `library` commands' registry entries (plan 5D Task 14), listed after the job commands
//! in [`crate::registry::commands`]. `fin library set` lists the human-only fields too: `fin`
//! sends them and the server refuses them with `HUMAN_ONLY` (exit 7).

use crate::registry::Command;

pub const LIBRARY_COMMANDS: &[Command] = &[
    // One row per line until the rows move (arch D54 Task 6).
];
