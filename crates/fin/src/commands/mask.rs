//! `fin mask set|remove` (plan 6D Task 5): sets or replaces an item's whole mask, matte `aN`
//! (a `matte` asset: `fin asset add --matte`) with feather and choke in timeline pixels and
//! invert; or takes it off with the keyframes of its params. One op each, `mask.set` and
//! `mask.remove`; the core judges the matte.
//!
//! `fin mask add|update|move|drop|ls` (arch D47, #314): the item's mask list beside it. `add`
//! binds `$mk` to an entry whose source is one of `--matte <aN>`, `--shape rect|ellipse` (with
//! `--center`, `--size`, `--rotation`, `--radius`) or `--track <tN>` (with `--channel`);
//! `update` gives an entry another source; `move` and `drop` reorder and remove one; `ls`
//! lists them. Entry params change with `fin param set <i> masks.<mk>.<param>=<v>`.

use clap::{Args, Subcommand};
use fin_core::{
    CoreError, Mask, MaskAdd, MaskDrop, MaskMode, MaskMove, MaskRemove, MaskSet, MaskSource,
    MaskSpec, MaskUpdate, MatteChannel, Op, ShapeKind, ShapeMask,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Builder;
use crate::output::usage;

#[derive(Debug, Clone, Subcommand, Serialize)]
#[serde(untagged)]
pub enum MaskCmd {
    Set(SetArgs),
    Remove(RemoveArgs),
    Add(AddArgs),
    Update(UpdateArgs),
    Move(MoveArgs),
    Drop(DropArgs),
    Ls(super::inspect::MaskLsArgs),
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

/// A mask list entry's source: exactly one of `matte`, `shape` or `track`.
#[derive(Debug, Clone, Default, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SourceArgs {
    /// A matte asset (kind matte): its luma is the coverage.
    #[arg(long, value_name = "aN")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matte: Option<String>,
    /// A shape: rect or ellipse.
    #[arg(long, value_name = "rect|ellipse")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<String>,
    /// A shape's centre, item-normalised `x,y` (default 0.5,0.5).
    #[arg(long, value_name = "x,y", allow_hyphen_values = true)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub center: Option<String>,
    /// A shape's size, item-normalised `w,h` (default 1,1).
    #[arg(long, value_name = "w,h")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<String>,
    /// A shape's rotation in degrees, clockwise.
    #[arg(long, value_name = "deg", allow_hyphen_values = true)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation: Option<f64>,
    /// A rectangle's corner radius, 0 to 1 of its shorter half-side.
    #[arg(long, value_name = "r")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
    /// Another video track of the item's timeline: its composite is the matte.
    #[arg(long, value_name = "tN")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track: Option<String>,
    /// A track matte's channel: alpha (default) or luma.
    #[arg(long, value_name = "alpha|luma")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
}

/// Add a mask to an item's mask list (after its legacy mask, in list order); binds $mk.
#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddArgs {
    #[arg(value_name = "i")]
    pub item: String,
    #[command(flatten)]
    #[serde(flatten)]
    pub source: SourceArgs,
    /// How it combines with the masks before it: add, subtract or intersect (default).
    #[arg(long, value_name = "add|subtract|intersect")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// Edge softness in timeline pixels (0 to 1000).
    #[arg(long, value_name = "px", allow_hyphen_values = true)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feather: Option<f64>,
    /// Shrinks (positive) or grows (negative) the edge, in timeline pixels.
    #[arg(long, value_name = "px", allow_hyphen_values = true)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choke: Option<f64>,
    /// Mask with the coverage's inverse.
    #[arg(long)]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub invert: bool,
    /// Place in the item's mask list, from 0 (default: last).
    #[arg(long, value_name = "n")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<u32>,
}

/// Give a mask list entry another source; its id, mode, feather, choke and the keyframes of
/// the params the new source still has stay.
#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateArgs {
    #[arg(value_name = "i")]
    pub item: String,
    #[arg(value_name = "mkN")]
    pub mask: String,
    #[command(flatten)]
    #[serde(flatten)]
    pub source: SourceArgs,
}

/// Move a mask list entry to another place in its item's list.
#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MoveArgs {
    #[arg(value_name = "i")]
    pub item: String,
    #[arg(value_name = "mkN")]
    pub mask: String,
    /// The new place in the item's mask list, from 0.
    #[arg(long, value_name = "n")]
    pub index: u32,
}

/// Drop a mask list entry, with the keyframes of its params.
#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DropArgs {
    #[arg(value_name = "i")]
    pub item: String,
    #[arg(value_name = "mkN")]
    pub mask: String,
}

pub fn name(cmd: &MaskCmd) -> &'static str {
    match cmd {
        MaskCmd::Set(_) => "mask.set",
        MaskCmd::Remove(_) => "mask.remove",
        MaskCmd::Add(_) => "mask.add",
        MaskCmd::Update(_) => "mask.update",
        MaskCmd::Move(_) => "mask.move",
        MaskCmd::Drop(_) => "mask.drop",
        MaskCmd::Ls(_) => "mask.ls",
    }
}

