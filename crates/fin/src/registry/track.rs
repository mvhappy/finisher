//! The `track` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `track` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::item::out as i;
use crate::commands::{inspect, track};
use crate::registry::{Command, Example, Mark, edit, one_of, read, schema_of};
use crate::registry_output::read_output_of;
use crate::registry_rpcs::{PB, Row, row, rpc};
use crate::registry_rpcs_edit::{TX, op};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 560;

pub const COMMANDS: &[Command] = &[
    edit::<i::TrackAdd>(
        560,
        "track.add",
        "track",
        "--kind video|audio|caption [--index <n>] [--name <s>]",
        "add a track to --timeline; binds $track",
        || schema_of::<track::AddArgs>("track.add"),
    )
    .with_sample("track add --kind audio --index 0 --name Music")
    .with_examples(&[
        Example {
            args: r#"{"index":1,"kind":"audio","name":"Music"}"#,
            shell: "track|add|--kind|audio|--index|1|--name|Music",
        },
        Example {
            args: r#"{"kind":"video","timeline":"tl2"}"#,
            shell: "track|add|--kind|video|--timeline|tl2",
        },
    ]),
    edit::<i::TrackRemove>(
        570,
        "track.remove",
        "track",
        "<t> [--with-items]",
        "remove a track (TRACK_NOT_EMPTY without --with-items)",
        || schema_of::<track::RemoveArgs>("track.remove"),
    )
    .with_sample("track remove t3 --with-items")
    .with_examples(&[
        Example {
            args: r#"{"track":"t4"}"#,
            shell: "track|remove|t4",
        },
        Example {
            args: r#"{"track":"t6","withItems":true}"#,
            shell: "track|remove|t6|--with-items",
        },
    ]),
    edit::<i::TrackMove>(
        580,
        "track.move",
        "track",
        "<t> --index <n>",
        "move a track in compositing order (bottom first)",
        || schema_of::<track::MoveArgs>("track.move"),
    )
    .with_sample("track move t3 --index 1")
    .with_examples(&[Example {
        args: r#"{"index":0,"track":"t4"}"#,
        shell: "track|move|t4|--index|0",
    }]),
    edit::<i::TrackSet>(
        590,
        "track.set",
        "track",
        "<t> <name|mute|solo|lock|gain> (<value>|--reset)",
        "set a track setting",
        || one_of(schema_of::<track::SetArgs>("track.set"), "value", "reset"),
    )
    .with_sample("track set t1 gain -6dB")
    .with_examples(&[
        Example {
            args: r#"{"path":"mute","target":"t1","value":true}"#,
            shell: "track|set|t1|mute|true",
        },
        Example {
            args: r#"{"path":"mute","reset":true,"target":"t1"}"#,
            shell: "track|set|t1|mute|--reset",
        },
    ]),
    Command {
        output: read_output_of::<inspect::out::TrackLsOutput>(),
        marks: &[Mark::Sees],
        sample: "track ls --offset 2 --limit 3",
        ..read(
            1130,
            "track.ls",
            "track",
            "[--offset <n>] [--limit <n>]",
            "tracks of --timeline (default all): id, name, kind, index, items, end, flags",
            || schema_of::<inspect::TrackLsArgs>("track.ls"),
        )
    },
];

pub const ROWS: &[Row] = &[
    row!("track.add", op!("track.add"), TX),
    row!("track.remove", op!("track.remove"), TX),
    row!("track.move", op!("track.move"), TX),
    row!("track.set", op!("track.set"), TX),
    row!("track.ls", rpc!(), PB),
];
