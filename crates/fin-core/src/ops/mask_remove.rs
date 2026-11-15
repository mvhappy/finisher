//! `mask.remove` (plan 6D Task 5): takes an item's mask off, with the keyframes that animate
//! its params (`mask.feather`, `mask.choke`). The inverse is `mask.set` of the mask with those
//! keyframes, as `effect.remove`'s `effect.restore` puts an effect's back. An item without a
//! mask is `NOT_FOUND` (kind `mask`); a locked track is policy. The changes are the item's
//! mask paths and one per removed key (`<path>#<key>`), like `mask.set`'s, so the footprint
//! touches the item's `mask` group and those params.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::ids::IdAlloc;
use crate::model::{Keyframe, Project};
use crate::ops::mask_set::{MASK, record_mask};
use crate::ops::util::{OpDiff, check_unlocked, item_index, not_found, wrong_op};
use crate::ops::{Bindings, MaskSet, Op};
use crate::rebase::{Footprint, Touch};
use crate::time::Rational;
use crate::tx::Diff;

/// `mask.remove`: takes the mask of `item` off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MaskRemove {
    pub item: String,
}

impl From<MaskRemove> for Op {
    fn from(op: MaskRemove) -> Op {
        Op::MaskRemove(op)
    }
}

/// The inverse is one `mask.set`.
pub(crate) fn inverse_len(_op: &Op, _own: &Diff) -> usize {
    1
}

pub(crate) fn apply(
    project: &mut Project,
    op: &Op,
    bindings: &mut Bindings,
    _ids: &mut dyn IdAlloc,
    diff: &mut OpDiff<'_>,
) -> Result<Vec<Op>, CoreError> {
    let Op::MaskRemove(r) = op else {
        return Err(wrong_op(op));
    };
    let id = bindings.resolve(&r.item)?;
    let (ti, ci) = item_index(project, &id)?;
    if ti.get(project).items[ci].common.mask.is_none() {
        return Err(not_found("mask", &id).with_fix(format!("item {id} has no mask to remove")));
    }
    check_unlocked(ti.get(project), Some(&id), bindings)?;
    let track = ti.get_mut(project);
    let track_id = track.id.clone();
    let common = &mut track.items[ci].common;
    let Some(mask) = common.mask.take() else {
        return Err(not_found("mask", &id));
    };
    let paths: Vec<String> = common
        .keyframes
        .keys()
        .filter(|p| p.starts_with("mask."))
        .cloned()
        .collect();
    let mut keyframes: BTreeMap<String, Vec<Keyframe>> = BTreeMap::new();
    for p in paths {
        if let Some(k) = common.keyframes.remove(&p) {
            keyframes.insert(p, k);
        }
    }
    record_mask(diff, &track_id, &id, &keyframes);
    Ok(vec![
        MaskSet {
            item: id,
            mask,
            keyframes,
        }
        .into(),
    ])
}

/// Touches the item's `mask` group (its diff adds each mask path and removed key).
pub(crate) fn footprint(op: &Op, op_diff: &Diff) -> Footprint {
    let mut f = Footprint::on(None, op_diff);
    if let Op::MaskRemove(r) = op {
        f.touches.push((r.item.clone(), Touch::Param(MASK.into())));
    }
    f
}

/// No timeline positions.
pub(crate) fn positions_mut(_op: &mut Op) -> Vec<(String, &mut Rational)> {
    Vec::new()
}

/// No item-relative values.
pub(crate) fn offsets_mut(_op: &mut Op) -> Vec<(String, &mut Rational)> {
    Vec::new()
}

/// The wire name.
pub(crate) const NAME: &str = "mask.remove";
/// Whether the op is produced only as an inverse and never accepted from clients.
pub(crate) const INTERNAL: bool = false;

/// Every id reference the op carries, mutably.
pub(crate) fn refs_mut(op: &mut Op) -> Vec<&mut String> {
    match op {
        Op::MaskRemove(r) => vec![&mut r.item],
        _ => Vec::new(),
    }
}

/// Every id the op names (the fields [`refs_mut`] lists).
pub(crate) fn ids(op: &Op) -> Vec<&str> {
    match op {
        Op::MaskRemove(r) => vec![&r.item],
        _ => Vec::new(),
    }
}

/// The placeholder the op binds to a newly allocated id, if any.
pub(crate) fn allocates(_: &Op) -> Option<&str> {
    None
}
