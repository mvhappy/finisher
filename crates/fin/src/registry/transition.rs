//! The `transition` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `transition` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::item::out as i;
use crate::commands::transition;
use crate::registry::{Command, edit, schema_of};
use crate::registry_rpcs::{Row, row};
use crate::registry_rpcs_edit::{TX, op};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 540;

pub const COMMANDS: &[Command] = &[
    edit::<i::TransitionSet>(
        540,
        "transition.set",
        "transition",
        "--between <a> <b> --dur <time> [--kind dissolve|crossfade] [--curve linear|equalPower] [--no-linked]",
        "set the transition at a cut (and its link partners' cuts); binds $transition",
        || schema_of::<transition::SetArgs>("transition.set"),
    ),
    edit::<i::TransitionRemove>(
        550,
        "transition.remove",
        "transition",
        "<trN>",
        "take a transition off",
        || schema_of::<transition::RemoveArgs>("transition.remove"),
    ),
];

pub const ROWS: &[Row] = &[
    row!("transition.set", op!("transition.set"), TX),
    row!("transition.remove", op!("transition.remove"), TX),
];
