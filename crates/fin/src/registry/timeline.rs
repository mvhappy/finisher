//! The `timeline` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `timeline` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::item::out as i;
use crate::commands::{timeline, track};
use crate::registry::{Command, edit, one_of, schema_of};
use crate::registry_rpcs::{Row, row};
use crate::registry_rpcs_edit::{TX, op};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 600;

pub const COMMANDS: &[Command] = &[
    edit::<i::TimelineAdd>(
        600,
        "timeline.add",
        "timeline",
        "--name <s> [--rate <fps>] [--resolution <WxH>]",
        "add a timeline; binds $timeline",
        || schema_of::<timeline::AddArgs>("timeline.add"),
    ),
    edit::<i::TimelineSet>(
        610,
        "timeline.set",
        "timeline",
        "<tl> <name|resolution|rate> (<value>|--reset)",
        "set a timeline setting",
        || {
            one_of(
                schema_of::<track::SetArgs>("timeline.set"),
                "value",
                "reset",
            )
        },
    ),
    edit::<i::TimelineRemove>(
        620,
        "timeline.remove",
        "timeline",
        "<tl>",
        "remove a timeline with everything on it",
        || schema_of::<timeline::RemoveArgs>("timeline.remove"),
    ),
];

pub const ROWS: &[Row] = &[
    row!("timeline.add", op!("timeline.add"), TX),
    row!("timeline.set", op!("timeline.set"), TX),
    row!("timeline.remove", op!("timeline.remove"), TX),
];
