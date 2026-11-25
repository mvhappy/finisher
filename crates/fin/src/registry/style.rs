//! The `style` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `style` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::caption::out as s;
use crate::commands::{project, style, track};
use crate::registry::{Command, Mark, edit, one_of, read, schema_of};
use crate::registry_output::read_output_of;
use crate::registry_rpcs::{Match, NONE, Row, RpcUse, row, rpc};
use crate::registry_rpcs_edit::{OP, TX, op};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 870;

pub const COMMANDS: &[Command] = &[
    edit::<s::StyleAdd>(
        870,
        "style.add",
        "style",
        "--name <s> [--from <preset:x|stN|@pub/pack:name>] [--set p=v]...",
        "add a caption style (a copy of a pack's with --from @pub/pack:name); binds $style",
        || schema_of::<style::AddArgs>("style.add"),
    ),
    edit::<s::StyleSet>(
        880,
        "style.set",
        "style",
        "<stN> <path> (<value>|--reset)",
        "set a style path (fin schema param --scope style)",
        || one_of(schema_of::<track::SetArgs>("style.set"), "value", "reset"),
    ),
    edit::<s::StyleRemove>(
        890,
        "style.remove",
        "style",
        "<stN>",
        "remove an unused style",
        || schema_of::<style::RemoveArgs>("style.remove"),
    ),
    Command {
        output: read_output_of::<s::StyleLsOutput>(),
        marks: &[Mark::Sees],
        ..read(
            900,
            "style.ls",
            "style",
            "",
            "presets and project styles: font key, pinned, size, users",
            || schema_of::<project::NoArgs>("style.ls"),
        )
    },
];

pub const ROWS: &[Row] = &[
    row!("style.add", op!("style.add"), TX),
    row!(
        "style.set",
        &[
            RpcUse {
                method: "tx.commit",
                matches: &[(OP, Match::Eq("style.set"))]
            },
            RpcUse {
                method: "tx.commit",
                matches: &[(OP, Match::Eq("style.setSafeArea"))]
            },
        ],
        TX
    ),
    row!("style.remove", op!("style.remove"), TX),
    row!("style.ls", rpc!(), NONE),
];
