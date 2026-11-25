//! The `effect` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `effect` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::caption::out as s;
use crate::commands::{effect, inspect};
use crate::registry::{Command, Example, Mark, edit, read, schema_of};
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
    )
    .with_sample("effect add c1 blur --index 0 --set radius=4")
    .with_examples(&[
        Example {
            args: r#"{"index":0,"item":"c2","kind":"blur"}"#,
            shell: "effect|add|c2|blur|--index|0",
        },
        Example {
            args: r#"{"item":"c2","kind":"blur","set":["radius=4","enabled=true"]}"#,
            shell: "effect|add|c2|blur|--set|radius=4|--set|enabled=true",
        },
    ]),
    edit::<s::EffectRemove>(
        780,
        "effect.remove",
        "effect",
        "<i> <fxN>",
        "remove an effect",
        || schema_of::<effect::RemoveArgs>("effect.remove"),
    )
    .with_sample("effect remove c1 fx1")
    .with_examples(&[Example {
        args: r#"{"effect":"fx1","item":"c1"}"#,
        shell: "effect|remove|c1|fx1",
    }]),
    edit::<s::EffectMove>(
        790,
        "effect.move",
        "effect",
        "<i> <fxN> --index <n>",
        "reorder an item's effects",
        || schema_of::<effect::MoveArgs>("effect.move"),
    )
    .with_sample("effect move c1 fx1 --index 0")
    .with_examples(&[Example {
        args: r#"{"effect":"fx1","index":0,"item":"c1"}"#,
        shell: "effect|move|c1|fx1|--index|0",
    }]),
    Command {
        output: read_output_of::<inspect::out::EffectLsOutput>(),
        marks: &[Mark::Sees],
        sample: "effect ls c1 --offset 2 --limit 3",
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
