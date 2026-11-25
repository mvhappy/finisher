//! The `caption` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `caption` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::caption;
use crate::commands::caption::out as s;
use crate::registry::{Command, Mark, edit, one_of, schema_of};
use crate::registry_rpcs::{Row, row};
use crate::registry_rpcs_edit::{TX, insert, op};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 820;

pub const COMMANDS: &[Command] = &[
    Command {
        marks: &[Mark::Path("words"), Mark::Path("srt")],
        ..edit::<s::CaptionImport>(
            820,
            "caption.import",
            "caption",
            "--track <t> (--words <file.json>|--srt <file>) --style <s> [--at <time>]",
            "import timed words or SRT as caption blocks in one tx; binds $cap1..; echoes SRT warnings",
            || {
                one_of(
                    schema_of::<caption::ImportArgs>("caption.import"),
                    "words",
                    "srt",
                )
            },
        )
    },
    edit::<s::CaptionSetText>(
        830,
        "caption.set-text",
        "caption",
        "<capN> <text>",
        "replace a caption's text (words re-timed)",
        || schema_of::<caption::SetTextArgs>("caption.set-text"),
    ),
    edit::<s::CaptionSplit>(
        840,
        "caption.split",
        "caption",
        "<capN> --word <n>",
        "cut a caption before word n (0-based); binds $cap",
        || schema_of::<caption::SplitArgs>("caption.split"),
    ),
    edit::<s::CaptionMerge>(
        850,
        "caption.merge",
        "caption",
        "<capN> <capN>",
        "join two adjacent captions",
        || schema_of::<caption::MergeArgs>("caption.merge"),
    ),
    edit::<s::CaptionStyle>(
        860,
        "caption.style",
        "caption",
        "<capN> <style> [--set p=v]... [--clear]",
        "restyle a caption; --set replaces its overrides, --clear drops them",
        || schema_of::<caption::StyleArgs>("caption.style"),
    ),
];

pub const ROWS: &[Row] = &[
    row!("caption.import", insert!("caption"), TX),
    row!("caption.set-text", op!("caption.setText"), TX),
    row!("caption.split", op!("caption.split"), TX),
    row!("caption.merge", op!("caption.merge"), TX),
    row!("caption.style", op!("caption.setStyle"), TX),
];
