//! The 4C settings, caption, style, eval and fonts commands' registry entries (plan 4C Task
//! 24), listed after the structural edits in [`crate::registry::commands`].

use crate::commands::diagnostics;
use crate::registry::{Command, act, read, schema_of};
use crate::registry_output::{lines_of, output_of};

pub const SETTINGS_COMMANDS: &[Command] = &[
    // One row per line until the rows move (arch D54 Task 6).
    Command {
        output: output_of::<diagnostics::out::DiagnosticsShowOutput>(),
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
