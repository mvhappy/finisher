//! The `mask` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `mask` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::caption::out as s;
use crate::commands::{inspect, mask};
use crate::registry::{Command, Example, Mark, edit, read, schema_of};
use crate::registry_output::read_output_of;
use crate::registry_rpcs::{PB, Row, row, rpc};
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
    edit::<s::MaskAdd>(
        812,
        "mask.add",
        "mask",
        "<i> (--matte <aN> | --shape rect|ellipse [--center <x,y>] [--size <w,h>] \
         [--rotation <deg>] [--radius <r>] | --track <tN> [--channel alpha|luma]) \
         [--mode add|subtract|intersect] [--feather <px>] [--choke <px>] [--invert] [--index <n>]",
        "add a mask to an item's mask list (a matte, a shape or a track matte); binds $mk",
        || schema_of::<mask::AddArgs>("mask.add"),
    )
    .with_sample("mask add c1 --shape ellipse --center 0.5,0.4 --size 0.3,0.5 --feather 8")
    .with_examples(&[
        Example {
            args: r#"{"center":"0.5,0.4","feather":8,"item":"c1","shape":"ellipse","size":"0.3,0.5"}"#,
            shell: "mask|add|c1|--shape|ellipse|--center|0.5,0.4|--size|0.3,0.5|--feather|8",
        },
        Example {
            args: r#"{"channel":"luma","item":"c2","mode":"subtract","track":"t3"}"#,
            shell: "mask|add|c2|--track|t3|--channel|luma|--mode|subtract",
        },
        Example {
            args: r#"{"choke":-2,"index":0,"invert":true,"item":"c1","matte":"a2"}"#,
            shell: "mask|add|c1|--matte|a2|--choke|-2|--invert|--index|0",
        },
        Example {
            args: r#"{"item":"c1","radius":0.2,"rotation":15,"shape":"rect"}"#,
            shell: "mask|add|c1|--shape|rect|--rotation|15|--radius|0.2",
        },
    ]),
    edit::<s::MaskUpdate>(
        814,
        "mask.update",
        "mask",
        "<i> <mkN> (--matte <aN> | --shape rect|ellipse [...] | --track <tN> [--channel ...])",
        "give a mask list entry another source (its keyframes stay where the source has them)",
        || schema_of::<mask::UpdateArgs>("mask.update"),
    )
    .with_sample("mask update c1 mk1 --matte a4")
    .with_examples(&[
        Example {
            args: r#"{"item":"c1","mask":"mk1","matte":"a2"}"#,
            shell: "mask|update|c1|mk1|--matte|a2",
        },
        Example {
            args: r#"{"center":"0.5,0.5","item":"c1","mask":"mk1","radius":0.1,"rotation":-30,"shape":"rect","size":"0.5,0.25"}"#,
            shell: "mask|update|c1|mk1|--shape|rect|--center|0.5,0.5|--size|0.5,0.25|--rotation|-30|--radius|0.1",
        },
        Example {
            args: r#"{"channel":"alpha","item":"c1","mask":"mk1","track":"t3"}"#,
            shell: "mask|update|c1|mk1|--track|t3|--channel|alpha",
        },
    ]),
    edit::<s::MaskMove>(
        816,
        "mask.move",
        "mask",
        "<i> <mkN> --index <n>",
        "move a mask list entry to another place in its item's list",
        || schema_of::<mask::MoveArgs>("mask.move"),
    )
    .with_sample("mask move c1 mk2 --index 0")
    .with_examples(&[Example {
        args: r#"{"index":0,"item":"c1","mask":"mk2"}"#,
        shell: "mask|move|c1|mk2|--index|0",
    }]),
    edit::<s::MaskDrop>(
        818,
        "mask.drop",
        "mask",
        "<i> <mkN>",
        "drop a mask list entry, with the keyframes of its params",
        || schema_of::<mask::DropArgs>("mask.drop"),
    )
    .with_sample("mask drop c1 mk1")
    .with_examples(&[Example {
        args: r#"{"item":"c1","mask":"mk1"}"#,
        shell: "mask|drop|c1|mk1",
    }]),
    Command {
        output: read_output_of::<inspect::out::MaskLsOutput>(),
        marks: &[Mark::Sees],
        sample: "mask ls c1 --offset 2 --limit 3",
        ..read(
            1165,
            "mask.ls",
            "mask",
            "[<i>] [--offset <n>] [--limit <n>]",
            "mask list entries, disabled too: item, id, index, source, mode, feather, choke",
            || schema_of::<inspect::MaskLsArgs>("mask.ls"),
        )
    },
];

pub const ROWS: &[Row] = &[
    row!("mask.set", op!("mask.set"), TX),
    row!("mask.remove", op!("mask.remove"), TX),
    row!("mask.add", op!("mask.add"), TX),
    row!("mask.update", op!("mask.update"), TX),
    row!("mask.move", op!("mask.move"), TX),
    row!("mask.drop", op!("mask.drop"), TX),
    row!("mask.ls", rpc!(), PB),
];
