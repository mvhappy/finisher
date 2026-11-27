//! The `fonts` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `fonts` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::{fonts, project};
use crate::registry::{Command, Example, Mark, act, edit, read, schema_of};
use crate::registry_output::{output_of, read_output_of};
use crate::registry_rpcs::{NONE, Row, row, rpc};
use crate::registry_rpcs_edit::{TX, op};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 1020;

pub const COMMANDS: &[Command] = &[
    Command {
        output: read_output_of::<fonts::out::FontsLsOutput>(),
        marks: &[Mark::Sees],
        sample: "fonts ls --cached --detail",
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
        sample: "fonts fetch noto-sans",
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
        sample: "fonts status",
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
    )
    .with_sample("fonts pin Inter --weight 700 --italic --fallback 0")
    .with_examples(&[
        Example {
            args: r#"{"family":"Inter","italic":true,"weight":700}"#,
            shell: "fonts|pin|Inter|--weight|700|--italic",
        },
        Example {
            args: r#"{"asset":"a3","fallback":1}"#,
            shell: "fonts|pin|--asset|a3|--fallback|1",
        },
    ]),
    // A composable write whose answer may also be `unchanged` (#712).
    Command {
        output: output_of::<fonts::out::RepinOutput>(),
        ..edit::<fonts::out::FontsRepin>(
            1060,
            "fonts.repin",
            "fonts",
            "<key> [--catalog-version <v>]",
            "move a catalog pin to this server's catalog file",
            || schema_of::<fonts::RepinArgs>("fonts.repin"),
        )
    }
    .with_sample("fonts repin Inter|700|normal --catalog-version 2026.11.1")
    .with_examples(&[
        Example {
            args: r#"{"key":"inter-700"}"#,
            shell: "fonts|repin|inter-700",
        },
        Example {
            args: r#"{"catalogVersion":"2026.1","key":"inter-700"}"#,
            shell: "fonts|repin|inter-700|--catalog-version|2026.1",
        },
    ]),
    edit::<fonts::out::FontsUnpin>(
        1070,
        "fonts.unpin",
        "fonts",
        "<key>",
        "remove an unused pin (FONT_IN_USE lists users)",
        || schema_of::<fonts::UnpinArgs>("fonts.unpin"),
    )
    .with_sample("fonts unpin Inter|700|normal")
    .with_examples(&[Example {
        args: r#"{"key":"inter-700"}"#,
        shell: "fonts|unpin|inter-700",
    }]),
];

pub const ROWS: &[Row] = &[
    row!("fonts.ls", rpc!("fonts.catalog"), NONE),
    row!(
        "fonts.fetch",
        rpc!("fonts.fetch"),
        &["sha256", "entries", "keys", "pinned"]
    ),
    row!("fonts.status", rpc!("fonts.status"), NONE),
    row!("fonts.pin", op!("font.pin"), TX),
    row!("fonts.repin", op!("font.repin"), TX),
    row!("fonts.unpin", op!("font.unpin"), TX),
];
