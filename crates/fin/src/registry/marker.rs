//! The `marker` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `marker` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::item::out as i;
use crate::commands::{marker, track};
use crate::registry::{Command, Example, edit, one_of, schema_of};
use crate::registry_rpcs::{Row, row};
use crate::registry_rpcs_edit::{TX, op};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 630;

pub const COMMANDS: &[Command] = &[
    edit::<i::MarkerAdd>(
        630,
        "marker.add",
        "marker",
        "--at <time> --label <s> [--dur <time>] [--color <#hex>]",
        "add a marker to --timeline (markers never ripple); binds $marker",
        || schema_of::<marker::AddArgs>("marker.add"),
    )
    .with_sample("marker add --at 2s --label drop --dur 1s --color #f00 --timeline tl2")
    .with_examples(&[
        Example {
            args: r##"{"at":"3s","color":"#ff0000","label":"beat"}"##,
            shell: "marker|add|--at|3s|--label|beat|--color|#ff0000",
        },
        Example {
            args: r#"{"at":"4s","dur":"1s","label":"end","timeline":"tl2"}"#,
            shell: "--timeline|tl2|marker|add|--at|4s|--label|end|--dur|1s",
        },
    ]),
    edit::<i::MarkerSet>(
        640,
        "marker.set",
        "marker",
        "<mN> <label|color|at|duration> (<value>|--reset)",
        "set a marker field",
        || one_of(schema_of::<track::SetArgs>("marker.set"), "value", "reset"),
    )
    .with_sample("marker set m1 label --reset")
    .with_examples(&[
        Example {
            args: r#"{"path":"label","target":"m1","value":"drop 2"}"#,
            shell: "marker|set|m1|label|drop 2",
        },
        Example {
            args: r#"{"path":"color","reset":true,"target":"m1"}"#,
            shell: "marker|set|m1|color|--reset",
        },
    ]),
    edit::<i::MarkerRemove>(
        650,
        "marker.remove",
        "marker",
        "<mN>",
        "remove a marker",
        || schema_of::<marker::RemoveArgs>("marker.remove"),
    )
    .with_sample("marker remove m1")
    .with_examples(&[Example {
        args: r#"{"marker":"m1"}"#,
        shell: "marker|remove|m1",
    }]),
];

pub const ROWS: &[Row] = &[
    row!("marker.add", op!("marker.add"), TX),
    row!("marker.set", op!("marker.set"), TX),
    row!("marker.remove", op!("marker.remove"), TX),
];
