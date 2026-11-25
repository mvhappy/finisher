//! The `item` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `item` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::item;
use crate::commands::item::out as i;
use crate::registry::{Command, Example, edit, one_of, schema_of};
use crate::registry_rpcs::{Row, row};
use crate::registry_rpcs_edit::{TX, insert, op, op_or_alias};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 450;

pub const COMMANDS: &[Command] = &[
    edit::<i::ItemInsert>(
        450,
        "item.insert",
        "item",
        "--track <t> --at <time|after:i|end> --nested <tl> [--source-in <time, frames at the nested rate>] [--dur <time, frames at the track rate>] [--mode]",
        "place a nested timeline on a video track (overwrite by default); binds $nested",
        || schema_of::<item::InsertArgs>("item.insert"),
    )
    .with_sample("item insert --track t1 --at 0 --nested tl2 --source-in 2s --dur 3s")
    .with_examples(&[
        Example {
            args: r#"{"at":"end","dur":"2s","nested":"tl2","track":"t1"}"#,
            shell: "item|insert|--track|t1|--at|end|--nested|tl2|--dur|2s",
        },
        Example {
            args: r#"{"at":"1s","dur":"1s","mode":"ripple","nested":"tl2","sourceIn":"1s","track":"t1"}"#,
            shell: "item|insert|--track|t1|--at|1s|--nested|tl2|--source-in|1s|--dur|1s|--mode|ripple",
        },
    ]),
    edit::<i::ItemMove>(
        460,
        "item.move",
        "item",
        "<i> --to <time|after:i|end> [--track <t>] [--mode ripple|overwrite]",
        "move an item and its link group (ripple for clips, else overwrite)",
        || schema_of::<item::MoveArgs>("item.move"),
    )
    .with_sample("item move c1 --to after:c2 --track t3 --mode overwrite")
    .with_examples(&[
        Example {
            args: r#"{"item":"g1","to":"end"}"#,
            shell: "item|move|g1|--to|end",
        },
        Example {
            args: r#"{"item":"c5","mode":"overwrite","to":"3s","track":"t3"}"#,
            shell: "item|move|c5|--to|3s|--track|t3|--mode|overwrite",
        },
    ]),
    edit::<i::ItemSplit>(
        470,
        "item.split",
        "item",
        "<i> --at <time>",
        "cut an item (and linked members under the time) in two; binds $split",
        || schema_of::<item::SplitArgs>("item.split"),
    )
    .with_sample("item split c1 --at 2s")
    .with_examples(&[
        Example {
            args: r#"{"at":"2s","item":"c1"}"#,
            shell: "item|split|c1|--at|2s",
        },
    ]),
    edit::<i::ItemDelete>(
        480,
        "item.delete",
        "item",
        "<i> [--mode ripple|lift]",
        "delete an item and its link group (ripple for clips, else lift)",
        || schema_of::<item::DeleteArgs>("item.delete"),
    )
    .with_sample("item delete c1 --mode lift")
    .with_examples(&[
        Example {
            args: r#"{"item":"img1","mode":"lift"}"#,
            shell: "item|delete|img1|--mode|lift",
        },
    ]),
    edit::<i::ItemTrim>(
        490,
        "item.trim",
        "item",
        "<i> (--start <±time>|--end <±time>) [--mode ripple|roll|overwrite]",
        "move one edge; echoes edgePosition (ripple for clips, else overwrite)",
        || one_of(schema_of::<item::TrimArgs>("item.trim"), "start", "end"),
    )
    .with_sample("item trim c1 --start -1s --mode roll")
    .with_examples(&[
        Example {
            args: r#"{"end":"-1s","item":"g1"}"#,
            shell: "item|trim|g1|--end|-1s",
        },
        Example {
            args: r#"{"item":"c2","mode":"overwrite","start":"+1s"}"#,
            shell: "item|trim|c2|--start|+1s|--mode|overwrite",
        },
    ]),
    edit::<i::ItemSlip>(
        500,
        "item.slip",
        "item",
        "<i> <±time>",
        "move the source under a clip by a signed delta (source seconds)",
        || schema_of::<item::DeltaArgs>("item.slip"),
    )
    .with_sample("item slip c1 -0.5s")
    .with_examples(&[
        Example {
            args: r#"{"delta":"+2s","item":"c2"}"#,
            shell: "item|slip|c2|+2s",
        },
    ]),
    edit::<i::ItemSlide>(
        510,
        "item.slide",
        "item",
        "<i> <±time>",
        "move an item between its neighbours, trimming them",
        || schema_of::<item::DeltaArgs>("item.slide"),
    )
    .with_sample("item slide c1 +f3")
    .with_examples(&[
        Example {
            args: r#"{"delta":"-1s","item":"g1"}"#,
            shell: "item|slide|g1|-1s",
        },
    ]),
    edit::<i::ItemLink>(
        520,
        "item.link",
        "item",
        "<i> <i>...",
        "make items one link group; binds $link",
        || schema_of::<item::LinkArgs>("item.link"),
    )
    .with_sample("item link c1 c2 c3")
    .with_examples(&[
        Example {
            args: r#"{"items":["img1","g1"]}"#,
            shell: "item|link|img1|g1",
        },
    ]),
    edit::<i::ItemUnlink>(
        530,
        "item.unlink",
        "item",
        "<i|lkN>",
        "dissolve a link group",
        || schema_of::<item::UnlinkArgs>("item.unlink"),
    )
    .with_sample("item unlink lk1")
    .with_examples(&[
        Example {
            args: r#"{"target":"lk1"}"#,
            shell: "item|unlink|lk1",
        },
    ]),
];

pub const ROWS: &[Row] = &[
    row!("item.insert", insert!("nested"), TX),
    row!("item.move", op!("item.move"), TX),
    row!("item.split", op!("item.split"), TX),
    row!(
        "item.delete",
        op_or_alias!("item.delete", "clip.delete"),
        TX
    ),
    row!("item.trim", op_or_alias!("item.trim", "clip.trim"), TX),
    row!("item.slip", op!("item.slip"), TX),
    row!("item.slide", op!("item.slide"), TX),
    row!("item.link", op!("item.link"), TX),
    row!("item.unlink", op!("item.unlink"), TX),
];
