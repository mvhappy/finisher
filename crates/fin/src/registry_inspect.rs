//! The scoped reads' and `fin log`'s registry entries (review batch L), listed after the
//! settings commands in [`crate::registry::commands`]; their rows are here too.

use crate::commands::{inspect, log};
use crate::registry::{Command, Mark, schema_of};
use crate::registry_output::{Output, output_of, read_output_of};
use crate::registry_rpcs::{Row, RpcUse, row, rpc};

const fn read(
    ord: u32,
    name: &'static str,
    group: &'static str,
    args: &'static str,
    summary: &'static str,
    schema: fn() -> serde_json::Value,
) -> Command {
    Command {
        ord,
        name,
        group,
        args,
        summary,
        write: false,
        mutates: false,
        composable: false,
        schema,
        id: None,
        aliases: &[],
        marks: &[],
        output: Output::Untyped,
    }
}

pub const INSPECT_COMMANDS: &[Command] = &[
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
    Command {
        output: read_output_of::<inspect::out::AssetLsOutput>(),
        marks: &[Mark::Sees],
        ..read(
            1140,
            "asset.ls",
            "asset",
            "[--bin <bN>] [--offset <n>] [--limit <n>]",
            "assets: id, kind, path, bin, duration",
            || schema_of::<inspect::AssetLsArgs>("asset.ls"),
        )
    },
    Command {
        output: read_output_of::<inspect::out::BinLsOutput>(),
        marks: &[Mark::Sees],
        ..read(
            1150,
            "bin.ls",
            "bin",
            "[--offset <n>] [--limit <n>]",
            "bins as a tree: id, name, parent, path, bins and assets held",
            || schema_of::<inspect::BinLsArgs>("bin.ls"),
        )
    },
    Command {
        output: read_output_of::<inspect::out::EffectLsOutput>(),
        marks: &[Mark::Sees],
        ..read(
            1160,
            "effect.ls",
            "effect",
            "[<i>] [--offset <n>] [--limit <n>]",
            "stored effects, disabled too: item, id, kind, enabled, index, params",
            || schema_of::<inspect::EffectLsArgs>("effect.ls"),
        )
    },
    Command {
        output: output_of::<log::out::LogOutput>(),
        ..read(
            1170,
            "log",
            "history",
            "[<txId>] [--before <rev>] [--limit <n>]",
            "the branch's records, newest first (paged); one record's ops and changes",
            || schema_of::<log::LogArgs>("log"),
        )
    },
];

const PB: &[&str] = &["projectId", "branch"];

/// The rows: the reads take a snapshot (`snapshot.get`, a helper, as for `view`); `log` sends
/// `history.log` (`tx.get` for one record, a helper).
pub const INSPECT_ROWS: &[Row] = &[
    row!("track.ls", rpc!(), PB),
    row!("asset.ls", rpc!(), PB),
    row!("bin.ls", rpc!(), PB),
    row!("effect.ls", rpc!(), PB),
    row!("log", rpc!("history.log"), PB),
];
