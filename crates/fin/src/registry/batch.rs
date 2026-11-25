//! The `batch` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `batch` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::registry::{Command, Mark, batch_line};
use crate::registry_output::output_of;
use crate::registry_rpcs::{Row, row};
use crate::registry_rpcs_edit::TX;

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 1580;

pub const COMMANDS: &[Command] = &[
    // Task 4: a declarative edit list, planned like a batch, committed as one tx.
    Command {
        ord: 1580,
        name: "apply",
        group: "batch",
        args: "<spec.json>|-",
        summary: "{version:1, edits:[{cmd,args}], expect?:{rev}} as one tx; edit i binds $clip<i>; expect.rev refuses a moved head",
        write: true,
        mutates: true,
        composable: false,
        schema: crate::commands::apply::spec_schema,
        id: None,
        aliases: &[],
        marks: &[Mark::StdinPath("spec")],
        output: output_of::<crate::commands::edit::out::ApplyOutput>(),
        sample: "apply -",
        examples: &[],
    },
    Command {
        ord: 1660,
        name: "batch",
        group: "batch",
        args: "< JSONL {\"cmd\":\"clip.insert\",\"args\":{...}}",
        summary: "composable writes as one tx; line n binds $clipN, $trackN, …",
        write: true,
        mutates: true,
        composable: false,
        schema: batch_line,
        id: None,
        aliases: &[],
        marks: &[],
        output: output_of::<crate::commands::edit::out::BatchOutput>(),
        sample: "batch",
        examples: &[],
    },
];

pub const ROWS: &[Row] = &[
    // An apply with `expect` is told apart by its `expectRev`; one without is a batch's request.
    row!(
        "apply",
        &[crate::registry_rpcs::RpcUse {
            method: "tx.commit",
            matches: &[("expectRev", crate::registry_rpcs::Match::Present(true))],
        }],
        TX
    ),
    row!("batch", crate::registry_rpcs::rpc!("tx.commit"), TX),
];
