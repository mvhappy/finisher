//! The `try` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `try` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::{branch, try_cmd};
use crate::registry::{Command, schema_of};
use crate::registry_output::output_of;
use crate::registry_rpcs::{Match, Row, row, rpc, rpc_if};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 360;

pub const COMMANDS: &[Command] = &[
    Command {
        ord: 360,
        name: "try",
        group: "try",
        args: "[name]",
        summary: "fork a try branch and switch to it",
        write: true,
        mutates: true,
        composable: false,
        schema: || schema_of::<try_cmd::NameArgs>("try"),
        id: None,
        aliases: &[],
        marks: &[],
        output: output_of::<branch::out::BranchNewOutput>(),
        sample: "try t",
        examples: &[],
    },
    Command {
        ord: 370,
        name: "try.keep",
        group: "try",
        args: "",
        summary: "merge the try branch back and switch back",
        write: true,
        mutates: true,
        composable: false,
        schema: || schema_of::<try_cmd::NoArgs>("try.keep"),
        id: None,
        aliases: &[],
        marks: &[],
        output: output_of::<branch::out::TryKeepOutput>(),
        sample: "try keep",
        examples: &[],
    },
    Command {
        ord: 380,
        name: "try.drop",
        group: "try",
        args: "",
        summary: "archive the try branch and switch back",
        write: true,
        mutates: true,
        composable: false,
        schema: || schema_of::<try_cmd::NoArgs>("try.drop"),
        id: None,
        aliases: &[],
        marks: &[],
        output: output_of::<branch::out::TryDropOutput>(),
        sample: "try drop",
        examples: &[],
    },
];

pub const ROWS: &[Row] = &[
    row!("try", rpc!("branch.create"), &["projectId", "from", "name"]),
    row!(
        "try.keep",
        rpc!("history.merge"),
        &["projectId", "from", "into"]
    ),
    row!(
        "try.drop",
        rpc_if!("branch.set", "archived" => Match::Is(true)),
        &["projectId", "branch", "archived"]
    ),
];
