//! The `keyframe` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `keyframe` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::caption::out as s;
use crate::commands::keyframe;
use crate::registry::{Command, Example, edit, schema_of};
use crate::registry_rpcs::{Row, row};
use crate::registry_rpcs_edit::{TX, op};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 750;

pub const COMMANDS: &[Command] = &[
    edit::<s::KeyframeSet>(
        750,
        "keyframe.set",
        "keyframe",
        "<i> <path> (--at <time> | --key <kfN> [--at <time>]) <value> [--interp hold|linear|ease|easeIn|easeOut|easeInOut|bezier:x1,y1,x2,y2]",
        "set a keyframe by time or id; --key with --at moves it (--at is item-relative; linear by default)",
        || schema_of::<keyframe::SetArgs>("keyframe.set"),
    )
    .with_sample("keyframe set c1 opacity --at 1s 0.5 --interp easeOut")
    .with_examples(&[
        Example {
            args: r#"{"at":"1s","interp":"easeIn","item":"c1","path":"opacity","value":"0.25"}"#,
            shell: "keyframe|set|c1|opacity|--at|1s|0.25|--interp|easeIn",
        },
        Example {
            args: r#"{"at":"2s","item":"c1","key":"kf1","path":"opacity","value":"0.3"}"#,
            shell: "keyframe|set|c1|opacity|--key|kf1|--at|2s|0.3",
        },
    ]),
    edit::<s::KeyframeRemove>(
        760,
        "keyframe.remove",
        "keyframe",
        "<i> <path> (--at <time> | --key <kfN>)",
        "remove a keyframe by time or id",
        || schema_of::<keyframe::RemoveArgs>("keyframe.remove"),
    )
    .with_sample("keyframe remove c1 opacity --at 1s")
    .with_examples(&[
        Example {
            args: r#"{"at":"0","item":"c1","path":"opacity"}"#,
            shell: "keyframe|remove|c1|opacity|--at|0",
        },
        Example {
            args: r#"{"item":"c1","key":"kf1","path":"opacity"}"#,
            shell: "keyframe|remove|c1|opacity|--key|kf1",
        },
    ]),
];

pub const ROWS: &[Row] = &[
    row!("keyframe.set", op!("keyframe.set"), TX),
    row!("keyframe.remove", op!("keyframe.remove"), TX),
];
