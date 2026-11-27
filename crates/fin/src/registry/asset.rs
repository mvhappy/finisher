//! The `asset` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `asset` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::asset_update::UpdateArgs;
use crate::commands::edit::out::{HashOutput, RelinkOutput, ReprobeOutput};
use crate::commands::item::out as i;
use crate::commands::{asset, asset_refresh, inspect};
use crate::registry::{Command, Example, Mark, edit, read, schema_of};
use crate::registry_output::{output_of, read_output_of};
use crate::registry_rpcs::{Match, PB, Row, RpcUse, row, rpc};
use crate::registry_rpcs_edit::{OP, TX, op};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 390;

pub const COMMANDS: &[Command] = &[
    Command {
        marks: &[Mark::Path("path")],
        sample: "asset add f.mp4",
        examples: &[
            Example {
                args: r#"{"path":"/m/new.mp4"}"#,
                shell: "asset|add|/m/new.mp4",
            },
            Example {
                args: r#"{"matte":true,"path":"/m/matte.mp4"}"#,
                shell: "asset|add|/m/matte.mp4|--matte",
            },
        ],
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
    )
    .with_sample("asset move a1 --bin b1")
    .with_examples(&[Example {
        args: r#"{"asset":"a5","bin":"b1"}"#,
        shell: "asset|move|a5|--bin|b1",
    }]),
    edit::<i::AssetRemove>(
        700,
        "asset.remove",
        "asset",
        "<aN>",
        "remove an unused asset (ASSET_IN_USE lists its users)",
        || schema_of::<asset::RemoveArgs>("asset.remove"),
    )
    .with_sample("asset remove a1")
    .with_examples(&[Example {
        args: r#"{"asset":"a5"}"#,
        shell: "asset|remove|a5",
    }]),
    // The server probes and commits it: no `Write` holds it, so a line cannot.
    Command {
        composable: false,
        output: output_of::<ReprobeOutput>(),
        sample: "asset reprobe a1 --deep",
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
        sample: "asset hash a1 --wait",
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
        sample: "asset relink a1",
        ..edit::<serde_json::Value>(
            730,
            "asset.relink",
            "asset",
            "<aN>",
            "convert a legacy asset (a schema-8 project's path) to a root the server chooses (server only)",
            || schema_of::<asset::RelinkArgs>("asset.relink"),
        )
    },
    // 6E Task 28: a person confirms the server's refresh of a changed file (`media.refresh`).
    Command {
        // Each refresh is the server's `asset.update` by the caller, after a dry run and a
        // person's yes: no key of the caller's, and `--dry-run` lists only.
        write: false,
        composable: false,
        marks: &[Mark::PlansDryRun],
        output: output_of::<crate::commands::asset_refresh_out::AssetRefreshOutput>(),
        sample: "asset refresh a1 --yes",
        ..edit::<serde_json::Value>(
            735,
            "asset.refresh",
            "asset",
            "<aN> | --all [--yes] [--keep] [--relink] [--json]",
            "refresh assets whose files changed on disk, once a person confirms what changed (server only)",
            || schema_of::<asset_refresh::RefreshArgs>("asset.refresh"),
        )
    },
    Command {
        output: read_output_of::<inspect::out::AssetLsOutput>(),
        marks: &[Mark::Sees],
        sample: "asset ls --bin b1 --offset 2 --limit 3",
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
        sample: "asset update a1 v2.mp4",
        examples: &[Example {
            args: r#"{"asset":"a5","path":"/m/a5-v2.mp4"}"#,
            shell: "asset|update|a5|/m/a5-v2.mp4",
        }],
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
    // A dry run, then the confirmed call with `expect` (6E Task 28).
    row!(
        "asset.refresh",
        rpc!("media.refresh"),
        &["projectId", "branch", "asset"]
    ),
    row!("asset.ls", rpc!(), PB),
    row!("asset.update", op!("asset.update"), TX),
];
