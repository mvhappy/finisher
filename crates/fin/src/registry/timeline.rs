//! The `timeline` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `timeline` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::item::out as i;
use crate::commands::{timeline, track};
use crate::registry::{Command, Example, edit, one_of, schema_of};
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
    )
    .with_sample("timeline add --name Alt --rate 25 --resolution 1920x1080")
    .with_examples(&[Example {
        args: r#"{"name":"Cut 2","rate":"25","resolution":"1280x720"}"#,
        shell: "timeline|add|--name|Cut 2|--rate|25|--resolution|1280x720",
    }]),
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
    )
    .with_sample("timeline set tl1 name Main")
    .with_examples(&[
        Example {
            args: r#"{"path":"name","target":"tl2","value":"Alt 2"}"#,
            shell: "timeline|set|tl2|name|Alt 2",
        },
        Example {
            args: r#"{"path":"name","reset":true,"target":"tl2"}"#,
            shell: "timeline|set|tl2|name|--reset",
        },
    ]),
    edit::<i::TimelineRemove>(
        620,
        "timeline.remove",
        "timeline",
        "<tl>",
        "remove a timeline with everything on it",
        || schema_of::<timeline::RemoveArgs>("timeline.remove"),
    )
    .with_sample("timeline remove tl2")
    .with_examples(&[Example {
        args: r#"{"timeline":"tl2"}"#,
        shell: "timeline|remove|tl2",
    }]),
];

pub const ROWS: &[Row] = &[
    row!("timeline.add", op!("timeline.add"), TX),
    row!("timeline.set", op!("timeline.set"), TX),
    row!("timeline.remove", op!("timeline.remove"), TX),
];
