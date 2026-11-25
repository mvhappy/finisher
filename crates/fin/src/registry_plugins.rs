//! The 8A `plugin` and `registry` commands' registry entries (plan 8A Task 12c), listed after
//! the settings commands in [`crate::registry::commands`]. The human-only ones are listed too:
//! `fin` sends them and the server refuses them with `HUMAN_ONLY` (exit 7). Then the 5C-2 `job`
//! commands and `wait`, then the 7B `approval` and `agent` commands.

use crate::commands::{agent, approval};
use crate::registry::{Command, act, read, schema_of};
use crate::registry_output::output_of;

pub const PLUGIN_COMMANDS: &[Command] = &[
    // One row per line until the rows move (arch D54 Task 6).
];

pub const JOB_COMMANDS: &[Command] = &[
    // One row per line until the rows move (arch D54 Task 6).
];

pub const APPROVAL_COMMANDS: &[Command] = &[
    // One row per line until the rows move (arch D54 Task 6).
    Command {
        output: output_of::<agent::out::ApprovalWaitOutput>(),
        ..read(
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
        ..read(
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
    // One row per line until the rows move (arch D54 Task 6).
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
        ..read(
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
        ..read(1520, "agent.ls", "agent", "", "your children", || {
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
