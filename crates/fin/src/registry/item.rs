//! The `item` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `item` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::item;
use crate::commands::item::out as i;
use crate::registry::{Command, edit, one_of, schema_of};
use crate::registry_rpcs::{Row, row};
use crate::registry_rpcs_edit::{TX, insert, op, op_or_alias};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 450;

pub const COMMANDS: &[Command] = &[
    edit::<i::ItemInsert>(
        450,
        "item.insert",
        "item",
        "--track <t> --at <time|after:i|end> --nested <tl> [--source-in <time, frames at the nested rate>] [--dur <time, frames at the track rate>] [--mode]",
        "place a nested timeline on a video track (overwrite by default); binds $nested",
        || schema_of::<item::InsertArgs>("item.insert"),
    ),
    edit::<i::ItemMove>(
        460,
        "item.move",
        "item",
        "<i> --to <time|after:i|end> [--track <t>] [--mode ripple|overwrite]",
        "move an item and its link group (ripple for clips, else overwrite)",
        || schema_of::<item::MoveArgs>("item.move"),
    ),
    edit::<i::ItemSplit>(
        470,
        "item.split",
        "item",
        "<i> --at <time>",
        "cut an item (and linked members under the time) in two; binds $split",
        || schema_of::<item::SplitArgs>("item.split"),
    ),
    edit::<i::ItemDelete>(
        480,
        "item.delete",
        "item",
        "<i> [--mode ripple|lift]",
        "delete an item and its link group (ripple for clips, else lift)",
        || schema_of::<item::DeleteArgs>("item.delete"),
    ),
    edit::<i::ItemTrim>(
        490,
        "item.trim",
        "item",
        "<i> (--start <±time>|--end <±time>) [--mode ripple|roll|overwrite]",
        "move one edge; echoes edgePosition (ripple for clips, else overwrite)",
        || one_of(schema_of::<item::TrimArgs>("item.trim"), "start", "end"),
    ),
    edit::<i::ItemSlip>(
        500,
        "item.slip",
        "item",
        "<i> <±time>",
        "move the source under a clip by a signed delta (source seconds)",
        || schema_of::<item::DeltaArgs>("item.slip"),
    ),
    edit::<i::ItemSlide>(
        510,
        "item.slide",
        "item",
        "<i> <±time>",
        "move an item between its neighbours, trimming them",
        || schema_of::<item::DeltaArgs>("item.slide"),
    ),
    edit::<i::ItemLink>(
        520,
        "item.link",
        "item",
        "<i> <i>...",
        "make items one link group; binds $link",
        || schema_of::<item::LinkArgs>("item.link"),
    ),
    edit::<i::ItemUnlink>(
        530,
        "item.unlink",
        "item",
        "<i|lkN>",
        "dissolve a link group",
        || schema_of::<item::UnlinkArgs>("item.unlink"),
    ),
];

pub const ROWS: &[Row] = &[
    row!("item.insert", insert!("nested"), TX),
    row!("item.move", op!("item.move"), TX),
    row!("item.split", op!("item.split"), TX),
    row!(
        "item.delete",
        op_or_alias!("item.delete", "clip.delete"),
        TX
    ),
    row!("item.trim", op_or_alias!("item.trim", "clip.trim"), TX),
    row!("item.slip", op!("item.slip"), TX),
    row!("item.slide", op!("item.slide"), TX),
    row!("item.link", op!("item.link"), TX),
    row!("item.unlink", op!("item.unlink"), TX),
];
