//! The 4C settings, caption, style, eval and fonts commands' registry entries (plan 4C Task
//! 24), listed after the structural edits in [`crate::registry::commands`].

use crate::commands::{cache, diagnostics, fonts, project};
use crate::registry::{Command, act, edit, read, schema_of};
use crate::registry_output::{lines_of, output_of};

pub const SETTINGS_COMMANDS: &[Command] = &[
    // One row per line until the rows move (arch D54 Task 6).
    Command {
        output: output_of::<cache::out::CacheStatusOutput>(),
        ..read(
            940,
            "cache.status",
            "cache",
            "",
            "the server's media cache: size against its cap, entries, pins, by recipe (server only)",
            || schema_of::<project::NoArgs>("cache.status"),
        )
    },
    Command {
        output: output_of::<cache::out::CacheGcOutput>(),
        ..act(
            950,
            "cache.gc",
            "cache",
            "[--to <GiB>]",
            "evict unpinned media cache entries down to the cap or lower (human-only: the server refuses fin, HUMAN_ONLY exit 7)",
            || schema_of::<cache::GcArgs>("cache.gc"),
        )
    },
    Command {
        output: output_of::<fonts::out::FontsLsOutput>(),
        ..read(
            1020,
            "fonts.ls",
            "fonts",
            "[--catalog|--cached|--pinned] [--detail]",
            "catalog entries with cached/pinned flags; --pinned: this project's pins",
            || schema_of::<fonts::LsArgs>("fonts.ls"),
        )
    },
    Command {
        output: output_of::<fonts::out::FontsFetchOutput>(),
        ..act(
            1030,
            "fonts.fetch",
            "fonts",
            "<key|entry|sha256> | --pinned",
            "download now and wait (progress on stderr; FONT_FETCH_FAILED exit 5)",
            || schema_of::<fonts::FetchArgs>("fonts.fetch"),
        )
    },
    Command {
        output: output_of::<fonts::out::FontsStatusOutput>(),
        ..read(
            1040,
            "fonts.status",
            "fonts",
            "",
            "every font file's state on this server",
            || schema_of::<project::NoArgs>("fonts.status"),
        )
    },
    edit::<fonts::out::FontsPin>(
        1050,
        "fonts.pin",
        "fonts",
        "<family> [--weight <n>] [--italic] [--asset <aN>] [--fallback <n>]",
        "pin a catalog face (or a font asset's) by SHA-256",
        || schema_of::<fonts::PinArgs>("fonts.pin"),
    ),
    edit::<fonts::out::FontsRepin>(
        1060,
        "fonts.repin",
        "fonts",
        "<key> [--catalog-version <v>]",
        "move a catalog pin to this server's catalog file",
        || schema_of::<fonts::RepinArgs>("fonts.repin"),
    ),
    edit::<fonts::out::FontsUnpin>(
        1070,
        "fonts.unpin",
        "fonts",
        "<key>",
        "remove an unused pin (FONT_IN_USE lists users)",
        || schema_of::<fonts::UnpinArgs>("fonts.unpin"),
    ),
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
