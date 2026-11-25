//! The `effect` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `effect` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::caption::out as s;
use crate::commands::{effect, inspect};
use crate::registry::{Command, Mark, edit, read, schema_of};
use crate::registry_output::read_output_of;
use crate::registry_rpcs::{PB, Row, row, rpc};
use crate::registry_rpcs_edit::{TX, op};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 770;

pub const COMMANDS: &[Command] = &[
    edit::<s::EffectAdd>(
        770,
        "effect.add",
        "effect",
        "<i> <colorAdjust|lut|blur|eq|compressor|gate|deEsser> [--index <n>] [--set p=v]...",
        "add an effect to an item; binds $fx",
        || schema_of::<effect::AddArgs>("effect.add"),
    ),
    edit::<s::EffectRemove>(
        780,
        "effect.remove",
        "effect",
        "<i> <fxN>",
        "remove an effect",
        || schema_of::<effect::RemoveArgs>("effect.remove"),
    ),
    edit::<s::EffectMove>(
        790,
        "effect.move",
        "effect",
        "<i> <fxN> --index <n>",
        "reorder an item's effects",
        || schema_of::<effect::MoveArgs>("effect.move"),
    ),
    Command {
        output: read_output_of::<inspect::out::EffectLsOutput>(),
        marks: &[Mark::Sees],
        ..read(
            1160,
            "effect.ls",
            "effect",
            "[<i>] [--offset <n>] [--limit <n>]",
            "stored effects, disabled too: item, id, kind, enabled, index, params",
            || schema_of::<inspect::EffectLsArgs>("effect.ls"),
        )
    },
];

pub const ROWS: &[Row] = &[
    row!("effect.add", op!("effect.add"), TX),
    row!("effect.remove", op!("effect.remove"), TX),
    row!("effect.move", op!("effect.move"), TX),
    row!("effect.ls", rpc!(), PB),
];
