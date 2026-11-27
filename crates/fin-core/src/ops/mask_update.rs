//! `mask.update` (arch D47, #314): replaces the source of entry `mask` of an item's mask list.
//! The id, mode, `feather`, `choke`, `invert` and `enabled` stay, and so do the keyframes of
//! every param the new source still has; changing the kind removes the keyframes of the params
//! the new kind lacks (a shape's `center`, `size`, `rotation`, `radius`). The inverse is
//! `mask.update` of the previous source carrying those keyframes back (internal), so undo is
//! exact. The source is checked as `mask.add`'s, and a track matte on the graph after the op.
//! The changes and footprint are `mask.add`'s.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::ids::IdAlloc;
use crate::model::{Keyframe, MaskSource, Project};
use crate::ops::util::masks::{
    self, MASKS, check_domain, check_restored_keys, check_source, entry_index, entry_path,
    take_keys,
};
use crate::ops::util::{OpDiff, check_unlocked, item_index, wrong_op};
use crate::ops::{Bindings, Op};
use crate::rebase::{Footprint, Touch};
use crate::time::Rational;
use crate::tx::Diff;

/// `mask.update`: entry `mask` of `item` reads `source`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MaskUpdate {
    pub item: String,
    pub mask: String,
    pub source: MaskSource,
    // Internal (the inverse of a kind change): the keyframes the change removed, put back.
    // Not a doc comment: a `$ref` with a sibling description would be inlined in the TS.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub keyframes: BTreeMap<String, Vec<Keyframe>>,
}

impl From<MaskUpdate> for Op {
    fn from(op: MaskUpdate) -> Op {
        Op::MaskUpdate(Box::new(op))
    }
}

/// The inverse is one `mask.update`.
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
    let Op::MaskUpdate(u) = op else {
        return Err(wrong_op(op));
    };
    let item = bindings.resolve(&u.item)?;
    let mk = bindings.resolve(&u.mask)?;
    let (ti, ci) = item_index(project, &item)?;
    let index = entry_index(&ti.get(project).items[ci], &mk)?;
    check_unlocked(ti.get(project), Some(&item), bindings)?;
    check_domain(ti.get(project), &item, bindings)?;
    let source = check_source(project, &item, &u.source, bindings)?;
    let restored = {
        let it = &ti.get(project).items[ci];
        let mut entry = it.common.masks[index].clone();
        entry.source = source.clone();
        // The keys the new kind lacks are taken before the restored ones are judged.
        let mut it = it.clone();
        take_keys(&mut it.common.keyframes, &mk, |p| entry.has_param(p));
        check_restored_keys(&u.keyframes, &it, &entry, bindings)?
    };
    let timeline = masks::timeline_id(project, ti);
    let track = ti.get_mut(project);
    let track_id = track.id.clone();
    let common = &mut track.items[ci].common;
    let old = std::mem::replace(&mut common.masks[index].source, source);
    let new = &common.masks[index];
    let keep: Vec<&str> = crate::model::MASK_ENTRY_PARAMS
        .iter()
        .chain(new.source.params())
        .copied()
        .collect();
    let taken = take_keys(&mut common.keyframes, &mk, |p| keep.contains(&p));
    let mut changed = taken.clone();
    changed.extend(restored.clone());
    masks::record(diff, &track_id, &item, Some(&mk), &changed);
    common.keyframes.extend(restored);
    masks::check_graph(project, [timeline.as_str()])?;
    Ok(vec![
        MaskUpdate {
            item,
            mask: mk,
            source: old,
            keyframes: taken,
        }
        .into(),
    ])
}

/// Touches the item's `masks.<mk>` and `masks` params; uses the matte asset or track.
pub(crate) fn footprint(op: &Op, op_diff: &Diff) -> Footprint {
    let mut f = Footprint::on(None, op_diff);
    if let Op::MaskUpdate(u) = op {
        f.touches
            .push((u.item.clone(), Touch::Param(entry_path(&u.mask))));
        f.touches.push((u.item.clone(), Touch::Param(MASKS.into())));
        f.uses.extend(u.source.id().map(str::to_string));
    }
    f
}

/// No timeline positions.
pub(crate) fn positions_mut(_op: &mut Op) -> Vec<(String, &mut Rational)> {
    Vec::new()
}

/// Every restored keyframe's `at`, relative to the item (4C Decision 16).
pub(crate) fn offsets_mut(op: &mut Op) -> Vec<(String, &mut Rational)> {
    match op {
        Op::MaskUpdate(u) => {
            let item = u.item.clone();
            u.keyframes
                .values_mut()
                .flatten()
                .map(|k| (item.clone(), &mut k.at))
                .collect()
        }
        _ => Vec::new(),
    }
}

/// The wire name.
pub(crate) const NAME: &str = "mask.update";
/// Whether the op is produced only as an inverse and never accepted from clients.
pub(crate) const INTERNAL: bool = false;

/// Every id reference the op carries, mutably: the item, the entry, the source's asset or
/// track, and each restored key's id and the asset its value names.
pub(crate) fn refs_mut(op: &mut Op) -> Vec<&mut String> {
    match op {
        Op::MaskUpdate(u) => {
            let MaskUpdate {
                item,
                mask,
                source,
                keyframes,
            } = &mut **u;
            let mut out = vec![item, mask];
            out.extend(source.refs_mut());
            for k in keyframes.values_mut().flatten() {
                out.push(&mut k.id);
                out.extend(k.value.asset_mut());
            }
            out
        }
        _ => Vec::new(),
    }
}

/// Every id the op names (the fields [`refs_mut`] lists).
pub(crate) fn ids(op: &Op) -> Vec<&str> {
    match op {
        Op::MaskUpdate(u) => {
            let mut out = vec![u.item.as_str(), u.mask.as_str()];
            out.extend(u.source.id());
            for k in u.keyframes.values().flatten() {
                out.push(k.id.as_str());
                out.extend(k.value.asset());
            }
            out
        }
        _ => Vec::new(),
    }
}

/// The placeholder the op binds to a newly allocated id, if any.
pub(crate) fn allocates(_: &Op) -> Option<&str> {
    None
}
