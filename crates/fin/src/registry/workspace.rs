//! The `workspace` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `workspace` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::workspace;
use crate::registry::{Command, Mark, schema_of};
use crate::registry_output::output_of;
use crate::registry_rpcs::{P, Row, row, rpc};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 1600;

pub const COMMANDS: &[Command] = &[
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
        sample: "workspace ls --all",
        examples: &[],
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
        sample: "workspace gc --older 7d",
        examples: &[],
    },
];

pub const ROWS: &[Row] = &[
    // 7G Task 11: the workspace; a gc's card names its list.
    row!("workspace.ls", rpc!("workspace.list"), P),
    row!("workspace.gc", rpc!("workspace.gc"), &["projectId", "list"]),
];
