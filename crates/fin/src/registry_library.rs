//! The 5D `library` commands' registry entries (plan 5D Task 14), listed after the job commands
//! in [`crate::registry::commands`]. `fin library set` lists the human-only fields too: `fin`
//! sends them and the server refuses them with `HUMAN_ONLY` (exit 7).

use crate::commands::library::{self as lib, RefArgs};
use crate::commands::library_set::SetArgs;
use crate::commands::{project, search};
use crate::registry::{Command, schema_of};
use crate::registry_output::{Output, output_of};

const fn cmd(
    ord: u32,
    name: &'static str,
    group: &'static str,
    args: &'static str,
    summary: &'static str,
    schema: fn() -> serde_json::Value,
) -> Command {
    Command {
        ord,
        name,
        group,
        args,
        summary,
        write: false,
        mutates: false,
        composable: false,
        schema,
        id: None,
        aliases: &[],
        marks: &[],
        output: Output::Untyped,
    }
}

/// A command that is no project write but changes something (`mutates`, D4).
const fn act(
    ord: u32,
    name: &'static str,
    group: &'static str,
    args: &'static str,
    summary: &'static str,
    schema: fn() -> serde_json::Value,
) -> Command {
    Command {
        mutates: true,
        ..cmd(ord, name, group, args, summary, schema)
    }
}

pub const LIBRARY_COMMANDS: &[Command] = &[
    Command {
        output: output_of::<lib::out::LsOutput>(),
        ..cmd(
            1400,
            "library.ls",
            "library",
            "",
            "the server's libraries: state, counts, warnings",
            || schema_of::<project::NoArgs>("library.ls"),
        )
    },
    Command {
        output: output_of::<lib::out::StatusOutput>(),
        ..cmd(
            1410,
            "library.status",
            "library",
            "<lib>",
            "one library: scans running, stage progress, watch (a library is an id or a name)",
            || schema_of::<RefArgs>("library.status"),
        )
    },
    Command {
        output: output_of::<lib::out::ScanOutput>(),
        ..act(
            1420,
            "library.scan",
            "library",
            "<lib> [--full] [--dir <path>]…",
            "queue a scan and return its job (fin wait <job>); LIBRARY_PAUSED/OFFLINE say why",
            || schema_of::<lib::ScanArgs>("library.scan"),
        )
    },
    Command {
        output: output_of::<lib::out::FilesOutput>(),
        ..cmd(
            1430,
            "library.files",
            "library",
            "<lib> [<dir>] [--state <s>] [--kind <k>] [--limit <n>] [--cursor <c>]",
            "one folder's subfolders and files; next is the next page's cursor",
            || schema_of::<lib::FilesArgs>("library.files"),
        )
    },
    Command {
        output: output_of::<lib::out::ShowOutput>(),
        ..cmd(
            1440,
            "library.show",
            "library",
            "<lib> (<path> | --id <fileId>)",
            "one file with probe and stages; twins are PATH_AMBIGUOUS (use --id)",
            || schema_of::<lib::ShowArgs>("library.show"),
        )
    },
    Command {
        output: output_of::<lib::out::SearchOutput>(),
        ..cmd(
            1450,
            "library.search",
            "library",
            "[<query>] [--lib <lib>]… [--kind <k>] [--min-duration <t>] [--max-duration <t>] [--min-width <px>] [--min-height <px>] [--since <date>] [--state <s>] [--limit <n>] [--cursor <c>]",
            "names and folders across libraries, ranked; --cursor takes next",
            || schema_of::<search::SearchArgs>("library.search"),
        )
    },
    Command {
        output: output_of::<lib::out::SetOutput>(),
        ..act(
            1460,
            "library.set",
            "library",
            "<lib> [--name <n>] [--include <g>]… [--exclude <g>]… [--kinds all|<k>,…] [--poll demand|<s>] [--full daily|weekly|manual] [--pause|--resume]",
            "change a library's filters, kinds, schedule or pause (--hydrate, --bandwidth, --alias, --accept-*: human-only, HUMAN_ONLY exit 7)",
            || schema_of::<SetArgs>("library.set"),
        )
    },
    Command {
        output: output_of::<lib::out::SearchOutput>(),
        ..cmd(
            1470,
            "search",
            "library",
            "<query> [--lib <lib>]… [--kind <k>] [--min-duration <t>] [--since <date>] [--limit <n>] [--cursor <c>]",
            "fin library search: names and folders across libraries, ranked",
            || schema_of::<search::SearchArgs>("search"),
        )
    },
];
