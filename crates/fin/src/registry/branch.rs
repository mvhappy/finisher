//! The `branch` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `branch` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::{branch, log};
use crate::registry::{Command, Mark, schema_of};
use crate::registry_output::output_of;
use crate::registry_rpcs::{Match, NONE, Row, row, rpc, rpc_if};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 160;

pub const COMMANDS: &[Command] = &[
    Command {
        ord: 160,
        name: "branch.new",
        group: "branch",
        args: "<name> [--from <b>[@<seq|checkpoint>]]",
        summary: "fork a branch (default: current branch at its head)",
        write: true,
        mutates: true,
        composable: false,
        schema: || schema_of::<branch::NewArgs>("branch.new"),
        id: None,
        aliases: &[],
        marks: &[],
        output: output_of::<branch::out::BranchNewOutput>(),
        sample: "branch new b --from main@3",
        examples: &[],
    },
    Command {
        ord: 170,
        name: "branch.ls",
        group: "branch",
        args: "[--all]",
        summary: "list branches (--all: archived too)",
        write: false,
        mutates: false,
        composable: false,
        schema: || schema_of::<branch::LsArgs>("branch.ls"),
        id: None,
        aliases: &[],
        marks: &[],
        output: output_of::<branch::out::BranchLsOutput>(),
        sample: "branch ls --all",
        examples: &[],
    },
    Command {
        ord: 180,
        name: "branch.rename",
        group: "branch",
        args: "<old> <new>",
        summary: "rename a branch",
        write: true,
        mutates: true,
        composable: false,
        schema: || schema_of::<branch::RenameArgs>("branch.rename"),
        id: None,
        aliases: &[],
        marks: &[],
        output: output_of::<log::out::RecordOutput>(),
        sample: "branch rename a b",
        examples: &[],
    },
    Command {
        ord: 190,
        name: "branch.archive",
        group: "branch",
        args: "<b> [--restore [--as <new>]]",
        summary: "archive a branch, or restore it",
        write: true,
        mutates: true,
        composable: false,
        schema: || schema_of::<branch::ArchiveArgs>("branch.archive"),
        id: None,
        aliases: &[],
        marks: &[],
        output: output_of::<log::out::RecordOutput>(),
        sample: "branch archive b --restore --as c",
        examples: &[],
    },
    Command {
        ord: 200,
        name: "branch.default",
        group: "branch",
        args: "[<b>|--clear]",
        summary: "show/set/clear the branch used without --branch",
        write: false,
        mutates: true,
        composable: false,
        schema: || schema_of::<branch::DefaultArgs>("branch.default"),
        id: None,
        aliases: &[],
        marks: &[Mark::PlansDryRun],
        output: output_of::<branch::out::BranchDefaultOutput>(),
        sample: "branch default --clear",
        examples: &[],
    },
];

pub const ROWS: &[Row] = &[
    row!(
        "branch.new",
        rpc!("branch.create"),
        &["projectId", "from", "name"]
    ),
    row!("branch.ls", rpc!("branch.list"), &["projectId", "all"]),
    row!(
        "branch.rename",
        rpc_if!("branch.set", "name" => Match::Present(true)),
        &["projectId", "branch", "name"]
    ),
    row!(
        "branch.archive",
        rpc_if!("branch.set", "archived" => Match::Present(true)),
        &["projectId", "branch", "archived"]
    ),
    row!("branch.default", rpc!(), NONE),
];
