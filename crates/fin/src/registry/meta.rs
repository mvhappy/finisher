//! The `meta` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `meta` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::registry::{Command, none};
use crate::registry_output::{Output, output_of};
use crate::registry_rpcs::{NONE, Row, row, rpc};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 1670;

pub const COMMANDS: &[Command] = &[
    Command {
        ord: 1670,
        name: "help",
        group: "meta",
        args: "<group>",
        summary: "commands of a group with usage and input schemas",
        write: false,
        mutates: false,
        composable: false,
        schema: none,
        id: None,
        aliases: &[],
        marks: &[],
        output: output_of::<crate::commands::schema::out::HelpOutput>(),
        sample: "help clip",
        examples: &[],
    },
    Command {
        ord: 1680,
        name: "whoami",
        group: "meta",
        args: "",
        summary: "the principal this fin proves as (anonymous without a credential)",
        write: false,
        mutates: false,
        composable: false,
        schema: none,
        id: None,
        aliases: &[],
        marks: &[],
        output: output_of::<crate::commands::schema::out::WhoamiOutput>(),
        sample: "whoami",
        examples: &[],
    },
    Command {
        ord: 1690,
        name: "schema",
        group: "meta",
        args: "<cmd>",
        summary: "input JSON Schema of a command, e.g. clip.insert",
        write: false,
        mutates: false,
        composable: false,
        schema: none,
        id: None,
        aliases: &[],
        marks: &[],
        output: Output::Dynamic,
        sample: "schema clip.insert",
        examples: &[],
    },
    Command {
        ord: 1700,
        name: "schema.param",
        group: "meta",
        args: "[--scope <item|effect|track|timeline|marker|style|kind>] [--path <prefix>]",
        summary: "the settings registry: types, ranges, units, defaults",
        write: false,
        mutates: false,
        composable: false,
        schema: none,
        id: None,
        aliases: &[],
        marks: &[],
        output: Output::Untyped,
        sample: "schema param --scope style --path text.",
        examples: &[],
    },
];

pub const ROWS: &[Row] = &[
    row!("help", rpc!(), NONE),
    row!("whoami", rpc!(), NONE),
    row!("schema", rpc!(), NONE),
    row!("schema.param", rpc!(), NONE),
];
