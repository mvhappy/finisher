//! The `asset` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `asset` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::asset_update::UpdateArgs;
use crate::commands::edit::out::{HashOutput, RelinkOutput, ReprobeOutput};
use crate::commands::item::out as i;
use crate::commands::{asset, inspect};
use crate::registry::{Command, Mark, edit, read, schema_of};
use crate::registry_output::{output_of, read_output_of};
use crate::registry_rpcs::{Match, PB, Row, RpcUse, row, rpc};
use crate::registry_rpcs_edit::{OP, TX, op};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 390;

pub const COMMANDS: &[Command] = &[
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
    // Task 10: a project write a batch or apply line may hold (Decision 11, OD3).
    Command {
        ord: 1590,
        name: "asset.update",
        group: "asset",
        args: "<aN> <path>",
        summary: "point an asset at another file, same id (undo restores it); a workspace file is copied into assets/",
        write: true,
        mutates: true,
        composable: true,
        schema: || schema_of::<UpdateArgs>("asset.update"),
        id: None,
        aliases: &[],
        marks: &[Mark::Path("path")],
        output: output_of::<
            crate::commands::edit::out::WriteOutput<crate::commands::item::out::AssetUpdate>,
        >(),
    },
];

pub const ROWS: &[Row] = &[
    row!("asset.add", op!("asset.add"), TX),
    row!("asset.move", op!("asset.move"), TX),
    row!("asset.remove", op!("asset.remove"), TX),
    // The server probes and commits the op itself; a client may also send it in a tx.
    row!(
        "asset.reprobe",
        &[
            RpcUse {
                method: "asset.reprobe",
                matches: &[]
            },
            RpcUse {
                method: "tx.commit",
                matches: &[(OP, Match::Eq("asset.reprobe"))]
            },
        ],
        &["projectId", "branch", "asset"]
    ),
    // Arch D40: the server records what it read (`asset.hash`, `asset.update`) as its own author.
    row!(
        "asset.hash",
        &[RpcUse {
            method: "asset.hash",
            matches: &[]
        }],
        &["projectId", "branch", "asset"]
    ),
    row!(
        "asset.relink",
        &[RpcUse {
            method: "asset.relink",
            matches: &[]
        }],
        &["projectId", "branch", "asset"]
    ),
    row!("asset.ls", rpc!(), PB),
    row!("asset.update", op!("asset.update"), TX),
];
