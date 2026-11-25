//! The composable commands' registry entries: `asset.add`, `clip.*` (4B) and the 4C edits (plan
//! 4C Task 23), listed after the `try` commands in [`crate::registry::commands`].

use crate::commands::item::out as i;
use crate::commands::{bin, marker, timeline, track};
use crate::registry::{Command, edit, one_of, schema_of};

pub const EDIT_COMMANDS: &[Command] = &[
    edit::<i::TimelineAdd>(
        600,
        "timeline.add",
        "timeline",
        "--name <s> [--rate <fps>] [--resolution <WxH>]",
        "add a timeline; binds $timeline",
        || schema_of::<timeline::AddArgs>("timeline.add"),
    ),
    edit::<i::TimelineSet>(
        610,
        "timeline.set",
        "timeline",
        "<tl> <name|resolution|rate> (<value>|--reset)",
        "set a timeline setting",
        || {
            one_of(
                schema_of::<track::SetArgs>("timeline.set"),
                "value",
                "reset",
            )
        },
    ),
    edit::<i::TimelineRemove>(
        620,
        "timeline.remove",
        "timeline",
        "<tl>",
        "remove a timeline with everything on it",
        || schema_of::<timeline::RemoveArgs>("timeline.remove"),
    ),
    edit::<i::MarkerAdd>(
        630,
        "marker.add",
        "marker",
        "--at <time> --label <s> [--dur <time>] [--color <#hex>]",
        "add a marker to --timeline (markers never ripple); binds $marker",
        || schema_of::<marker::AddArgs>("marker.add"),
    ),
    edit::<i::MarkerSet>(
        640,
        "marker.set",
        "marker",
        "<mN> <label|color|at|duration> (<value>|--reset)",
        "set a marker field",
        || one_of(schema_of::<track::SetArgs>("marker.set"), "value", "reset"),
    ),
    edit::<i::MarkerRemove>(
        650,
        "marker.remove",
        "marker",
        "<mN>",
        "remove a marker",
        || schema_of::<marker::RemoveArgs>("marker.remove"),
    ),
    edit::<i::BinAdd>(
        660,
        "bin.add",
        "bin",
        "--name <s> [--parent <bN>]",
        "add a bin; binds $bin",
        || schema_of::<bin::AddArgs>("bin.add"),
    ),
    edit::<i::BinMove>(
        670,
        "bin.move",
        "bin",
        "<bN> [--parent <bN>]",
        "move a bin (top level without --parent)",
        || schema_of::<bin::MoveArgs>("bin.move"),
    ),
    edit::<i::BinRemove>(
        680,
        "bin.remove",
        "bin",
        "<bN>",
        "remove an empty bin",
        || schema_of::<bin::RemoveArgs>("bin.remove"),
    ),
];
