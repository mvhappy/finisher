//! The `session` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `session` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::{context, note};
use crate::registry::{Command, schema_of};
use crate::registry_output::output_of;
use crate::registry_rpcs::{Match, NONE, Row, row, rpc, rpc_if};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 1620;

pub const COMMANDS: &[Command] = &[
    // Task 6: reads of the server's `agent.context` view.
    Command {
        ord: 1620,
        name: "context",
        group: "session",
        args: "",
        summary: "where you are: project, branch, session, budget, open cards, children, notes (<=800 tokens; a session takes no --branch)",
        write: false,
        mutates: false,
        composable: false,
        schema: || schema_of::<context::NoArgs>("context"),
        id: None,
        aliases: &[],
        marks: &[],
        output: output_of::<context::ContextOutput>(),
        sample: "context",
        examples: &[],
    },
    Command {
        ord: 1630,
        name: "budget",
        group: "session",
        args: "",
        summary: "budget left: tokens, money, wall clock, the run's model and tool calls",
        write: false,
        mutates: false,
        composable: false,
        schema: || schema_of::<context::NoArgs>("budget"),
        id: None,
        aliases: &[],
        marks: &[],
        output: output_of::<context::BudgetOutput>(),
        sample: "budget",
        examples: &[],
    },
    // Task 7: a note changes the session's own record, no project write: not keyed, no dry run.
    Command {
        ord: 1640,
        name: "note",
        group: "session",
        args: "<text>|-",
        summary: "keep a short note of your own (<=16 KiB; - reads stdin): shown by fin context",
        write: false,
        mutates: true,
        composable: false,
        schema: || schema_of::<note::NoteArgs>("note"),
        id: None,
        aliases: &[],
        marks: &[],
        output: output_of::<crate::commands::agent::out::NoteOutput>(),
        sample: "note tighten-the-intro",
        examples: &[],
    },
];

pub const ROWS: &[Row] = &[
    // 7G Task 6: one server view; `budget` asks for its part only.
    row!(
        "context",
        rpc_if!("agent.context", "only" => Match::Present(false)),
        NONE
    ),
    row!(
        "budget",
        rpc_if!("agent.context", "only" => Match::Eq("budget")),
        NONE
    ),
    // 7G Task 7: a session's own note.
    row!("note", rpc!("agent.note"), NONE),
];
