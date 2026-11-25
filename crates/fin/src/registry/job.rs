//! The `job` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `job` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::job;
use crate::registry::{Command, act, read, schema_of};
use crate::registry_output::output_of;
use crate::registry_rpcs::{Row, row, rpc};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 1340;

pub const COMMANDS: &[Command] = &[
    Command {
        output: output_of::<job::out::LsOutput>(),
        ..read(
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
        ..read(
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
        ..read(
            1390,
            "wait",
            "job",
            "<id>… [--any] [--timeout <s>]",
            "wait for jobs: exit 0 succeeded, 4 JOB_FAILED, 5 WAIT_TIMEOUT",
            || schema_of::<job::WaitArgs>("wait"),
        )
    },
];

pub const ROWS: &[Row] = &[
    row!(
        "job.ls",
        rpc!("jobs.list"),
        &["state", "kind", "project", "mine"]
    ),
    row!("job.show", rpc!("jobs.get"), &["job"]),
    row!("job.cancel", rpc!("jobs.cancel"), &["job"]),
    row!("job.pause", rpc!("jobs.pause"), &["job"]),
    row!("job.resume", rpc!("jobs.resume"), &["job"]),
    row!("wait", rpc!("jobs.wait"), &["ids", "any"]),
];
