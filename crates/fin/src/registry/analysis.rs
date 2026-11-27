//! The `analysis` commands (plan 8C Tasks 20a, 20b): each command's row, with its marks, and its RPC
//! row. A new `analysis` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::analysis as an;
use crate::registry::{Command, act, read, schema_of};
use crate::registry_output::output_of;
use crate::registry_rpcs::{NONE, P, Row, row, rpc};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 956;

pub const COMMANDS: &[Command] = &[
    Command {
        output: output_of::<an::out::AnalysisGetOutput>(),
        sample: "analysis get --asset a1 --cursor 0",
        ..read(
            956,
            "analysis.get",
            "analysis",
            "(--ref <ar:…> | --asset <a> [--kind <k>]) [--cursor <n>] [--max-bytes <n>] [--expect <hash>]",
            "one page of a cached artifact: cursor/nextCursor, firstWord/firstSegment/firstSilence, transcript",
            || schema_of::<an::GetArgs>("analysis.get"),
        )
    },
    Command {
        output: output_of::<an::out::AnalysisMarksOutput>(),
        sample: "analysis marks ar:transcript:0123456789abcdef --set words --from-ms 0 --to-ms 60000",
        ..read(
            957,
            "analysis.marks",
            "analysis",
            "<ar:…> --set <words|segments|silences|fillers> --from-ms <ms> --to-ms <ms> [--max-marks <n>]",
            "a transcript's marks in a window, thinned to --max-marks",
            || schema_of::<an::MarksArgs>("analysis.marks"),
        )
    },
    Command {
        output: output_of::<an::out::AnalysisStatusOutput>(),
        sample: "analysis status",
        ..read(
            958,
            "analysis.status",
            "analysis",
            "[--cache]",
            "what the project can read from the analysis cache; --cache: the cache's totals",
            || schema_of::<an::StatusArgs>("analysis.status"),
        )
    },
    Command {
        output: output_of::<an::out::AnalysisRunOutput>(),
        sample: "analysis run --clip c1 --language en --no-wait",
        // It submits jobs and may start model downloads: it mutates (D4), as `models.fetch`.
        ..act(
            959,
            "analysis.run",
            "analysis",
            "(--asset <a> | --clip <c> | --library <l> --fingerprint <fp>) [--kind <k>] [--language <tag>] [--analyzer <id>] [--params <json>] [--no-wait]",
            "make or find an artifact (default a transcript): ready at once when cached, else waits for its job (90 s, then WAIT_TIMEOUT naming it); --no-wait: the job",
            || schema_of::<an::RunArgs>("analysis.run"),
        )
    },
];

pub const ROWS: &[Row] = &[
    row!("analysis.get", rpc!("analysis.get"), P),
    row!(
        "analysis.marks",
        rpc!("analysis.marks"),
        &["projectId", "ref"]
    ),
    row!("analysis.status", rpc!("analysis.status"), NONE),
    row!(
        "analysis.run",
        rpc!("analysis.run", "analysis.runLibrary"),
        &[
            "projectId",
            "branch",
            "asset",
            "clip",
            "library",
            "fingerprint",
            "kind"
        ]
    ),
];
