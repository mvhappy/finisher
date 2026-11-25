//! The composable commands' registry entries: `asset.add`, `clip.*` (4B) and the 4C edits (plan
//! 4C Task 23), listed after the `try` commands in [`crate::registry::commands`].

use crate::commands::edit::out::{HashOutput, RelinkOutput, ReprobeOutput};
use crate::commands::item::out as i;
use crate::commands::{asset, bin, clip, item, marker, media, timeline, track, transition};
use crate::registry::{Command, Mark, edit, one_of, schema_of};
use crate::registry_output::output_of;

pub const EDIT_COMMANDS: &[Command] = &[
    Command {
        marks: &[Mark::Path("path")],
        ..edit::<i::AssetAdd>(
            390,
            "asset.add",
            "asset",
            "<path> [--matte]",
            "probe a file (media, image, SVG, dotLottie, font, LUT; a video as a matte) and add it; binds $asset",
            || schema_of::<asset::AddArgs>("asset.add"),
        )
    },
    edit::<i::ClipInsert>(
        400,
        "clip.insert",
        "clip",
        "--track <t> --at <time|after:cN|end> --asset <aN> [--in <time>] (--dur <time>|--out <time>) [--mode ripple|overwrite] [--no-audio] [--audio-track <t>]",
        "insert a clip (ripple by default) with its linked audio; binds $clip ($audio, $link)",
        || one_of(schema_of::<clip::InsertArgs>("clip.insert"), "dur", "out"),
    ),
    edit::<i::ClipTrim>(
        410,
        "clip.trim",
        "clip",
        "<cN> (--start <±time>|--end <±time>) [--mode ripple|roll|overwrite]",
        "move one edge by a signed delta (ripple by default); echoes edgePosition",
        || one_of(schema_of::<clip::TrimArgs>("clip.trim"), "start", "end"),
    ),
    edit::<i::ClipDelete>(
        420,
        "clip.delete",
        "clip",
        "<cN> [--mode ripple|lift]",
        "delete a clip (ripple closes the gap, lift leaves it)",
        || schema_of::<clip::DeleteArgs>("clip.delete"),
    ),
    edit::<i::ImageInsert>(
        430,
        "image.insert",
        "image",
        "--track <t> --at <time|after:i|end> --asset <aN> --dur <time> [--mode overwrite|ripple]",
        "place an image/SVG (overwrite by default); binds $image",
        || schema_of::<media::ImageArgs>("image.insert"),
    ),
    edit::<i::GraphicInsert>(
        440,
        "graphic.insert",
        "graphic",
        "--track <t> --at <time|after:i|end> --template <aN> [--dur <time>] [--slot id=value]... [--mode]",
        "place a Lottie template with slot values; binds $graphic",
        || schema_of::<media::GraphicArgs>("graphic.insert"),
    ),
    edit::<i::ItemInsert>(
        450,
        "item.insert",
        "item",
        "--track <t> --at <time|after:i|end> --nested <tl> [--source-in <time, frames at the nested rate>] [--dur <time, frames at the track rate>] [--mode]",
        "place a nested timeline on a video track (overwrite by default); binds $nested",
        || schema_of::<item::InsertArgs>("item.insert"),
    ),
    edit::<i::ItemMove>(
        460,
        "item.move",
        "item",
        "<i> --to <time|after:i|end> [--track <t>] [--mode ripple|overwrite]",
        "move an item and its link group (ripple for clips, else overwrite)",
        || schema_of::<item::MoveArgs>("item.move"),
    ),
    edit::<i::ItemSplit>(
        470,
        "item.split",
        "item",
        "<i> --at <time>",
        "cut an item (and linked members under the time) in two; binds $split",
        || schema_of::<item::SplitArgs>("item.split"),
    ),
    edit::<i::ItemDelete>(
        480,
        "item.delete",
        "item",
        "<i> [--mode ripple|lift]",
        "delete an item and its link group (ripple for clips, else lift)",
        || schema_of::<item::DeleteArgs>("item.delete"),
    ),
    edit::<i::ItemTrim>(
        490,
        "item.trim",
        "item",
        "<i> (--start <±time>|--end <±time>) [--mode ripple|roll|overwrite]",
        "move one edge; echoes edgePosition (ripple for clips, else overwrite)",
        || one_of(schema_of::<item::TrimArgs>("item.trim"), "start", "end"),
    ),
    edit::<i::ItemSlip>(
        500,
        "item.slip",
        "item",
        "<i> <±time>",
        "move the source under a clip by a signed delta (source seconds)",
        || schema_of::<item::DeltaArgs>("item.slip"),
    ),
    edit::<i::ItemSlide>(
        510,
        "item.slide",
        "item",
        "<i> <±time>",
        "move an item between its neighbours, trimming them",
        || schema_of::<item::DeltaArgs>("item.slide"),
    ),
    edit::<i::ItemLink>(
        520,
        "item.link",
        "item",
        "<i> <i>...",
        "make items one link group; binds $link",
        || schema_of::<item::LinkArgs>("item.link"),
    ),
    edit::<i::ItemUnlink>(
        530,
        "item.unlink",
        "item",
        "<i|lkN>",
        "dissolve a link group",
        || schema_of::<item::UnlinkArgs>("item.unlink"),
    ),
    edit::<i::TransitionSet>(
        540,
        "transition.set",
        "transition",
        "--between <a> <b> --dur <time> [--kind dissolve|crossfade] [--curve linear|equalPower] [--no-linked]",
        "set the transition at a cut (and its link partners' cuts); binds $transition",
        || schema_of::<transition::SetArgs>("transition.set"),
    ),
    edit::<i::TransitionRemove>(
        550,
        "transition.remove",
        "transition",
        "<trN>",
        "take a transition off",
        || schema_of::<transition::RemoveArgs>("transition.remove"),
    ),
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
    edit::<i::AssetMove>(
        690,
        "asset.move",
        "asset",
        "<aN> [--bin <bN>]",
        "file an asset in a bin (top level without --bin)",
        || schema_of::<asset::MoveArgs>("asset.move"),
    ),
    edit::<i::AssetRemove>(
        700,
        "asset.remove",
        "asset",
        "<aN>",
        "remove an unused asset (ASSET_IN_USE lists its users)",
        || schema_of::<asset::RemoveArgs>("asset.remove"),
    ),
    // The server probes and commits it: no `Write` holds it, so a line cannot.
    Command {
        composable: false,
        output: output_of::<ReprobeOutput>(),
        ..edit::<serde_json::Value>(
            710,
            "asset.reprobe",
            "asset",
            "<aN> [--deep]",
            "probe a media asset's unchanged file again and record its display size, rotation and pixel aspect (server only)",
            || schema_of::<asset::ReprobeArgs>("asset.reprobe"),
        )
    },
    // Arch D40: the server hashes the file and commits `asset.hash` as its system author.
    Command {
        // The server commits as its own author, with no key or dry run of the caller's: a
        // mutation (`--dry-run` and `--idem-key` refused), not a project write.
        write: false,
        composable: false,
        output: output_of::<HashOutput>(),
        ..edit::<serde_json::Value>(
            720,
            "asset.hash",
            "asset",
            "<aN> [--wait]",
            "hash an asset's file whole now; --wait waits for the hash to be recorded (server only)",
            || schema_of::<asset::HashArgs>("asset.hash"),
        )
    },
    // Arch D40: the server converts a schema-8 `legacy` asset to a root (one `asset.update`).
    Command {
        // The server commits as its own author, with no key or dry run of the caller's: a
        // mutation (`--dry-run` and `--idem-key` refused), not a project write.
        write: false,
        composable: false,
        output: output_of::<RelinkOutput>(),
        ..edit::<serde_json::Value>(
            730,
            "asset.relink",
            "asset",
            "<aN>",
            "convert a legacy asset (a schema-8 project's path) to a root the server chooses (server only)",
            || schema_of::<asset::RelinkArgs>("asset.relink"),
        )
    },
];
