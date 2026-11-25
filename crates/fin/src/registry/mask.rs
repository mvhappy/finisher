//! The `mask` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `mask` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::caption::out as s;
use crate::commands::mask;
use crate::registry::{Command, Example, edit, schema_of};
use crate::registry_rpcs::{Row, row};
use crate::registry_rpcs_edit::{TX, op};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 800;

pub const COMMANDS: &[Command] = &[
    edit::<s::MaskSet>(
        800,
        "mask.set",
        "mask",
        "<i> --matte <aN> [--feather <px>] [--choke <px>] [--invert]",
        "set or replace an item's mask (a matte asset's luma; keyframes on its params stay)",
        || schema_of::<mask::SetArgs>("mask.set"),
    )
    .with_sample("mask set c1 --matte a4 --feather 2 --choke -1 --invert")
    .with_examples(&[
        Example {
            args: r#"{"feather":2.5,"invert":true,"item":"c1","matte":"a2"}"#,
            shell: "mask|set|c1|--matte|a2|--feather|2.5|--invert",
        },
        Example {
            args: r#"{"choke":1,"item":"c2","matte":"a2"}"#,
            shell: "mask|set|c2|--matte|a2|--choke|1",
        },
    ]),
    edit::<s::MaskRemove>(
        810,
        "mask.remove",
        "mask",
        "<i>",
        "remove an item's mask, with the keyframes of its params",
        || schema_of::<mask::RemoveArgs>("mask.remove"),
    )
    .with_sample("mask remove c1")
    .with_examples(&[Example {
        args: r#"{"item":"c1"}"#,
        shell: "mask|remove|c1",
    }]),
];

pub const ROWS: &[Row] = &[
    row!("mask.set", op!("mask.set"), TX),
    row!("mask.remove", op!("mask.remove"), TX),
];
