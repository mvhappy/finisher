//! The `keyframe` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `keyframe` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::caption::out as s;
use crate::commands::keyframe;
use crate::registry::{Command, edit, schema_of};
use crate::registry_rpcs::{Row, row};
use crate::registry_rpcs_edit::{TX, op};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 750;

pub const COMMANDS: &[Command] = &[
    edit::<s::KeyframeSet>(
        750,
        "keyframe.set",
        "keyframe",
        "<i> <path> (--at <time> | --key <kfN> [--at <time>]) <value> [--interp hold|linear|ease|easeIn|easeOut|easeInOut|bezier:x1,y1,x2,y2]",
        "set a keyframe by time or id; --key with --at moves it (--at is item-relative; linear by default)",
        || schema_of::<keyframe::SetArgs>("keyframe.set"),
    ),
    edit::<s::KeyframeRemove>(
        760,
        "keyframe.remove",
        "keyframe",
        "<i> <path> (--at <time> | --key <kfN>)",
        "remove a keyframe by time or id",
        || schema_of::<keyframe::RemoveArgs>("keyframe.remove"),
    ),
];

pub const ROWS: &[Row] = &[
    row!("keyframe.set", op!("keyframe.set"), TX),
    row!("keyframe.remove", op!("keyframe.remove"), TX),
];
