//! The `track` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `track` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::item::out as i;
use crate::commands::{inspect, track};
use crate::registry::{Command, Mark, edit, one_of, read, schema_of};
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
    ),
    edit::<i::TrackRemove>(
        570,
        "track.remove",
        "track",
        "<t> [--with-items]",
        "remove a track (TRACK_NOT_EMPTY without --with-items)",
        || schema_of::<track::RemoveArgs>("track.remove"),
    ),
    edit::<i::TrackMove>(
        580,
        "track.move",
        "track",
        "<t> --index <n>",
        "move a track in compositing order (bottom first)",
        || schema_of::<track::MoveArgs>("track.move"),
    ),
    edit::<i::TrackSet>(
        590,
        "track.set",
        "track",
        "<t> <name|mute|solo|lock|gain> (<value>|--reset)",
        "set a track setting",
        || one_of(schema_of::<track::SetArgs>("track.set"), "value", "reset"),
    ),
    Command {
        output: read_output_of::<inspect::out::TrackLsOutput>(),
        marks: &[Mark::Sees],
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
