//! The 7G commands' registry entries (plan 7G Task 1), listed after the agent commands and
//! before `batch` and `meta` in [`crate::registry::commands`]: `apply`, `asset update`,
//! `workspace ls|gc`, `note`, `context`, `budget` and `guide`. Each task adds its rows here (and
//! to `registry_agent_tests.rs`, which pins `write`, `mutates` and the global flags per row and
//! fails a row it does not list).

use crate::commands::asset_update::UpdateArgs;
use crate::commands::guide::GuideArgs;
use crate::commands::{context, note, workspace};
use crate::registry::{Command, Mark, schema_of};
use crate::registry_output::output_of;

pub const AGENT7G_COMMANDS: &[Command] = &[
    // Task 4: a declarative edit list, planned like a batch, committed as one tx.
    Command {
        ord: 1580,
        name: "apply",
        group: "batch",
        args: "<spec.json>|-",
        summary: "{version:1, edits:[{cmd,args}], expect?:{rev}} as one tx; edit i binds $clip<i>; expect.rev refuses a moved head",
        write: true,
        mutates: true,
        composable: false,
        schema: crate::commands::apply::spec_schema,
        id: None,
        aliases: &[],
        marks: &[Mark::StdinPath("spec")],
        output: output_of::<crate::commands::edit::out::ApplyOutput>(),
    },
    // Task 10: a project write a batch or apply line may hold (Decision 11, OD3).
    Command {
        ord: 1590,
        name: "asset.update",
        group: "asset",
        args: "<aN> <path>",
        summary: "point an asset at another file, same id (undo restores it); a workspace file is copied into assets/",
        write: true,
        mutates: true,
        composable: true,
        schema: || schema_of::<UpdateArgs>("asset.update"),
        id: None,
        aliases: &[],
        marks: &[Mark::Path("path")],
        output: output_of::<
            crate::commands::edit::out::WriteOutput<crate::commands::item::out::AssetUpdate>,
        >(),
    },
    // Task 11: the workspace's files (a read), and its gc (changes no project: not keyed, but
    // its own dry run lists what it would delete).
    Command {
        ord: 1600,
        name: "workspace.ls",
        group: "workspace",
        args: "[--session <id>|--all] [--registered|--unregistered]",
        summary: "workspace files: yours and shared/ by default; registered = placed and used by the edit",
        write: false,
        mutates: false,
        composable: false,
        schema: || schema_of::<workspace::LsArgs>("workspace.ls"),
        id: None,
        aliases: &[],
        marks: &[],
        output: output_of::<workspace::out::LsOutput>(),
    },
    Command {
        ord: 1610,
        name: "workspace.gc",
        group: "workspace",
        args: "[--session <id>] [--older <n>d|h|m] [--list <hash>]",
        summary: "delete what no edit needs (ended sessions' drafts, old looks, unused copies); a person sees and approves the list",
        write: false,
        mutates: true,
        composable: false,
        schema: || schema_of::<workspace::GcArgs>("workspace.gc"),
        id: None,
        aliases: &[],
        marks: &[Mark::PlansDryRun],
        output: output_of::<workspace::out::GcOutput>(),
    },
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
    },
    // Task 8: a read of the server's bundled topics (`agent.guide`).
    Command {
        ord: 1650,
        name: "guide",
        group: "agent",
        args: "[<topic>]",
        summary: "your role's skill topics (slug, summary); with a topic, its text",
        write: false,
        mutates: false,
        composable: false,
        schema: || schema_of::<GuideArgs>("guide"),
        id: None,
        aliases: &[],
        marks: &[],
        output: output_of::<crate::commands::agent::out::GuideOutput>(),
    },
];

#[cfg(test)]
#[path = "registry_agent_tests.rs"]
mod tests;
