//! The `approval` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `approval` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::{agent, approval};
use crate::registry::{Command, read, schema_of};
use crate::registry_output::output_of;
use crate::registry_rpcs::{Row, row, rpc};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 1480;

pub const COMMANDS: &[Command] = &[
    Command {
        output: output_of::<agent::out::ApprovalWaitOutput>(),
        sample: "approval wait 01appr --timeout 5",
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
        sample: "approval ls --status open",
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

pub const ROWS: &[Row] = &[
    row!("approval.wait", rpc!("agent.approval.wait"), &["id"]),
    row!(
        "approval.ls",
        rpc!("agent.approval.list"),
        &["sessionId", "status"]
    ),
];
