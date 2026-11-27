//! `mask.drop` (arch D47, #314): takes entry `mask` off an item's mask list, with the keyframes
//! that animate its params (`masks.<mk>.*`). The inverse is an internal `mask.add` of the entry
//! with its literal id, at its index, with those keyframes, as `mask.remove`'s `mask.set` puts
//! the legacy mask's back. An entry the item lacks is `NOT_FOUND` (kind `mask`); a locked
//! track is policy. The changes are the item's `masks.<mk>` and `masks` paths and one per
//! removed key; the footprint touches both params.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::ids::IdAlloc;
use crate::model::Project;
use crate::ops::util::masks::{self, MASKS, entry_index, entry_path, take_keys};
use crate::ops::util::{OpDiff, check_unlocked, item_index, wrong_op};
use crate::ops::{Bindings, MaskAdd, Op};
use crate::rebase::{Footprint, Touch};
use crate::time::Rational;
use crate::tx::Diff;

/// `mask.drop`: entry `mask` off `item`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MaskDrop {
    pub item: String,
    pub mask: String,
}

impl From<MaskDrop> for Op {
    fn from(op: MaskDrop) -> Op {
        Op::MaskDrop(op)
    }
}

/// The inverse is one `mask.add`.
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
    let Op::MaskDrop(d) = op else {
        return Err(wrong_op(op));
    };
    let item = bindings.resolve(&d.item)?;
    let mk = bindings.resolve(&d.mask)?;
    let (ti, ci) = item_index(project, &item)?;
    let index = entry_index(&ti.get(project).items[ci], &mk)?;
    check_unlocked(ti.get(project), Some(&item), bindings)?;
    let track = ti.get_mut(project);
    let track_id = track.id.clone();
    let common = &mut track.items[ci].common;
    let entry = common.masks.remove(index);
    let keyframes = take_keys(&mut common.keyframes, &mk, |_| false);
    masks::record(diff, &track_id, &item, Some(&mk), &keyframes);
    Ok(vec![
        MaskAdd {
            item,
            id: mk,
            mask: entry.spec(),
            at: Some(u32::try_from(index).unwrap_or(u32::MAX)),
            keyframes,
        }
        .into(),
    ])
}

/// Touches the item's `masks.<mk>` and `masks` (order) params.
pub(crate) fn footprint(op: &Op, op_diff: &Diff) -> Footprint {
    let mut f = Footprint::on(None, op_diff);
    if let Op::MaskDrop(d) = op {
        f.touches
            .push((d.item.clone(), Touch::Param(entry_path(&d.mask))));
        f.touches.push((d.item.clone(), Touch::Param(MASKS.into())));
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
pub(crate) const NAME: &str = "mask.drop";
/// Whether the op is produced only as an inverse and never accepted from clients.
pub(crate) const INTERNAL: bool = false;

/// Every id reference the op carries, mutably.
pub(crate) fn refs_mut(op: &mut Op) -> Vec<&mut String> {
    match op {
        Op::MaskDrop(d) => vec![&mut d.item, &mut d.mask],
        _ => Vec::new(),
    }
}

/// Every id the op names (the fields [`refs_mut`] lists).
pub(crate) fn ids(op: &Op) -> Vec<&str> {
    match op {
        Op::MaskDrop(d) => vec![&d.item, &d.mask],
        _ => Vec::new(),
    }
}

/// The placeholder the op binds to a newly allocated id, if any.
pub(crate) fn allocates(_: &Op) -> Option<&str> {
    None
}
