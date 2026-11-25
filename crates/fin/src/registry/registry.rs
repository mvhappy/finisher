//! The `registry` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `registry` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::{plugin, project};
use crate::registry::{Command, Mark, act, read, schema_of};
use crate::registry_output::output_of;
use crate::registry_rpcs::{NONE, Row, row, rpc};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 1280;

pub const COMMANDS: &[Command] = &[
    Command {
        output: output_of::<plugin::out::RegistryLsOutput>(),
        sample: "registry ls",
        ..read(
            1280,
            "registry.ls",
            "registry",
            "",
            "the added plugin registries and their state",
            || schema_of::<project::NoArgs>("registry.ls"),
        )
    },
    Command {
        output: output_of::<plugin::out::RegistryEntry>(),
        sample: "registry status team",
        ..read(
            1290,
            "registry.status",
            "registry",
            "<id>",
            "one registry: trusted versions, expiry, staleness, last refresh",
            || schema_of::<plugin::RegistryIdArgs>("registry.status"),
        )
    },
    Command {
        output: output_of::<plugin::out::RefreshOutput>(),
        sample: "registry refresh team",
        ..act(
            1300,
            "registry.refresh",
            "registry",
            "[<id>]",
            "refresh one registry or all (installs nothing for fin)",
            || schema_of::<plugin::RefreshArgs>("registry.refresh"),
        )
    },
    Command {
        output: output_of::<plugin::out::RegistryEntry>(),
        marks: &[Mark::Path("dir"), Mark::Path("root")],
        sample: "registry add team --dir d --root-sha256 ab",
        ..act(
            1310,
            "registry.add",
            "registry",
            "<id> --dir <path> (--root <file>|--root-sha256 <hex>)",
            "human-only: the server refuses fin (HUMAN_ONLY, exit 7)",
            || schema_of::<plugin::AddArgs>("registry.add"),
        )
    },
    Command {
        output: output_of::<plugin::out::RemoveOutput>(),
        sample: "registry rm team",
        ..act(
            1320,
            "registry.rm",
            "registry",
            "<id>",
            "human-only: the server refuses fin (HUMAN_ONLY, exit 7)",
            || schema_of::<plugin::RegistryIdArgs>("registry.rm"),
        )
    },
    Command {
        output: output_of::<plugin::out::ForgetOutput>(),
        sample: "registry forget --root ab",
        ..act(
            1330,
            "registry.forget",
            "registry",
            "--root <sha256>",
            "human-only: the server refuses fin (HUMAN_ONLY, exit 7)",
            || schema_of::<plugin::ForgetArgs>("registry.forget"),
        )
    },
];

pub const ROWS: &[Row] = &[
    row!("registry.ls", rpc!("registry.list"), NONE),
    row!("registry.status", rpc!("registry.status"), &["id"]),
    row!("registry.refresh", rpc!("registry.refresh"), &["id"]),
    row!("registry.add", rpc!("registry.add"), &["cfg", "root"]),
    row!("registry.rm", rpc!("registry.remove"), &["id"]),
    row!("registry.forget", rpc!("registry.forget"), &["rootSha256"]),
];
