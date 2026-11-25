//! The `cache` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `cache` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::{cache, project};
use crate::registry::{Command, act, read, schema_of};
use crate::registry_output::output_of;
use crate::registry_rpcs::{NONE, Row, row, rpc};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 940;

pub const COMMANDS: &[Command] = &[
    Command {
        output: output_of::<cache::out::CacheStatusOutput>(),
        sample: "cache status",
        ..read(
            940,
            "cache.status",
            "cache",
            "",
            "the server's media cache: size against its cap, entries, pins, by recipe (server only)",
            || schema_of::<project::NoArgs>("cache.status"),
        )
    },
    Command {
        output: output_of::<cache::out::CacheGcOutput>(),
        sample: "cache gc --to 1.5",
        ..act(
            950,
            "cache.gc",
            "cache",
            "[--to <GiB>]",
            "evict unpinned media cache entries down to the cap or lower (human-only: the server refuses fin, HUMAN_ONLY exit 7)",
            || schema_of::<cache::GcArgs>("cache.gc"),
        )
    },
];

pub const ROWS: &[Row] = &[
    row!("cache.status", rpc!("media.cache.status"), NONE),
    row!("cache.gc", rpc!("media.cache.gc"), &["toGiB"]),
];
