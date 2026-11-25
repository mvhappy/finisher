//! The `graphic` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `graphic` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::item::out as i;
use crate::commands::media;
use crate::registry::{Command, Example, edit, schema_of};
use crate::registry_rpcs::{Row, row};
use crate::registry_rpcs_edit::{TX, insert};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 440;

pub const COMMANDS: &[Command] = &[edit::<i::GraphicInsert>(
    440,
    "graphic.insert",
    "graphic",
    "--track <t> --at <time|after:i|end> --template <aN> [--dur <time>] [--slot id=value]... [--mode]",
    "place a Lottie template with slot values; binds $graphic",
    || schema_of::<media::GraphicArgs>("graphic.insert"),
)
    .with_sample("graphic insert --track t1 --at 0 --template a3 --slot title=Hi --slot tint=#fff")
    .with_examples(&[
        Example {
            args: r#"{"at":"end","slots":["title=Hi"],"template":"a4","track":"t6"}"#,
            shell: "graphic|insert|--track|t6|--at|end|--template|a4|--slot|title=Hi",
        },
        Example {
            args: r#"{"at":"end","dur":"2s","mode":"ripple","slots":["title=Hi","tint=#ff0000"],"template":"a4","track":"t6"}"#,
            shell: "graphic|insert|--track|t6|--at|end|--template|a4|--dur|2s|--mode|ripple|--slot|title=Hi|--slot|tint=#ff0000",
        },
    ])];

pub const ROWS: &[Row] = &[row!("graphic.insert", insert!("graphic"), TX)];