fn bad(flag: &str, value: &str, fix: &str) -> CoreError {
    usage(
        format!("--{flag} {value} is not valid"),
        json!({ "flag": flag, "value": value }),
        fix,
    )
}

/// `x,y` as a pair of finite numbers.
fn pair(flag: &str, s: &str) -> Result<[f64; 2], CoreError> {
    let fix = format!("give --{flag} as two numbers, x,y");
    let (a, b) = s.split_once(',').ok_or_else(|| bad(flag, s, &fix))?;
    let n = |t: &str| t.trim().parse::<f64>().ok().filter(|x| x.is_finite());
    match (n(a), n(b)) {
        (Some(x), Some(y)) => Ok([x, y]),
        _ => Err(bad(flag, s, &fix)),
    }
}

/// An enum value of the model by its wire name.
fn named<T: serde::de::DeserializeOwned>(flag: &str, s: &str, fix: &str) -> Result<T, CoreError> {
    serde_json::from_value(json!(s)).map_err(|_| bad(flag, s, fix))
}

/// The source the flags name: exactly one of `--matte`, `--shape`, `--track`, with only the
/// flags of that kind.
fn source(a: &SourceArgs) -> Result<MaskSource, CoreError> {
    let named_kinds = [a.matte.is_some(), a.shape.is_some(), a.track.is_some()];
    let shaped = a.center.is_some() || a.size.is_some() || a.rotation.is_some();
    if named_kinds.iter().filter(|x| **x).count() != 1
        || (a.shape.is_none() && (shaped || a.radius.is_some()))
        || (a.track.is_none() && a.channel.is_some())
    {
        return Err(usage(
            "a mask needs one source: --matte, --shape or --track",
            json!({ "source": a }),
            "give exactly one of --matte <aN>, --shape rect|ellipse or --track <tN>, with only \
             that kind's flags",
        ));
    }
    if let Some(matte) = &a.matte {
        return Ok(MaskSource::Matte {
            matte: matte.clone(),
        });
    }
    if let Some(track) = &a.track {
        let channel = match &a.channel {
            Some(c) => named("channel", c, "use alpha or luma")?,
            None => MatteChannel::Alpha,
        };
        return Ok(MaskSource::Track {
            track: track.clone(),
            channel,
        });
    }
    let shape: ShapeKind = named(
        "shape",
        a.shape.as_deref().unwrap_or(""),
        "use rect or ellipse",
    )?;
    Ok(MaskSource::Shape(ShapeMask {
        shape,
        center: a
            .center
            .as_deref()
            .map_or(Ok([0.5, 0.5]), |s| pair("center", s))?,
        size: a
            .size
            .as_deref()
            .map_or(Ok([1.0, 1.0]), |s| pair("size", s))?,
        rotation: a.rotation.unwrap_or(0.0),
        radius: a.radius.unwrap_or(0.0),
    }))
}

pub fn plan(b: &mut Builder<'_>, cmd: &MaskCmd, suffix: &str) -> Result<Value, CoreError> {
    match cmd {
        MaskCmd::Ls(_) => Err(super::inspect::not_a_write(name(cmd))),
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
        MaskCmd::Add(a) => {
            let mode: MaskMode = match &a.mode {
                Some(m) => named("mode", m, "use add, subtract or intersect")?,
                None => MaskMode::Intersect,
            };
            let spec = MaskSpec {
                source: source(&a.source)?,
                mode,
                feather: a.feather.unwrap_or(0.0),
                choke: a.choke.unwrap_or(0.0),
                invert: a.invert,
                enabled: true,
            };
            let id = super::builder::suffixed("$mk", suffix);
            b.push(
                MaskAdd {
                    item: a.item.clone(),
                    id: id.clone(),
                    mask: spec.clone(),
                    at: a.index,
                    keyframes: Default::default(),
                }
                .into(),
            )?;
            Ok(json!({ "item": a.item, "id": id, "index": a.index, "spec": spec }))
        }
        MaskCmd::Update(a) => {
            let source = source(&a.source)?;
            b.push(
                MaskUpdate {
                    item: a.item.clone(),
                    mask: a.mask.clone(),
                    source: source.clone(),
                    keyframes: Default::default(),
                }
                .into(),
            )?;
            Ok(json!({ "item": a.item, "id": a.mask, "source": source }))
        }
        MaskCmd::Move(a) => {
            b.push(
                MaskMove {
                    item: a.item.clone(),
                    mask: a.mask.clone(),
                    to: a.index,
                }
                .into(),
            )?;
            Ok(json!({ "item": a.item, "id": a.mask, "index": a.index }))
        }
        MaskCmd::Drop(a) => {
            b.push(
                MaskDrop {
                    item: a.item.clone(),
                    mask: a.mask.clone(),
                }
                .into(),
            )?;
            Ok(json!({ "item": a.item, "id": a.mask }))
        }
    }
}
