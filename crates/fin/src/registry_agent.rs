//! The 7G commands' registry entries (plan 7G Task 1), listed after the agent commands and
//! before `batch` and `meta` in [`crate::registry::commands`]: `apply`, `asset update`,
//! `workspace ls|gc`, `note`, `context`, `budget` and `guide`. Each task adds its rows here (and
//! to `registry_agent_tests.rs`, which pins `write`, `mutates` and the global flags per row and
//! fails a row it does not list).

use crate::commands::guide::GuideArgs;
use crate::registry::{Command, schema_of};

pub const AGENT7G_COMMANDS: &[Command] = &[
    // Task 8: a read of the server's bundled topics (`agent.guide`).
    Command {
        name: "guide",
        group: "agent",
        args: "[<topic>]",
        summary: "your role's skill topics (slug, summary); with a topic, its text",
        write: false,
        mutates: false,
        composable: false,
        schema: || schema_of::<GuideArgs>("guide"),
    },
];

#[cfg(test)]
#[path = "registry_agent_tests.rs"]
mod tests;
