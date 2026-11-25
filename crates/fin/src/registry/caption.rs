//! The `caption` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `caption` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::caption;
use crate::commands::caption::out as s;
use crate::registry::{Command, Example, Mark, edit, one_of, schema_of};
use crate::registry_rpcs::{Row, row};
use crate::registry_rpcs_edit::{TX, insert, op};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 820;

pub const COMMANDS: &[Command] = &[
    Command {
        marks: &[Mark::Path("words"), Mark::Path("srt")],
        sample: "caption import --track t3 --srt s.srt --style preset:bold --at 2s",
        examples: &[
            Example {
                args: r#"{"at":"20s","style":"preset:bold","track":"t7","words":"{words}"}"#,
                shell: "caption|import|--track|t7|--words|{words}|--style|preset:bold|--at|20s",
            },
            Example {
                args: r#"{"srt":"{srt}","style":"preset:bold","track":"t7"}"#,
                shell: "caption|import|--track|t7|--srt|{srt}|--style|preset:bold",
            },
        ],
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
    )
    .with_sample("caption set-text cap1 Hello")
    .with_examples(&[
        Example {
            args: r#"{"item":"cap1","text":"w:3..w:9 stays"}"#,
            shell: "caption|set-text|cap1|w:3..w:9 stays",
        },
    ]),
    edit::<s::CaptionSplit>(
        840,
        "caption.split",
        "caption",
        "<capN> --word <n>",
        "cut a caption before word n (0-based); binds $cap",
        || schema_of::<caption::SplitArgs>("caption.split"),
    )
    .with_sample("caption split cap1 --word 2")
    .with_examples(&[
        Example {
            args: r#"{"item":"cap1","word":1}"#,
            shell: "caption|split|cap1|--word|1",
        },
    ]),
    edit::<s::CaptionMerge>(
        850,
        "caption.merge",
        "caption",
        "<capN> <capN>",
        "join two adjacent captions",
        || schema_of::<caption::MergeArgs>("caption.merge"),
    )
    .with_sample("caption merge cap1 cap2")
    .with_examples(&[
        Example {
            args: r#"{"item":"cap1","with":"cap2"}"#,
            shell: "caption|merge|cap1|cap2",
        },
    ]),
    edit::<s::CaptionStyle>(
        860,
        "caption.style",
        "caption",
        "<capN> <style> [--set p=v]... [--clear]",
        "restyle a caption; --set replaces its overrides, --clear drops them",
        || schema_of::<caption::StyleArgs>("caption.style"),
    )
    .with_sample("caption style cap1 st1 --set text.size=72px")
    .with_examples(&[
        Example {
            args: r#"{"clear":true,"item":"cap1","style":"preset:bold"}"#,
            shell: "caption|style|cap1|preset:bold|--clear",
        },
        Example {
            args: r#"{"item":"cap1","set":["text.size=40","text.italic=true"],"style":"preset:bold"}"#,
            shell: "caption|style|cap1|preset:bold|--set|text.size=40|--set|text.italic=true",
        },
    ]),
];

pub const ROWS: &[Row] = &[
    row!("caption.import", insert!("caption"), TX),
    row!("caption.set-text", op!("caption.setText"), TX),
    row!("caption.split", op!("caption.split"), TX),
    row!("caption.merge", op!("caption.merge"), TX),
    row!("caption.style", op!("caption.setStyle"), TX),
];
