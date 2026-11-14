//! `fin mask set|remove` (plan 6D Task 5): sets or replaces an item's whole mask, matte `aN`
//! (a `matte` asset: `fin asset add --matte`) with feather and choke in timeline pixels and
//! invert; or takes it off with the keyframes of its params. One op each, `mask.set` and
//! `mask.remove`; the core judges the matte.

use clap::{Args, Subcommand};
use fin_core::{CoreError, Mask, MaskRemove, MaskSet, Op};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Builder;

#[derive(Debug, Clone, Subcommand, Serialize)]
#[serde(untagged)]
pub enum MaskCmd {
    Set(SetArgs),
    Remove(RemoveArgs),
}

/// Set or replace an item's mask: the matte's luma is its alpha. Unset flags take their
/// defaults (no feather, no choke, not inverted); keyframes on mask.feather/mask.choke stay.
#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetArgs {
    #[arg(value_name = "i")]
    pub item: String,
    /// The matte asset (kind matte).
    #[arg(long, value_name = "aN")]
    pub matte: String,
    /// Edge softness in timeline pixels (0 to 1000).
    #[arg(long, value_name = "px", allow_hyphen_values = true)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feather: Option<f64>,
    /// Shrinks (positive) or grows (negative) the matte, in timeline pixels.
    #[arg(long, value_name = "px", allow_hyphen_values = true)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choke: Option<f64>,
    /// Mask with the matte's inverse.
    #[arg(long)]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub invert: bool,
}

/// Remove an item's mask, with the keyframes of its params.
#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RemoveArgs {
    #[arg(value_name = "i")]
    pub item: String,
}

pub fn name(cmd: &MaskCmd) -> &'static str {
    match cmd {
        MaskCmd::Set(_) => "mask.set",
        MaskCmd::Remove(_) => "mask.remove",
    }
}

pub fn plan(b: &mut Builder<'_>, cmd: &MaskCmd) -> Result<Value, CoreError> {
    match cmd {
        MaskCmd::Set(a) => {
            let mask = Mask {
                matte: a.matte.clone(),
                feather: a.feather.unwrap_or(0.0),
                choke: a.choke.unwrap_or(0.0),
                invert: a.invert,
            };
            b.push(Op::MaskSet(MaskSet {
                item: a.item.clone(),
                mask: mask.clone(),
                keyframes: Default::default(),
            }))?;
            Ok(json!({ "item": a.item, "mask": mask }))
        }
        MaskCmd::Remove(a) => {
            b.push(Op::MaskRemove(MaskRemove {
                item: a.item.clone(),
            }))?;
            Ok(json!({ "item": a.item }))
        }
    }
}
