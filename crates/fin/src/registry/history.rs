//! The `history` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `history` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::{drop, history, log, project};
use crate::registry::{Command, Mark, read, schema_of};
use crate::registry_output::{output_of, read_output_of};
use crate::registry_rpcs::{PB, Row, row, rpc};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 210;

pub const COMMANDS: &[Command] = &[
    Command {
        ord: 210,
        name: "checkpoint",
        group: "history",
        args: "<name>",
        summary: "name the branch head",
        write: true,
        mutates: true,
        composable: false,
        schema: || schema_of::<history::CheckpointArgs>("checkpoint"),
        id: None,
        aliases: &[],
        marks: &[],
        output: output_of::<log::out::RecordOutput>(),
        sample: "checkpoint cp",
        examples: &[],
    },
    Command {
        ord: 220,
        name: "undo",
        group: "history",
        args: "[--to <checkpoint>]",
        summary: "undo your last edit on this branch (every device), or all since a checkpoint",
        write: true,
        mutates: true,
        composable: false,
        schema: || schema_of::<history::UndoArgs>("undo"),
        id: None,
        aliases: &[],
        marks: &[],
        output: output_of::<log::out::UndoOutput>(),
        sample: "undo --to cp",
        examples: &[],
    },
    Command {
        ord: 230,
        name: "redo",
        group: "history",
        args: "",
        summary: "redo your last undo on this branch (every device)",
        write: true,
        mutates: true,
        composable: false,
        schema: || schema_of::<project::NoArgs>("redo"),
        id: None,
        aliases: &[],
        marks: &[],
        output: output_of::<log::out::RedoOutput>(),
        sample: "redo",
        examples: &[],
    },
    Command {
        ord: 240,
        name: "merge",
        group: "history",
        args: "<branch> [--into <b>] [--skip-conflicting] [--include <txId>…] [--up-to <seq>] [--conflicts-from <n>]",
        summary: "merge a branch (CONFLICT lists 20 conflicts; conflictsNext pages)",
        write: true,
        mutates: true,
        composable: false,
        schema: || schema_of::<history::MergeArgs>("merge"),
        id: None,
        aliases: &[],
        marks: &[],
        output: output_of::<log::out::MergeOutput>(),
        sample: "merge b --into main --skip-conflicting",
        examples: &[],
    },
    Command {
        ord: 250,
        name: "cherry-pick",
        group: "history",
        args: "<txId> [--into <b>]",
        summary: "copy one record onto a branch",
        write: true,
        mutates: true,
        composable: false,
        schema: || schema_of::<history::CherryPickArgs>("cherry-pick"),
        id: None,
        aliases: &[],
        marks: &[],
        output: output_of::<log::out::CherryPickOutput>(),
        sample: "cherry-pick tx1 --into b",
        examples: &[],
    },
    Command {
        ord: 260,
        name: "drop",
        group: "history",
        args: "<txId>… --from <b> [--into <b>] [--undo]",
        summary: "keep a rejected change out of every merge into a branch (--undo brings it back)",
        write: true,
        mutates: true,
        composable: false,
        schema: || schema_of::<drop::DropArgs>("drop"),
        id: None,
        aliases: &[],
        marks: &[],
        output: output_of::<log::out::DropOutput>(),
        sample: "drop tx1 tx2 --from b --into main",
        examples: &[],
    },
    Command {
        ord: 350,
        name: "revert",
        group: "history",
        args: "<mergeId>",
        summary: "undo a merge on the branch",
        write: true,
        mutates: true,
        composable: false,
        schema: || schema_of::<history::RevertArgs>("revert"),
        id: None,
        aliases: &[],
        marks: &[],
        output: output_of::<log::out::RevertOutput>(),
        sample: "revert m1",
        examples: &[],
    },
    Command {
        output: read_output_of::<log::out::LogOutput>(),
        marks: &[Mark::Sees],
        sample: "log --before 9 --limit 5",
        ..read(
            1170,
            "log",
            "history",
            "[<txId>] [--before <rev>] [--limit <n>]",
            "the branch's records, newest first (paged); one record's ops and changes",
            || schema_of::<log::LogArgs>("log"),
        )
    },
];

pub const ROWS: &[Row] = &[
    row!(
        "checkpoint",
        rpc!("history.checkpoint"),
        &["projectId", "branch", "name"]
    ),
    row!("undo", rpc!("history.undo"), &["projectId", "branch", "to"]),
    row!("redo", rpc!("history.redo"), &["projectId", "branch"]),
    row!(
        "merge",
        rpc!("history.merge"),
        &["projectId", "from", "into"]
    ),
    row!(
        "cherry-pick",
        rpc!("history.cherryPick"),
        &["projectId", "origin", "into"]
    ),
    row!(
        "drop",
        rpc!("history.drop"),
        &["projectId", "from", "into", "drops", "undrops"]
    ),
    row!(
        "revert",
        rpc!("history.revert"),
        &["projectId", "mergeId", "branch"]
    ),
    row!("log", rpc!("history.log"), PB),
];
