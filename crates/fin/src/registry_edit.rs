//! The composable commands' registry entries: `asset.add`, `clip.*` (4B) and the 4C edits (plan
//! 4C Task 23), listed after the `try` commands in [`crate::registry::commands`].

use crate::commands::bin;
use crate::commands::item::out as i;
use crate::registry::{Command, edit, schema_of};

pub const EDIT_COMMANDS: &[Command] = &[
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
];
