//! The `library` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `library` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::library as lib;
use crate::commands::library::RefArgs;
use crate::commands::library_set::SetArgs;
use crate::commands::{project, search};
use crate::registry::{Command, act, read, schema_of};
use crate::registry_output::output_of;
use crate::registry_rpcs::{NONE, Row, row, rpc};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 1400;

pub const COMMANDS: &[Command] = &[
    Command {
        output: output_of::<lib::out::LsOutput>(),
        sample: "library ls",
        ..read(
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
        sample: "library status raw",
        ..read(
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
        sample: "library scan raw --full --dir clips",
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
        sample: "library files raw clips --state present --kind video --limit 5 --cursor c1",
        ..read(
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
        sample: "library show raw clips/a.mov",
        ..read(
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
        sample: "library search interview --lib raw --min-duration 90s --since 2026-11-01",
        ..read(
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
        sample: "library set raw --name Footage --include *.mov --poll 300 --pause",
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
        sample: "search interview --kind video --limit 5",
        ..read(
            1470,
            "search",
            "library",
            "<query> [--lib <lib>]… [--kind <k>] [--min-duration <t>] [--since <date>] [--limit <n>] [--cursor <c>]",
            "fin library search: names and folders across libraries, ranked",
            || schema_of::<search::SearchArgs>("search"),
        )
    },
];

pub const ROWS: &[Row] = &[
    row!("library.ls", rpc!("library.list"), NONE),
    row!("library.status", rpc!("library.status"), &["id"]),
    row!(
        "library.scan",
        rpc!("library.scan"),
        &["id", "full", "dirs"]
    ),
    row!(
        "library.files",
        rpc!("library.files"),
        &["id", "dir", "state", "kind"]
    ),
    row!(
        "library.show",
        rpc!("library.file"),
        &["id", "path", "fileId"]
    ),
    row!(
        "library.search",
        rpc!("library.search"),
        &["query", "libraries"]
    ),
    row!("library.set", rpc!("library.set"), &["id"]),
    row!("search", rpc!("library.search"), &["query", "libraries"]),
];
