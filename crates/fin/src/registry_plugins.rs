//! The 8A `plugin` and `registry` commands' registry entries (plan 8A Task 12c), listed after
//! the settings commands in [`crate::registry::commands`]. The human-only ones are listed too:
//! `fin` sends them and the server refuses them with `HUMAN_ONLY` (exit 7). Then the 5C-2 `job`
//! commands and `wait`, then the 7B `approval` and `agent` commands.

use crate::registry::Command;

pub const PLUGIN_COMMANDS: &[Command] = &[
    // One row per line until the rows move (arch D54 Task 6).
];

pub const JOB_COMMANDS: &[Command] = &[
    // One row per line until the rows move (arch D54 Task 6).
];

pub const APPROVAL_COMMANDS: &[Command] = &[
    // One row per line until the rows move (arch D54 Task 6).
];

pub const AGENT_COMMANDS: &[Command] = &[
    // One row per line until the rows move (arch D54 Task 6).
];
