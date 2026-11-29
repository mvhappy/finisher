//! The `models` commands (plan 8C Task 20a): each command's row, with its marks, and its RPC
//! row. A new `models` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`. `models rm` and `models choose` are the console's only (human-only; 8C Task
//! 29: `fin` runs as `local` or an agent, which the choice refuses, so it has no command).

use crate::commands::analysis::{models, out};
use crate::commands::project;
use crate::registry::{Command, act, read, schema_of};
use crate::registry_output::output_of;
use crate::registry_rpcs::{NONE, Row, row, rpc};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 962;

pub const COMMANDS: &[Command] = &[
    Command {
        output: output_of::<out::ModelsOutput>(),
        sample: "models ls",
        ..read(
            962,
            "models.ls",
            "models",
            "",
            "models enabled plugins name: languages, size, licence, attribution, chosen, state on this server",
            || schema_of::<project::NoArgs>("models.ls"),
        )
    },
    Command {
        output: output_of::<out::ModelsOutput>(),
        sample: "models fetch parakeet-tdt-0.6b",
        ..act(
            964,
            "models.fetch",
            "models",
            "<model>…",
            "download models into the server; answers the list at once (fin models ls shows progress)",
            || schema_of::<models::FetchArgs>("models.fetch"),
        )
    },
];

pub const ROWS: &[Row] = &[
    row!("models.ls", rpc!("models.list"), NONE),
    row!("models.fetch", rpc!("models.fetch"), &["models"]),
];
