//! The core command rows: `project`, `read`, `branch`, `history`, `review` and `try`, listed
//! first in [`crate::registry::commands`].

use crate::commands::{branch, try_cmd};
use crate::registry::{Command, schema_of};
use crate::registry_output::output_of;

pub const CORE_COMMANDS: &[Command] = &[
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
    },
];
