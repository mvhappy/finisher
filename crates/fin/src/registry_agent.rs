//! The 7G commands' registry entries (plan 7G Task 1), listed after the agent commands and
//! before `batch` and `meta` in [`crate::registry::commands`]: `apply`, `asset update`,
//! `workspace ls|gc`, `note`, `context`, `budget` and `guide`. Each task adds its rows here (and
//! to `registry_agent_tests.rs`, which pins `write`, `mutates` and the global flags per row and
//! fails a row it does not list).

use crate::commands::context;
use crate::registry::{Command, schema_of};

pub const AGENT7G_COMMANDS: &[Command] = &[
    // Task 6: reads of the server's `agent.context` view.
    Command {
        name: "context",
        group: "session",
        args: "",
        summary: "where you are: project, branch, session, budget, open cards, children, notes (<=800 tokens; a session takes no --branch)",
        write: false,
        mutates: false,
        schema: || schema_of::<context::NoArgs>("context"),
    },
    Command {
        name: "budget",
        group: "session",
        args: "",
        summary: "budget left: tokens, money, wall clock, the run's model and tool calls",
        write: false,
        mutates: false,
        schema: || schema_of::<context::NoArgs>("budget"),
    },
];

#[cfg(test)]
#[path = "registry_agent_tests.rs"]
mod tests;
