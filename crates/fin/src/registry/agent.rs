//! The `agent` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `agent` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::agent;
use crate::commands::guide::GuideArgs;
use crate::registry::{Command, act, read, schema_of};
use crate::registry_output::output_of;
use crate::registry_rpcs::{NONE, Row, row, rpc};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 1500;

pub const COMMANDS: &[Command] = &[
    Command {
        output: output_of::<agent::out::SpawnOutput>(),
        sample: "agent spawn --role fixer --brief fix --mode draft --budget 2usd --model m --co-writer",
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
        sample: "agent wait 01s 01s2 --any --timeout 5",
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
        sample: "agent ls",
        ..read(1520, "agent.ls", "agent", "", "your children", || {
            schema_of::<agent::LsArgs>("agent.ls")
        })
    },
    Command {
        output: output_of::<agent::out::SendOutput>(),
        sample: "agent send 01s hello",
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
        sample: "agent stop 01s",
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
        sample: "agent rollback 01s --to-run 1",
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
        sample: "agent resume 01s go on",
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
        sample: "agent interrupt 01s",
        ..act(
            1570,
            "agent.interrupt",
            "agent",
            "<id>",
            "interrupt a child (its branch stays; you may resume it: fin agent resume)",
            || schema_of::<agent::InterruptArgs>("agent.interrupt"),
        )
    },
    // Task 8: a read of the server's bundled topics (`agent.guide`).
    Command {
        ord: 1650,
        name: "guide",
        group: "agent",
        args: "[<topic>]",
        summary: "your role's skill topics (slug, summary); with a topic, its text",
        write: false,
        mutates: false,
        composable: false,
        schema: || schema_of::<GuideArgs>("guide"),
        id: None,
        aliases: &[],
        marks: &[],
        output: output_of::<crate::commands::agent::out::GuideOutput>(),
        sample: "guide timeline-basics",
        examples: &[],
    },
];

pub const ROWS: &[Row] = &[
    // 7B Task 6: `send` is a steer, which prompts an idle child itself; `ls` lists children.
    row!("agent.spawn", rpc!("agent.session.start"), &["role"]),
    row!("agent.wait", rpc!("agent.session.wait"), &["ids"]),
    row!("agent.ls", rpc!("agent.session.list"), NONE),
    row!("agent.send", rpc!("agent.session.steer"), &["sessionId"]),
    row!("agent.stop", rpc!("agent.session.end"), &["sessionId"]),
    // 7B Task 8: a parent's rollback of its own direct child.
    row!(
        "agent.rollback",
        rpc!("agent.session.rollback"),
        &["sessionId"]
    ),
    // 7B Decision 16 as amended (2026-11-13): a resume of a child the parent interrupted.
    row!("agent.resume", rpc!("agent.session.resume"), &["sessionId"]),
    row!(
        "agent.interrupt",
        rpc!("agent.session.interrupt"),
        &["sessionId"]
    ),
    // 7G Task 8: the bundled skill topics.
    row!("guide", rpc!("agent.guide"), &["topic"]),
];
