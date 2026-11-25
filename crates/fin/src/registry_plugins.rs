//! The 8A `plugin` and `registry` commands' registry entries (plan 8A Task 12c), listed after
//! the settings commands in [`crate::registry::commands`]. The human-only ones are listed too:
//! `fin` sends them and the server refuses them with `HUMAN_ONLY` (exit 7). Then the 5C-2 `job`
//! commands and `wait`, then the 7B `approval` and `agent` commands.

use crate::commands::{agent, approval, job, plugin, project};
use crate::registry::{Command, Mark, schema_of};
use crate::registry_output::{Output, output_of};

const fn cmd(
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

/// A command that is no project write but changes something (`mutates`, D4).
const fn act(
    ord: u32,
    name: &'static str,
    group: &'static str,
    args: &'static str,
    summary: &'static str,
    schema: fn() -> serde_json::Value,
) -> Command {
    Command {
        mutates: true,
        ..cmd(ord, name, group, args, summary, schema)
    }
}

pub const PLUGIN_COMMANDS: &[Command] = &[
    Command {
        output: output_of::<plugin::out::SearchOutput>(),
        ..cmd(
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
        ..cmd(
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
        ..cmd(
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
        ..act(
            1220,
            "plugin.install",
            "plugin",
            "<id>[@<v>] [--registry <r>]",
            "human-only: the server refuses fin (HUMAN_ONLY, exit 7)",
            || schema_of::<plugin::InstallArgs>("plugin.install"),
        )
    },
    Command {
        output: output_of::<plugin::out::InstallOutput>(),
        ..act(
            1230,
            "plugin.update",
            "plugin",
            "<id>[@<v>] [--registry <r>]",
            "human-only: the server refuses fin (HUMAN_ONLY, exit 7)",
            || schema_of::<plugin::InstallArgs>("plugin.update"),
        )
    },
    Command {
        output: output_of::<plugin::out::RemoveOutput>(),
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
        output: output_of::<plugin::out::CommandsOutput>(),
        ..cmd(
            1270,
            "plugin.commands",
            "plugin",
            "[<id>]",
            "plugin commands you can run: fin <id> <command> --<arg> <v>…; fin help <id> is one plugin's",
            || schema_of::<plugin::CommandsArgs>("plugin.commands"),
        )
    },
    Command {
        output: output_of::<plugin::out::RegistryLsOutput>(),
        ..cmd(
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
        ..cmd(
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

pub const JOB_COMMANDS: &[Command] = &[
    Command {
        output: output_of::<job::out::LsOutput>(),
        ..cmd(
            1340,
            "job.ls",
            "job",
            "[--state <s>]… [--kind <k>] [--mine] [--limit <n>] [--cursor <c>]",
            "the jobs this principal sees (its own; every owner's with jobs.control), newest first",
            || schema_of::<job::LsArgs>("job.ls"),
        )
    },
    Command {
        output: output_of::<job::out::JobView>(),
        ..cmd(
            1350,
            "job.show",
            "job",
            "<id>",
            "one job's view (another owner's or out of reach: JOB_NOT_FOUND)",
            || schema_of::<job::IdArgs>("job.show"),
        )
    },
    Command {
        output: output_of::<job::out::JobView>(),
        ..act(
            1360,
            "job.cancel",
            "job",
            "<id>",
            "cancel a job; its view once the run ended",
            || schema_of::<job::IdArgs>("job.cancel"),
        )
    },
    Command {
        output: output_of::<job::out::TargetOutput>(),
        ..act(
            1370,
            "job.pause",
            "job",
            "(<id>|--all)",
            "pause a job, or dispatch and every job (--all: jobs.control)",
            || schema_of::<job::TargetArgs>("job.pause"),
        )
    },
    Command {
        output: output_of::<job::out::TargetOutput>(),
        ..act(
            1380,
            "job.resume",
            "job",
            "(<id>|--all)",
            "resume a paused job, or every job and dispatch (--all)",
            || schema_of::<job::TargetArgs>("job.resume"),
        )
    },
    Command {
        output: output_of::<job::out::WaitOutput>(),
        ..cmd(
            1390,
            "wait",
            "job",
            "<id>… [--any] [--timeout <s>]",
            "wait for jobs: exit 0 succeeded, 4 JOB_FAILED, 5 WAIT_TIMEOUT",
            || schema_of::<job::WaitArgs>("wait"),
        )
    },
];

pub const APPROVAL_COMMANDS: &[Command] = &[
    Command {
        output: output_of::<agent::out::ApprovalWaitOutput>(),
        ..cmd(
            1480,
            "approval.wait",
            "approval",
            "<id> [--timeout <s>]",
            "wait <=90 s for a person's answer: exit 0 allowed, 7 APPROVAL_DENIED, 8 still pending",
            || schema_of::<approval::WaitArgs>("approval.wait"),
        )
    },
    Command {
        output: output_of::<agent::out::ApprovalLsOutput>(),
        ..cmd(
            1490,
            "approval.ls",
            "approval",
            "[--status open|answered|expired] [--session <id>]",
            "this session's approvals, newest first",
            || schema_of::<approval::LsArgs>("approval.ls"),
        )
    },
];

pub const AGENT_COMMANDS: &[Command] = &[
    Command {
        output: output_of::<agent::out::SpawnOutput>(),
        ..act(
            1500,
            "agent.spawn",
            "agent",
            "--role <r> --brief <text|@file> [--mode <m>] [--budget <tokens|usd>] [--model <m>] [--co-writer]",
            "start a child session on a child branch of yours, or with --co-writer on your own branch: {session, branch} at once",
            || schema_of::<agent::SpawnArgs>("agent.spawn"),
        )
    },
    Command {
        output: output_of::<agent::out::WaitOutput>(),
        ..cmd(
            1510,
            "agent.wait",
            "agent",
            "<id>... [--any] [--timeout <s>]",
            "wait <=90 s for children to be done: status, branch, summary; exit 5 WAIT_TIMEOUT, repeat",
            || schema_of::<agent::WaitArgs>("agent.wait"),
        )
    },
    Command {
        output: output_of::<agent::out::LsOutput>(),
        ..cmd(1520, "agent.ls", "agent", "", "your children", || {
            schema_of::<agent::LsArgs>("agent.ls")
        })
    },
    Command {
        output: output_of::<agent::out::SendOutput>(),
        ..act(
            1530,
            "agent.send",
            "agent",
            "<id> <text>",
            "prompt an idle child, steer a running one",
            || schema_of::<agent::SendArgs>("agent.send"),
        )
    },
    Command {
        output: output_of::<agent::out::SessionBrief>(),
        ..act(
            1540,
            "agent.stop",
            "agent",
            "<id>",
            "end a child (its branch stays: fin merge <branch> into yours)",
            || schema_of::<agent::StopArgs>("agent.stop"),
        )
    },
    Command {
        output: output_of::<agent::out::RollbackOutput>(),
        ..act(
            1550,
            "agent.rollback",
            "agent",
            "<id> --to-run <seq>",
            "undo a child's runs after <seq>, all or nothing (CONFLICT: nothing changed)",
            || schema_of::<agent::RollbackArgs>("agent.rollback"),
        )
    },
    Command {
        output: output_of::<agent::out::ResumeOutput>(),
        ..act(
            1560,
            "agent.resume",
            "agent",
            "<id> [text...] [--resend-returned]",
            "resume a child you interrupted, with text or the steers it handed back (else ask a person)",
            || schema_of::<agent::ResumeArgs>("agent.resume"),
        )
    },
    Command {
        output: output_of::<agent::out::SessionBrief>(),
        ..act(
            1570,
            "agent.interrupt",
            "agent",
            "<id>",
            "interrupt a child (its branch stays; you may resume it: fin agent resume)",
            || schema_of::<agent::InterruptArgs>("agent.interrupt"),
        )
    },
];
