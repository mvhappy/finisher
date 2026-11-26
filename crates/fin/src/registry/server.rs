//! The `server` commands (U2 stage 2, spec 4 §4.9.2): each command's row, with its marks, and
//! its RPC row. A new `server` command is a row in both lists here; `pnpm regen` lists the
//! module in `index_gen.rs`.

use crate::commands::{project, server};
use crate::registry::{Command, act, schema_of};
use crate::registry_output::output_of;
use crate::registry_rpcs::{NONE, Row, row, rpc};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 955;

pub const COMMANDS: &[Command] = &[Command {
    output: output_of::<server::out::ResetIdOutput>(),
    sample: "server reset-id",
    ..act(
        955,
        "server.reset-id",
        "server",
        "",
        "renew this server data's id at the next start, a new device hash in every project (offline; SERVER_RUNNING exit 5 while finisherd runs); the environment then shows moved: a clone then runs finisherd env reset, the original machine finisherd env adopt",
        || schema_of::<project::NoArgs>("server.reset-id"),
    )
}];

pub const ROWS: &[Row] = &[row!("server.reset-id", rpc!(), NONE)];
