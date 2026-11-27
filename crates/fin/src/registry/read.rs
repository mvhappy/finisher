//! The `read` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `read` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::{listen, look, render, view};
use crate::registry::{Command, Mark, schema_of};
use crate::registry_output::{output_of, read_output_of};
use crate::registry_rpcs::{P, PB, Row, row, rpc};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 110;

pub const COMMANDS: &[Command] = &[
    Command {
        ord: 110,
        name: "status",
        group: "read",
        args: "",
        summary: "summary: branch, head, lease, read-only, exports, branches, timelines, fonts, warnings (lists cut at 20, *Next names the ls)",
        write: false,
        mutates: false,
        composable: false,
        schema: || schema_of::<view::StatusArgs>("status"),
        id: None,
        aliases: &[],
        marks: &[Mark::Sees],
        output: read_output_of::<view::StatusOutput>(),
        sample: "status",
        examples: &[],
    },
    Command {
        ord: 120,
        name: "look",
        group: "read",
        args: "--at <t>[,<t>…] [--out <dir>] [--size WxH] [--no-wait]",
        summary: "PNG frames of a timeline at times (server only; layers left out are in skipped)",
        write: false,
        mutates: false,
        composable: false,
        schema: || schema_of::<look::LookArgs>("look"),
        id: None,
        aliases: &[],
        marks: &[Mark::Path("out"), Mark::Sees],
        output: read_output_of::<look::out::LookOutput>(),
        sample: "look --at 1s,f30 --size 960x540 --out looks --no-wait",
        examples: &[],
    },
    Command {
        ord: 130,
        name: "listen",
        group: "read",
        args: "[--from <t>] [--to <t>] [--json] [--no-wait]",
        summary: "loudness, peaks, clipping, silences and loudest moments of a range, per track and for the mix (server only)",
        write: false,
        mutates: false,
        composable: false,
        schema: || schema_of::<listen::ListenArgs>("listen"),
        id: None,
        aliases: &[],
        marks: &[Mark::Sees],
        output: read_output_of::<look::out::ListenOutput>(),
        sample: "listen --from 1s --to f90 --json --no-wait",
        examples: &[],
    },
    Command {
        ord: 140,
        name: "render",
        group: "read",
        args: "[--template <name>] [--from <t>] [--to <t>] [--out <file>] [--overwrite] [--qa] [--check] [--json] [--no-wait] | --list-templates",
        summary: "export a range to an MP4 through a format template, following the job (server only; Ctrl-C cancels)",
        write: false,
        mutates: true,
        composable: false,
        schema: || schema_of::<render::RenderArgs>("render"),
        id: None,
        aliases: &[],
        marks: &[Mark::ProjectPath("out"), Mark::PlansDryRun],
        output: output_of::<look::out::RenderOutput>(),
        sample: "render --template @acme/pack:reel --from 1s --to f90 --out a.mp4 --overwrite --qa --json",
        examples: &[],
    },
    Command {
        ord: 150,
        name: "view",
        group: "read",
        args: "[--track <t>] [--range <a..b>] [--budget <tokens> | --full] [--offset <n>] [--detail]",
        summary: "screenplay lines of every timeline (or --timeline's); default a 4000-token page (elided tail next), --budget fits",
        write: false,
        mutates: false,
        composable: false,
        schema: || schema_of::<view::ViewArgs>("view"),
        id: None,
        aliases: &[],
        marks: &[Mark::Sees],
        output: read_output_of::<look::out::ViewOutput>(),
        sample: "view --track t1 --range 1s.. --budget 200",
        examples: &[],
    },
];

pub const ROWS: &[Row] = &[
    row!("status", rpc!("project.status"), P),
    row!(
        "look",
        rpc!("media.look"),
        &["projectId", "branch", "timeline", "at"]
    ),
    row!(
        "listen",
        rpc!("media.listen"),
        &["projectId", "branch", "timeline", "from", "to"]
    ),
    // 6E Task 15: an export (`media.render`) and `--list-templates` (`media.templates`).
    row!(
        "render",
        rpc!("media.render", "media.templates"),
        &[
            "projectId",
            "branch",
            "timeline",
            "from",
            "to",
            "template",
            "out"
        ]
    ),
    row!("view", rpc!(), PB),
];
