//! The `plugin` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `plugin` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::{plugin, project};
use crate::registry::{Command, act, read, schema_of};
use crate::registry_output::output_of;
use crate::registry_rpcs::{Match, NONE, Row, RpcUse, row, rpc, rpc_if};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 1180;

pub const COMMANDS: &[Command] = &[
    Command {
        output: output_of::<plugin::out::SearchOutput>(),
        sample: "plugin search fonts --kind content --registry team",
        ..read(
            1180,
            "plugin.search",
            "plugin",
            "[<text>] [--kind content|code] [--registry <r>]",
            "plugins the added registries list",
            || schema_of::<plugin::SearchArgs>("plugin.search"),
        )
    },
    Command {
        output: output_of::<plugin::out::InfoOutput>(),
        sample: "plugin info @acme/fonts",
        ..read(
            1190,
            "plugin.info",
            "plugin",
            "<id>",
            "what each registry signs about a plugin, and its installed row",
            || schema_of::<plugin::IdArgs>("plugin.info"),
        )
    },
    Command {
        output: output_of::<plugin::out::LsOutput>(),
        sample: "plugin ls",
        ..read(
            1200,
            "plugin.ls",
            "plugin",
            "",
            "installed plugins, bundled ones, problems; REGISTRY_STALE warnings",
            || schema_of::<project::NoArgs>("plugin.ls"),
        )
    },
    Command {
        output: output_of::<plugin::out::SuggestOutput>(),
        sample: "plugin suggest @acme/fonts --reason why",
        ..act(
            1210,
            "plugin.suggest",
            "plugin",
            "<id> --reason <text>",
            "suggest a plugin to the owner for this project (never an approval)",
            || schema_of::<plugin::SuggestArgs>("plugin.suggest"),
        )
    },
    Command {
        output: output_of::<plugin::out::InstallOutput>(),
        sample: "plugin install @acme/fonts@1.0.0 --registry team",
        ..act(
            1220,
            "plugin.install",
            "plugin",
            "<id>[@<v>] [--registry <r>] [--agents allow|ask]",
            "human-only: the server refuses fin (HUMAN_ONLY, exit 7)",
            || schema_of::<plugin::InstallArgs>("plugin.install"),
        )
    },
    Command {
        output: output_of::<plugin::out::InstallOutput>(),
        sample: "plugin update @acme/fonts",
        ..act(
            1230,
            "plugin.update",
            "plugin",
            "<id>[@<v>] [--registry <r>] [--agents allow|ask]",
            "human-only: the server refuses fin (HUMAN_ONLY, exit 7)",
            || schema_of::<plugin::InstallArgs>("plugin.update"),
        )
    },
    Command {
        output: output_of::<crate::commands::plugin_plan::PlanOutput>(),
        sample: "plugin plan @acme/agents --update",
        ..act(
            1235,
            "plugin.plan",
            "plugin",
            "<id>[@<v>] [--registry <r>] [--update]",
            "the install plan line by line: permissions, agent-facing content and its diff, hook policies; approves nothing",
            || schema_of::<crate::commands::plugin_plan::PlanArgs>("plugin.plan"),
        )
    },
    Command {
        output: output_of::<plugin::out::RemoveOutput>(),
        sample: "plugin rm @acme/fonts --purge-data",
        ..act(
            1240,
            "plugin.rm",
            "plugin",
            "<id> [--purge-data]",
            "human-only: the server refuses fin (HUMAN_ONLY, exit 7)",
            || schema_of::<plugin::RmArgs>("plugin.rm"),
        )
    },
    Command {
        output: output_of::<plugin::out::StateOutput>(),
        sample: "plugin enable @acme/fonts",
        ..act(
            1250,
            "plugin.enable",
            "plugin",
            "<id>",
            "human-only: the server refuses fin (HUMAN_ONLY, exit 7)",
            || schema_of::<plugin::IdArgs>("plugin.enable"),
        )
    },
    Command {
        output: output_of::<plugin::out::StateOutput>(),
        sample: "plugin disable @acme/fonts",
        ..act(
            1260,
            "plugin.disable",
            "plugin",
            "<id>",
            "human-only: the server refuses fin (HUMAN_ONLY, exit 7)",
            || schema_of::<plugin::IdArgs>("plugin.disable"),
        )
    },
    Command {
        output: output_of::<plugin::out::StateOutput>(),
        sample: "plugin agents @acme/uploader ask",
        ..act(
            1265,
            "plugin.agents",
            "plugin",
            "<id> allow|ask",
            "human-only: whether agents may call a net or secrets plugin unasked (HUMAN_ONLY, exit 7)",
            || schema_of::<plugin::AgentsArgs>("plugin.agents"),
        )
    },
    Command {
        output: output_of::<plugin::out::CommandsOutput>(),
        sample: "plugin commands @acme/tools",
        ..read(
            1270,
            "plugin.commands",
            "plugin",
            "[<id>]",
            "plugin commands you can run: fin <id> <command> --<arg> <v>…; fin help <id> is one plugin's",
            || schema_of::<plugin::CommandsArgs>("plugin.commands"),
        )
    },
];

pub const ROWS: &[Row] = &[
    row!(
        "plugin.search",
        rpc!("plugin.search"),
        &["text", "kind", "registry"]
    ),
    row!("plugin.info", rpc!("plugin.info"), &["id"]),
    row!("plugin.ls", rpc!("plugin.list"), NONE),
    row!("plugin.suggest", rpc!("plugin.suggest"), &["id"]),
    row!(
        "plugin.install",
        &[
            RpcUse {
                method: "plugin.plan",
                matches: &[("update", Match::Present(false))]
            },
            RpcUse {
                method: "plugin.plan",
                matches: &[("update", Match::Is(false))]
            },
            RpcUse {
                method: "plugin.install",
                matches: &[]
            },
        ],
        &["id", "version", "registry", "planId", "digest"]
    ),
    row!(
        "plugin.update",
        rpc_if!("plugin.plan", "update" => Match::Is(true)),
        &["id", "version", "registry"]
    ),
    // The same `plugin.plan` calls as `install` and `update` send: the wire cannot tell `fin plugin
    // plan` from them, so policy checks every name (`command-of.ts`).
    row!(
        "plugin.plan",
        &[
            RpcUse {
                method: "plugin.plan",
                matches: &[("update", Match::Present(false))]
            },
            RpcUse {
                method: "plugin.plan",
                matches: &[("update", Match::Is(false))]
            },
            RpcUse {
                method: "plugin.plan",
                matches: &[("update", Match::Is(true))]
            },
        ],
        &["id", "version", "registry"]
    ),
    row!("plugin.rm", rpc!("plugin.remove"), &["id"]),
    row!("plugin.enable", rpc!("plugin.enable"), &["id"]),
    row!("plugin.disable", rpc!("plugin.disable"), &["id"]),
    row!("plugin.agents", rpc!("plugin.agents.set"), &["id"]),
    row!("plugin.commands", rpc!("plugin.commands"), NONE),
];
