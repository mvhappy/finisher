//! The `transition` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `transition` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::item::out as i;
use crate::commands::transition;
use crate::registry::{Command, Example, edit, schema_of};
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
    )
    .with_sample("transition set --between c1 c2 --dur 1s --kind dissolve --curve equalPower --no-linked")
    .with_examples(&[
        Example {
            args: r#"{"between":["c1","c2"],"curve":"equalPower","dur":"1s","noLinked":true}"#,
            shell: "transition|set|--between|c1|c2|--dur|1s|--curve|equalPower|--no-linked",
        },
        Example {
            args: r#"{"between":["c1","c2"],"dur":"1s","kind":"dissolve"}"#,
            shell: "transition|set|--between|c1|c2|--dur|1s|--kind|dissolve",
        },
        Example {
            args: r#"{"between":["c1","c2"],"dur":"1s","kind":"@acme/fx:wipe","set":["angle=45"]}"#,
            shell: "transition|set|--between|c1|c2|--dur|1s|--kind|@acme/fx:wipe|--set|angle=45",
        },
    ]),
    edit::<i::TransitionRemove>(
        550,
        "transition.remove",
        "transition",
        "<trN>",
        "take a transition off",
        || schema_of::<transition::RemoveArgs>("transition.remove"),
    )
    .with_sample("transition remove tr1")
    .with_examples(&[
        Example {
            args: r#"{"transition":"tr1"}"#,
            shell: "transition|remove|tr1",
        },
    ]),
];

pub const ROWS: &[Row] = &[
    row!("transition.set", op!("transition.set"), TX),
    row!("transition.remove", op!("transition.remove"), TX),
];
