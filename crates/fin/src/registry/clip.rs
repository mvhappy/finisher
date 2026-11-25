//! The `clip` commands (arch D54 Task 6, #230): each command's row, with its marks, and its RPC
//! row. A new `clip` command is a row in both lists here; `pnpm regen` lists the module in
//! `index_gen.rs`.

use crate::commands::clip;
use crate::commands::item::out as i;
use crate::registry::{Command, edit, one_of, schema_of};
use crate::registry_rpcs::{Match, Row, RpcUse, row};
use crate::registry_rpcs_edit::{KIND, OP, TX, op_or_alias};

/// The module's place in the generated index; registry order is each row's `ord`.
pub const ORDER: u32 = 400;

pub const COMMANDS: &[Command] = &[
    edit::<i::ClipInsert>(
        400,
        "clip.insert",
        "clip",
        "--track <t> --at <time|after:cN|end> --asset <aN> [--in <time>] (--dur <time>|--out <time>) [--mode ripple|overwrite] [--no-audio] [--audio-track <t>]",
        "insert a clip (ripple by default) with its linked audio; binds $clip ($audio, $link)",
        || one_of(schema_of::<clip::InsertArgs>("clip.insert"), "dur", "out"),
    ),
    edit::<i::ClipTrim>(
        410,
        "clip.trim",
        "clip",
        "<cN> (--start <±time>|--end <±time>) [--mode ripple|roll|overwrite]",
        "move one edge by a signed delta (ripple by default); echoes edgePosition",
        || one_of(schema_of::<clip::TrimArgs>("clip.trim"), "start", "end"),
    ),
    edit::<i::ClipDelete>(
        420,
        "clip.delete",
        "clip",
        "<cN> [--mode ripple|lift]",
        "delete a clip (ripple closes the gap, lift leaves it)",
        || schema_of::<clip::DeleteArgs>("clip.delete"),
    ),
];

pub const ROWS: &[Row] = &[
    row!(
        "clip.insert",
        &[
            RpcUse {
                method: "tx.commit",
                matches: &[(OP, Match::Eq("item.insert")), (KIND, Match::Eq("clip"))]
            },
            RpcUse {
                method: "tx.commit",
                matches: &[(OP, Match::Eq("clip.insert"))]
            },
        ],
        TX
    ),
    row!("clip.trim", op_or_alias!("item.trim", "clip.trim"), TX),
    row!(
        "clip.delete",
        op_or_alias!("item.delete", "clip.delete"),
        TX
    ),
];
