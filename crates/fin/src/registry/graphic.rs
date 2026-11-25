//! The `graphic` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `graphic` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::item::out as i;
use crate::commands::media;
use crate::registry::{Command, edit, schema_of};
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
)];

pub const ROWS: &[Row] = &[row!("graphic.insert", insert!("graphic"), TX)];
