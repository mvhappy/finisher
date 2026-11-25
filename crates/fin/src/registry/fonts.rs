//! The `fonts` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `fonts` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::{fonts, project};
use crate::registry::{Command, act, edit, read, schema_of};
use crate::registry_output::output_of;
use crate::registry_rpcs::{NONE, Row, row, rpc};
use crate::registry_rpcs_edit::{TX, op};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 1020;

pub const COMMANDS: &[Command] = &[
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
