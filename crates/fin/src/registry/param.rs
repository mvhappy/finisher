//! The `param` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `param` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::caption::out as s;
use crate::commands::track;
use crate::registry::{Command, edit, one_of, schema_of};
use crate::registry_rpcs::{Row, row};
use crate::registry_rpcs_edit::{TX, op};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 740;

pub const COMMANDS: &[Command] = &[edit::<s::ParamSet>(
    740,
    "param.set",
    "param",
    "<i> <path> (<value>|--reset)",
    "set an item setting (fin schema param --scope item; effects.<fx>.<p>, slots.<id>)",
    || one_of(schema_of::<track::SetArgs>("param.set"), "value", "reset"),
)];

pub const ROWS: &[Row] = &[row!("param.set", op!("param.set"), TX)];
