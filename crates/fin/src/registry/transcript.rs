//! The `transcript` commands (plan 8C Tasks 20a, 20b): each command's row, with its marks, and its RPC
//! row. A new `transcript` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::transcript as tr;
use crate::registry::{Command, Example, edit, read, schema_of};
use crate::registry_output::output_of;
use crate::registry_rpcs::{Match, PB, Row, RpcUse, row, rpc};
use crate::registry_rpcs_edit::{OP, TX};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 866;

pub const COMMANDS: &[Command] = &[
    Command {
        output: output_of::<tr::out::TranscriptShowAnswer>(),
        sample: "transcript show c1 --range w:0..w:40",
        ..read(
            866,
            "transcript.show",
            "transcript",
            "<clip|asset> [--range w:a..w:b | --from <time> --to <time>] [--no-wait]",
            "a clip's or asset's transcript: w:<n>, text, source and timeline times; 2000 words a page (none cached: analyzes it first; --no-wait: the job)",
            || schema_of::<tr::ShowArgs>("transcript.show"),
        )
    },
    Command {
        output: output_of::<tr::out::PaperOutput>(),
        sample: "transcript cut c1 w:3..w:9 --quote \"you know\" --no-fillers",
        examples: &[Example {
            args: r#"{"clip":"c1","noFillers":true,"quote":["two"],"ranges":["w:0"]}"#,
            shell: "transcript|cut|c1|w:0|--quote|two|--no-fillers",
        }],
        ..edit::<tr::out::PaperEdit>(
            867,
            "transcript.cut",
            "transcript",
            "<clip> (w:a..w:b | --quote <text>)… [--no-fillers]",
            "remove words of a clip by its transcript: split in the silences, ripple-delete, one tx; noop when nothing goes",
            || schema_of::<tr::PaperArgs>("transcript.cut"),
        )
    },
    Command {
        output: output_of::<tr::out::PaperOutput>(),
        sample: "transcript keep c1 w:3..w:9",
        examples: &[Example {
            args: r#"{"clip":"c1","noFillers":true,"quote":["three"],"ranges":["w:1"]}"#,
            shell: "transcript|keep|c1|w:1|--quote|three|--no-fillers",
        }],
        ..edit::<tr::out::PaperEdit>(
            868,
            "transcript.keep",
            "transcript",
            "<clip> (w:a..w:b | --quote <text>)… [--no-fillers]",
            "keep only these words of a clip (the rest ripple-deleted), one tx",
            || schema_of::<tr::PaperArgs>("transcript.keep"),
        )
    },
];

/// A paper edit's transaction (`compose::paper_edit`): the `item.split`s at the cut ends inside
/// items and the `track.closeRange`s that ripple the cut out (#724); a cut on item edges holds
/// only the closes.
const PAPER: &[RpcUse] = &[
    RpcUse {
        method: "tx.commit",
        matches: &[(OP, Match::Eq("item.split"))],
    },
    RpcUse {
        method: "tx.commit",
        matches: &[(OP, Match::Eq("track.closeRange"))],
    },
];

pub const ROWS: &[Row] = &[
    // A view over `analysis.get` pages, which name `analysis.get` (as `view` reads snapshots);
    // the `analysis.run` it sends on a miss is named by the `analysis.run` command's row.
    row!("transcript.show", rpc!(), PB),
    row!("transcript.cut", PAPER, TX),
    row!("transcript.keep", PAPER, TX),
];
