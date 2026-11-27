//! `mask.add` (arch D47, #314; plan arch-vocabularies Task 6): an entry on an item's mask list,
//! appended or at index `at`. Its id (`$mk` → `mk<n>`) comes from the project-wide mask counter;
//! entries are addressed as `(item, mask)`, since a split copies them with their ids. The
//! legacy `mask` slot is untouched (`mask.set|remove` keep it).
//!
//! - The source is checked by [`crate::ops::util::masks::check_source`]: a matte's asset exists
//!   (every mode) and is a `matte` (from a client); a shape's numbers are finite and in range;
//!   a kind this build does not know is refused from a client and kept from a record or an
//!   undo. A track matte is checked on the graph after the op (`INVALID_OP`, `MASK_CYCLE`).
//! - An item on an audio track takes none (policy, `INVALID_OP`); a locked track is policy; an
//!   `at` past the end is `INVALID_RANGE` from a client, the end internally.
//! - Internal (the inverse of `mask.drop`): a literal id (unique on the item) and the
//!   `masks.<mk>.*` keyframes the drop took, put back with it.
//! - The changes are the item's `masks.<mk>` and `masks` (its order) paths, and one per restored
//!   key; the footprint touches both params of the item and uses the matte asset or track.
//!   The inverse is `mask.drop`.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::CoreError;
use crate::ids::{IdAlloc, IdKind};
use crate::model::{Keyframe, MaskSpec, Project};
use crate::ops::util::masks::{
    self, MASKS, check_domain, check_numbers, check_restored_keys, check_source, entry_path,
};
use crate::ops::util::{OpDiff, check_unlocked, invalid_range, item_index, wrong_op};
use crate::ops::{Bindings, MaskDrop, Op, check_literal};
use crate::rebase::{Footprint, Touch};
use crate::time::Rational;
use crate::tx::Diff;

/// `mask.add`: `mask` on `item` as entry `id`, at index `at` (appended when absent).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MaskAdd {
    pub item: String,
    pub id: String,
    pub mask: MaskSpec,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "u32")]
    pub at: Option<u32>,
    // Internal (the inverse of `mask.drop`): the `masks.<mk>.*` keyframes put back with it.
    // Not a doc comment: a `$ref` with a sibling description would be inlined in the TS.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub keyframes: BTreeMap<String, Vec<Keyframe>>,
}

impl From<MaskAdd> for Op {
    fn from(op: MaskAdd) -> Op {
        Op::MaskAdd(Box::new(op))
    }
}

/// The inverse is one `mask.drop`.
pub(crate) fn inverse_len(_op: &Op, _own: &Diff) -> usize {
    1
}

/// The entry's id: a placeholder bound to a new `mk<n>`, or (internal) a literal one new on
/// the item.
fn entry_id(
    project: &Project,
    a: &MaskAdd,
    taken: &[String],
    bindings: &mut Bindings,
    ids: &mut dyn IdAlloc,
) -> Result<String, CoreError> {
    if a.id.starts_with('$') {
        return bindings.create(project, &a.id, IdKind::Mask, ids);
    }
    if !bindings.internal() {
        return Err(CoreError::new(
            "INVALID_OP",
            "new entities are named with `$name` placeholders",
        )
        .with_details(json!({ "id": a.id }))
        .with_fix(format!(
            "use a placeholder such as ${}; the server allocates the id",
            a.id
        )));
    }
    if !bindings.policy() {
        check_literal(&a.id, IdKind::Mask)?;
    }
    if taken.contains(&a.id) {
        return Err(CoreError::new(
            "DUPLICATE_ID",
            format!("item {} already has mask {}", a.item, a.id),
        )
        .with_details(json!({ "id": a.id, "item": a.item })));
    }
    Ok(a.id.clone())
}

