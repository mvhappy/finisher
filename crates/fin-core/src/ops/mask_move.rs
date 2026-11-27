//! `mask.move` (arch D47, #314): moves entry `mask` of an item's mask list to index `to` (the
//! index it has afterwards). A client's index past the end is `INVALID_RANGE`; an internal
//! apply (an undo's inverse re-run after other entries were dropped, and its replay) moves it
//! to the end. The change is the item's `masks.<mk>` and `masks` paths, so two moves of one
//! item's masks conflict (`SAME_PARAM`). The inverse moves it back.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::CoreError;
use crate::ids::IdAlloc;
use crate::model::Project;
use crate::ops::util::masks::{self, MASKS, entry_index, entry_path};
use crate::ops::util::{OpDiff, check_unlocked, invalid_range, item_index, wrong_op};
use crate::ops::{Bindings, Op};
use crate::rebase::{Footprint, Touch};
use crate::time::Rational;
use crate::tx::Diff;

/// `mask.move`: entry `mask` of `item` to index `to`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MaskMove {
    pub item: String,
    pub mask: String,
    pub to: u32,
}

impl From<MaskMove> for Op {
    fn from(op: MaskMove) -> Op {
        Op::MaskMove(op)
    }
}

/// The inverse is one `mask.move`.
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
    let Op::MaskMove(m) = op else {
        return Err(wrong_op(op));
    };
    let item = bindings.resolve(&m.item)?;
    let mk = bindings.resolve(&m.mask)?;
    let (ti, ci) = item_index(project, &item)?;
    let it = &ti.get(project).items[ci];
    let from = entry_index(it, &mk)?;
    let len = it.common.masks.len();
    if m.to as usize >= len && !bindings.internal() {
        let max = len - 1;
        return Err(invalid_range(
            format!("item {item} has {len} masks: there is no index {}", m.to),
            json!({ "item": item, "to": m.to, "min": 0, "max": max }),
            format!("use an index from 0 to {max}"),
        ));
    }
    check_unlocked(ti.get(project), Some(&item), bindings)?;
    let track = ti.get_mut(project);
    let list = &mut track.items[ci].common.masks;
    let entry = list.remove(from);
    let to = (m.to as usize).min(list.len());
    list.insert(to, entry);
    let track_id = track.id.clone();
    masks::record(diff, &track_id, &item, Some(&mk), &Default::default());
    Ok(vec![
        MaskMove {
            item,
            mask: mk,
            to: u32::try_from(from).unwrap_or(u32::MAX),
        }
        .into(),
    ])
}

/// Touches the item's `masks.<mk>` and `masks` (order) params.
pub(crate) fn footprint(op: &Op, op_diff: &Diff) -> Footprint {
    let mut f = Footprint::on(None, op_diff);
    if let Op::MaskMove(m) = op {
        f.touches
            .push((m.item.clone(), Touch::Param(entry_path(&m.mask))));
        f.touches.push((m.item.clone(), Touch::Param(MASKS.into())));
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
pub(crate) const NAME: &str = "mask.move";
/// Whether the op is produced only as an inverse and never accepted from clients.
pub(crate) const INTERNAL: bool = false;

/// Every id reference the op carries, mutably.
pub(crate) fn refs_mut(op: &mut Op) -> Vec<&mut String> {
    match op {
        Op::MaskMove(m) => vec![&mut m.item, &mut m.mask],
        _ => Vec::new(),
    }
}

/// Every id the op names (the fields [`refs_mut`] lists).
pub(crate) fn ids(op: &Op) -> Vec<&str> {
    match op {
        Op::MaskMove(m) => vec![&m.item, &m.mask],
        _ => Vec::new(),
    }
}

/// The placeholder the op binds to a newly allocated id, if any.
pub(crate) fn allocates(_: &Op) -> Option<&str> {
    None
}
