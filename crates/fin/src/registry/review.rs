//! The `review` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `review` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::review;
use crate::registry::{Command, Mark, schema_of};
use crate::registry_output::output_of;
use crate::registry_rpcs::{Row, row, rpc};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 270;

pub const COMMANDS: &[Command] = &[
    Command {
        ord: 270,
        name: "review.request",
        group: "review",
        args: "[--branch <b>] [--into <b>] --title <t> [--summary <s>]",
        summary: "ask for a review of a branch (the open one comes back when there is one)",
        write: true,
        mutates: true,
        composable: false,
        schema: || schema_of::<review::RequestArgs>("review.request"),
        id: None,
        aliases: &[],
        marks: &[Mark::NoIdemKey],
        output: output_of::<review::out::RequestOutput>(),
    },
    Command {
        ord: 280,
        name: "review.ls",
        group: "review",
        args: "[--state <s>] [--kind <k>]",
        summary: "the project's review items",
        write: false,
        mutates: false,
        composable: false,
        schema: || schema_of::<review::LsArgs>("review.ls"),
        id: None,
        aliases: &[],
        marks: &[],
        output: output_of::<review::out::LsOutput>(),
    },
    Command {
        ord: 290,
        name: "review.show",
        group: "review",
        args: "<id>",
        summary: "an item with its change list, decisions and comments (stale says a head moved)",
        write: false,
        mutates: false,
        composable: false,
        schema: || schema_of::<review::IdArgs>("review.show"),
        id: None,
        aliases: &[],
        marks: &[],
        output: output_of::<review::out::ViewOutput>(),
    },
    Command {
        ord: 300,
        name: "review.refresh",
        group: "review",
        args: "<id>",
        summary: "re-plan the change list at the current heads; decisions stay",
        write: true,
        mutates: true,
        composable: false,
        schema: || schema_of::<review::IdArgs>("review.refresh"),
        id: None,
        aliases: &[],
        marks: &[Mark::NoIdemKey],
        output: output_of::<review::out::ViewOutput>(),
    },
    Command {
        ord: 310,
        name: "review.comment",
        group: "review",
        args: "<id> <text> [--tx <txId>] [--at <t>]",
        summary: "comment on an item, or on one of its transactions",
        write: true,
        mutates: true,
        composable: false,
        schema: || schema_of::<review::CommentArgs>("review.comment"),
        id: None,
        aliases: &[],
        marks: &[Mark::NoIdemKey],
        output: output_of::<review::out::CommentOutput>(),
    },
    Command {
        ord: 320,
        name: "review.decide",
        group: "review",
        args: "<id> (--accept <txId>,… | --reject <txId>,… | --pending <txId>,…) [--reason <r>] [--request-changes] [--expect <json>]",
        summary: "mark transactions; a rejection drops it from every merge, accepting a dropped one lifts the drop (undropped lists drops of others cancelled; CONFLICT droppedByOther when another reviewer dropped it; REVIEW_STALE on an --expect mismatch or dropUnknown)",
        write: true,
        mutates: true,
        composable: false,
        schema: || schema_of::<review::DecideArgs>("review.decide"),
        id: None,
        aliases: &[],
        marks: &[Mark::NoIdemKey],
        output: output_of::<review::out::ViewOutput>(),
    },
    Command {
        ord: 330,
        name: "review.merge",
        group: "review",
        args: "<id> [--accept-pending] [--expect <json>] [--idem-key <k>]",
        summary: "merge only what was reviewed; a moved target merges and says targetMoved. REVIEW_UNDECIDED (exit 3): pending (a count) under requireReview, or nothingAccepted; REVIEW_STALE (exit 4): --expect mismatch, replan (with --accept-pending), truncated, or txIds acceptedDropped/rejectedUndropped (the branch changed under the review: decide again). --idem-key applies to merge only",
        write: true,
        mutates: true,
        composable: false,
        schema: || schema_of::<review::MergeArgs>("review.merge"),
        id: None,
        aliases: &[],
        marks: &[],
        output: output_of::<review::out::MergeOutput>(),
    },
    Command {
        ord: 340,
        name: "review.close",
        group: "review",
        args: "<id> --rejected|--dismissed",
        summary: "close an item without merging it",
        write: true,
        mutates: true,
        composable: false,
        schema: || schema_of::<review::CloseArgs>("review.close"),
        id: None,
        aliases: &[],
        marks: &[Mark::NoIdemKey],
        output: output_of::<review::out::CloseOutput>(),
    },
];

pub const ROWS: &[Row] = &[
    row!(
        "review.request",
        rpc!("review.request"),
        &["projectId", "source", "into"]
    ),
    row!(
        "review.ls",
        rpc!("review.list"),
        &["projectId", "state", "kind"]
    ),
    row!("review.show", rpc!("review.get"), &["itemId"]),
    row!("review.refresh", rpc!("review.refresh"), &["itemId"]),
    row!(
        "review.comment",
        rpc!("review.comment"),
        &["itemId", "txId"]
    ),
    row!(
        "review.decide",
        rpc!("review.decide"),
        &["itemId", "decisions.*.txId", "decisions.*.decision"]
    ),
    row!(
        "review.merge",
        rpc!("review.merge"),
        &["itemId", "acceptPending"]
    ),
    row!("review.close", rpc!("review.close"), &["itemId", "state"]),
];