pub(crate) fn apply(
    project: &mut Project,
    op: &Op,
    bindings: &mut Bindings,
    ids: &mut dyn IdAlloc,
    diff: &mut OpDiff<'_>,
) -> Result<Vec<Op>, CoreError> {
    let Op::MaskAdd(a) = op else {
        return Err(wrong_op(op));
    };
    let item = bindings.resolve(&a.item)?;
    let (ti, ci) = item_index(project, &item)?;
    let it = &ti.get(project).items[ci];
    let len = it.common.masks.len();
    let index = match a.at {
        Some(at) if at as usize > len && !bindings.internal() => {
            return Err(invalid_range(
                format!("item {item} has {len} masks: there is no index {at}"),
                json!({ "item": item, "at": at, "min": 0, "max": len }),
                format!("use an index from 0 to {len}, or none to append"),
            ));
        }
        Some(at) => (at as usize).min(len),
        None => len,
    };
    check_unlocked(ti.get(project), Some(&item), bindings)?;
    check_domain(ti.get(project), &item, bindings)?;
    let source = check_source(project, &item, &a.mask.source, bindings)?;
    let taken: Vec<String> = it.common.masks.iter().map(|m| m.id.clone()).collect();
    let mk = entry_id(project, a, &taken, bindings, ids)?;
    let mut entry = MaskSpec {
        source,
        ..a.mask.clone()
    }
    .entry(mk.clone());
    check_numbers(&mut entry, bindings)?;
    let keyframes =
        check_restored_keys(&a.keyframes, &ti.get(project).items[ci], &entry, bindings)?;
    let timeline = masks::timeline_id(project, ti);
    let track = ti.get_mut(project);
    let track_id = track.id.clone();
    let common = &mut track.items[ci].common;
    common.masks.insert(index, entry);
    masks::record(diff, &track_id, &item, Some(&mk), &keyframes);
    common.keyframes.extend(keyframes);
    masks::check_graph(project, [timeline.as_str()])?;
    Ok(vec![MaskDrop { item, mask: mk }.into()])
}

/// Touches the item's `masks.<mk>` and `masks` (order) params; uses the matte asset or track.
pub(crate) fn footprint(op: &Op, op_diff: &Diff) -> Footprint {
    let mut f = Footprint::on(None, op_diff);
    if let Op::MaskAdd(a) = op {
        f.touches
            .push((a.item.clone(), Touch::Param(entry_path(&a.id))));
        f.touches.push((a.item.clone(), Touch::Param(MASKS.into())));
        f.uses.extend(a.mask.source.id().map(str::to_string));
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
        Op::MaskAdd(a) => {
            let item = a.item.clone();
            a.keyframes
                .values_mut()
                .flatten()
                .map(|k| (item.clone(), &mut k.at))
                .collect()
        }
        _ => Vec::new(),
    }
}

/// The wire name.
pub(crate) const NAME: &str = "mask.add";
/// Whether the op is produced only as an inverse and never accepted from clients.
pub(crate) const INTERNAL: bool = false;

/// Every id reference the op carries, mutably: the item, the entry's id, its source's asset or
/// track, and each restored key's id and the asset its value names.
pub(crate) fn refs_mut(op: &mut Op) -> Vec<&mut String> {
    match op {
        Op::MaskAdd(a) => {
            let MaskAdd {
                item,
                id,
                mask,
                keyframes,
                ..
            } = &mut **a;
            let mut out = vec![item, id];
            out.extend(mask.source.refs_mut());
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
        Op::MaskAdd(a) => {
            let mut out = vec![a.item.as_str(), a.id.as_str()];
            out.extend(a.mask.source.id());
            for k in a.keyframes.values().flatten() {
                out.push(k.id.as_str());
                out.extend(k.value.asset());
            }
            out
        }
        _ => Vec::new(),
    }
}

/// The placeholder the op binds to a newly allocated id, if any.
pub(crate) fn allocates(op: &Op) -> Option<&str> {
    match op {
        Op::MaskAdd(a) => Some(a.id.as_str()).filter(|id| id.starts_with('$')),
        _ => None,
    }
}
