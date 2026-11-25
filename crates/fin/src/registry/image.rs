//! The `image` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `image` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::item::out as i;
use crate::commands::media;
use crate::registry::{Command, edit, schema_of};
use crate::registry_rpcs::{Row, row};
use crate::registry_rpcs_edit::{TX, insert};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 430;

pub const COMMANDS: &[Command] = &[edit::<i::ImageInsert>(
    430,
    "image.insert",
    "image",
    "--track <t> --at <time|after:i|end> --asset <aN> --dur <time> [--mode overwrite|ripple]",
    "place an image/SVG (overwrite by default); binds $image",
    || schema_of::<media::ImageArgs>("image.insert"),
)];

pub const ROWS: &[Row] = &[row!("image.insert", insert!("image"), TX)];
