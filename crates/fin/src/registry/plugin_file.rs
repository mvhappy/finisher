//! The `plugin file` commands (plan 8L Task 7): each command's row, with its marks, and its RPC
//! row. `pnpm regen` lists the module in `index_gen.rs`.

use crate::commands::plugin_file as pf;
use crate::registry::{Command, Mark, act, read, schema_of};
use crate::registry_output::output_of;
use crate::registry_rpcs::{Row, row, rpc};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 1272;

pub const COMMANDS: &[Command] = &[
    Command {
        output: output_of::<pf::out::LsOutput>(),
        sample: "plugin files @acme/tools",
        ..read(
            1272,
            "plugin.files",
            "plugin",
            "[<id>]",
            "file commands you can run: fin plugin file <name> --from <path> | --out <dir> -- <flags>",
            || schema_of::<pf::LsArgs>("plugin.files"),
        )
    },
    Command {
        output: output_of::<fin_plugin_api::protocol::PluginFileRunResult>(),
        marks: &[
            Mark::ProjectPath("from"),
            Mark::ProjectPath("out"),
            Mark::PlansDryRun,
        ],
        sample: "plugin file plugin:@acme/tools/import-srt --from subs.srt",
        ..act(
            1274,
            "plugin.file",
            "plugin",
            "<name> [--from <path>] [--out <dir>] [-- <flags>]",
            "run a file command: an import commits what the plugin returns, an export writes files into the exports folder",
            || schema_of::<pf::FileArgs>("plugin.file"),
        )
    },
];

pub const ROWS: &[Row] = &[
    row!("plugin.files", rpc!("plugin.file.list"), &[]),
    row!("plugin.file", rpc!("plugin.file.run"), &["name"]),
];
