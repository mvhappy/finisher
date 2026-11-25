//! The `bin` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `bin` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::item::out as i;
use crate::commands::{bin, inspect};
use crate::registry::{Command, Mark, edit, read, schema_of};
use crate::registry_output::read_output_of;
use crate::registry_rpcs::{PB, Row, row, rpc};
use crate::registry_rpcs_edit::{TX, op};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 660;

pub const COMMANDS: &[Command] = &[
    edit::<i::BinAdd>(
        660,
        "bin.add",
        "bin",
        "--name <s> [--parent <bN>]",
        "add a bin; binds $bin",
        || schema_of::<bin::AddArgs>("bin.add"),
    ),
    edit::<i::BinMove>(
        670,
        "bin.move",
        "bin",
        "<bN> [--parent <bN>]",
        "move a bin (top level without --parent)",
        || schema_of::<bin::MoveArgs>("bin.move"),
    ),
    edit::<i::BinRemove>(
        680,
        "bin.remove",
        "bin",
        "<bN>",
        "remove an empty bin",
        || schema_of::<bin::RemoveArgs>("bin.remove"),
    ),
    Command {
        output: read_output_of::<inspect::out::BinLsOutput>(),
        marks: &[Mark::Sees],
        ..read(
            1150,
            "bin.ls",
            "bin",
            "[--offset <n>] [--limit <n>]",
            "bins as a tree: id, name, parent, path, bins and assets held",
            || schema_of::<inspect::BinLsArgs>("bin.ls"),
        )
    },
];

pub const ROWS: &[Row] = &[
    row!("bin.add", op!("bin.add"), TX),
    row!("bin.move", op!("bin.move"), TX),
    row!("bin.remove", op!("bin.remove"), TX),
    row!("bin.ls", rpc!(), PB),
];
