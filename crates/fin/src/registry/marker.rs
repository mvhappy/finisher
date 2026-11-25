//! The `marker` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `marker` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::item::out as i;
use crate::commands::{marker, track};
use crate::registry::{Command, edit, one_of, schema_of};
use crate::registry_rpcs::{Row, row};
use crate::registry_rpcs_edit::{TX, op};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 630;

pub const COMMANDS: &[Command] = &[
    edit::<i::MarkerAdd>(
        630,
        "marker.add",
        "marker",
        "--at <time> --label <s> [--dur <time>] [--color <#hex>]",
        "add a marker to --timeline (markers never ripple); binds $marker",
        || schema_of::<marker::AddArgs>("marker.add"),
    ),
    edit::<i::MarkerSet>(
        640,
        "marker.set",
        "marker",
        "<mN> <label|color|at|duration> (<value>|--reset)",
        "set a marker field",
        || one_of(schema_of::<track::SetArgs>("marker.set"), "value", "reset"),
    ),
    edit::<i::MarkerRemove>(
        650,
        "marker.remove",
        "marker",
        "<mN>",
        "remove a marker",
        || schema_of::<marker::RemoveArgs>("marker.remove"),
    ),
];

pub const ROWS: &[Row] = &[
    row!("marker.add", op!("marker.add"), TX),
    row!("marker.set", op!("marker.set"), TX),
    row!("marker.remove", op!("marker.remove"), TX),
];
