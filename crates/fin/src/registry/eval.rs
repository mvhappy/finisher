//! The `eval` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `eval` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::eval;
use crate::registry::{Command, Mark, read, schema_of};
use crate::registry_output::read_output_with_rev;
use crate::registry_rpcs::{Row, row, rpc};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 910;

pub const COMMANDS: &[Command] = &[
    Command {
        output: read_output_with_rev::<eval::out::EvalFrameOutput>(),
        marks: &[Mark::Sees],
        sample: "eval frame --at 2s",
        ..read(
            910,
            "eval.frame",
            "eval",
            "--at <time>",
            "frame plan at a time (server only; captions measured from pinned fonts)",
            || schema_of::<eval::FrameArgs>("eval.frame"),
        )
    },
    Command {
        output: read_output_with_rev::<eval::out::EvalAudioOutput>(),
        marks: &[Mark::Sees],
        sample: "eval audio --range 0..2s",
        ..read(
            920,
            "eval.audio",
            "eval",
            "--range <a..b>",
            "audio plan over a range (server only)",
            || schema_of::<eval::AudioArgs>("eval.audio"),
        )
    },
];

pub const ROWS: &[Row] = &[
    row!(
        "eval.frame",
        rpc!("eval.frame"),
        &["projectId", "branch", "timeline", "at"]
    ),
    row!(
        "eval.audio",
        rpc!("eval.audio"),
        &["projectId", "branch", "timeline", "from", "to"]
    ),
];
