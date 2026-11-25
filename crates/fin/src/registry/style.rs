//! The `style` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `style` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::caption::out as s;
use crate::commands::{project, style, track};
use crate::registry::{Command, Example, Mark, edit, one_of, read, schema_of};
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
    )
    .with_sample("style add --name Big --from preset:bold --set text.size=96px")
    .with_examples(&[
        Example {
            args: r#"{"from":"preset:bold","name":"Small"}"#,
            shell: "style|add|--name|Small|--from|preset:bold",
        },
        Example {
            args: r#"{"name":"Tall","set":["text.size=48"]}"#,
            shell: "style|add|--name|Tall|--set|text.size=48",
        },
    ]),
    edit::<s::StyleSet>(
        880,
        "style.set",
        "style",
        "<stN> <path> (<value>|--reset)",
        "set a style path (fin schema param --scope style)",
        || one_of(schema_of::<track::SetArgs>("style.set"), "value", "reset"),
    )
    .with_sample("style set st1 color #fff")
    .with_examples(&[
        Example {
            args: r#"{"path":"name","target":"st1","value":"Huge"}"#,
            shell: "style|set|st1|name|Huge",
        },
        Example {
            args: r#"{"path":"text.size","reset":true,"target":"st1"}"#,
            shell: "style|set|st1|text.size|--reset",
        },
    ]),
    edit::<s::StyleRemove>(
        890,
        "style.remove",
        "style",
        "<stN>",
        "remove an unused style",
        || schema_of::<style::RemoveArgs>("style.remove"),
    )
    .with_sample("style remove st1")
    .with_examples(&[Example {
        args: r#"{"style":"st1"}"#,
        shell: "style|remove|st1",
    }]),
    Command {
        output: read_output_of::<s::StyleLsOutput>(),
        marks: &[Mark::Sees],
        sample: "style ls",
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
