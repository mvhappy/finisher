//! The `diagnostics` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `diagnostics` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::diagnostics;
use crate::registry::{Command, act, read, schema_of};
use crate::registry_output::{lines_of, output_of};
use crate::registry_rpcs::{NONE, Row, row, rpc};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 1080;

pub const COMMANDS: &[Command] = &[
    Command {
        output: output_of::<diagnostics::out::DiagnosticsShowOutput>(),
        sample: "diagnostics show",
        ..read(
            1080,
            "diagnostics.show",
            "diagnostics",
            "",
            "the consent and its basis, files, sizes, counts per kind, project flags, drops",
            || schema_of::<diagnostics::ShowArgs>("diagnostics.show"),
        )
    },
    Command {
        output: lines_of::<diagnostics::out::ExportLine>(),
        sample: "diagnostics export --since 2026-11-01 --project p1 --kind cli.command --limit 9 --as-upload training",
        ..read(
            1090,
            "diagnostics.export",
            "diagnostics",
            "[--since <date>] [--project <id>] [--kind <k>]... [--limit <n>] [--as-upload diagnostics|training]",
            "JSONL of the recorded entries, newest last (--as-upload: what an uploader would get); an error after some lines is the last line",
            || schema_of::<diagnostics::ExportArgs>("diagnostics.export"),
        )
    },
    Command {
        output: output_of::<diagnostics::out::DiagnosticsPurgeOutput>(),
        sample: "diagnostics purge --before 2026-11-01",
        ..act(
            1100,
            "diagnostics.purge",
            "diagnostics",
            "(--all|--project <id>|--before <date>)",
            "delete recorded entries (and their blobs); --all also deletes the key",
            || schema_of::<diagnostics::PurgeArgs>("diagnostics.purge"),
        )
    },
    Command {
        output: output_of::<diagnostics::out::DiagnosticsProjectOutput>(),
        sample: "diagnostics project never",
        ..act(
            1110,
            "diagnostics.project",
            "diagnostics",
            "never|default [--project <dir|id>]",
            "never: record nothing about the project (its entries are purged); default: follow settings",
            || schema_of::<diagnostics::ProjectArgs>("diagnostics.project"),
        )
    },
    Command {
        output: output_of::<diagnostics::out::ConsentState>(),
        sample: "diagnostics consent training off",
        ..act(
            1120,
            "diagnostics.consent",
            "diagnostics",
            "<diagnostics|training> <on|off|unset> (training: off|unset only)",
            "set what is recorded; opting in to training is a person's choice, not a command's",
            || schema_of::<diagnostics::ConsentArgs>("diagnostics.consent"),
        )
    },
];

pub const ROWS: &[Row] = &[
    row!("diagnostics.show", rpc!("diagnostics.status"), NONE),
    row!("diagnostics.export", rpc!("diagnostics.export"), NONE),
    row!(
        "diagnostics.purge",
        rpc!("diagnostics.purge"),
        &["selector"]
    ),
    row!(
        "diagnostics.project",
        rpc!("diagnostics.project"),
        &["projectId"]
    ),
    row!("diagnostics.consent", rpc!("diagnostics.consent"), NONE),
];
