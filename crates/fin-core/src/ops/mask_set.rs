//! `mask.set` (plan 6D Task 5, spec §11.3): sets or replaces the whole mask of an item: its
//! `matte` (a `matte` asset id, `$`-bound in a transaction), `feather`, `choke` and `invert`.
//! The keyframes that animate the mask's params (`mask.feather`, `mask.choke`) stay on a
//! replace. The inverse is `mask.set` of the previous mask, or `mask.remove` when there was
//! none, so it is exact.
//!
//! - From a client the matte must name an asset (`NOT_FOUND`) of kind `matte` (`INVALID_OP`
//!   with a fix): `mask.matte` is no registry param, so this is the one place a matte id is
//!   judged. Internal and replay applies (an undo putting back the previous mask) take it as
//!   it was: an old free string that names no asset comes back as it was (Decision 2).
//! - `feather` and `choke` must be finite (structural) and within the registry's ranges of
//!   `mask.feather`/`mask.choke` (policy, `INVALID_RANGE`); a locked track is policy.
//! - `keyframes` (internal: the inverse of `mask.remove`) puts the `mask.*` keyframes it took
//!   back with the mask, onto an item without one; clients sending them get `INVALID_OP`.
//! - The changes are the item's `mask.matte|feather|choke|invert` paths (and one per restored
//!   key, `<path>#<key>`), so the footprint touches those params of the item, and the `mask`
//!   group itself: two masks set on one item conflict (`SAME_PARAM`), and so do a mask and a
//!   concurrent `param.set` of one of its params; an effect edit of the same item merges.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::CoreError;
use crate::ids::IdAlloc;
use crate::model::{AssetKind, Keyframe, Mask, ParamValue, Project};
use crate::ops::util::keys::{check_key_lists, key_param};
use crate::ops::util::{
    OpDiff, asset, check_mask_domain, check_unlocked, item_index, normalize_interp,
    normalize_value, wrong_op,
};
use crate::ops::{Bindings, MaskRemove, Op};
use crate::params::{self, Scope};
use crate::rebase::{Footprint, Touch};
use crate::time::Rational;
use crate::tx::Diff;

/// The item paths a mask's change records, in this order.
pub(crate) const MASK_PATHS: [&str; 4] =
    ["mask.matte", "mask.feather", "mask.choke", "mask.invert"];

/// The parameter group a mask op touches as a whole.
pub(crate) const MASK: &str = "mask";

/// The animatable mask params: the only paths whose keyframes a mask carries.
const ANIMATED: [&str; 2] = ["mask.feather", "mask.choke"];

/// `mask.set`: `mask` on `item`, replacing any mask it had.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MaskSet {
    pub item: String,
    pub mask: Mask,
    // Internal (the inverse of `mask.remove`): the `mask.*` keyframes put back with the mask.
    // Not a doc comment: a `$ref` with a sibling description would be inlined in the TS.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub keyframes: BTreeMap<String, Vec<Keyframe>>,
}

impl From<MaskSet> for Op {
    fn from(op: MaskSet) -> Op {
        Op::MaskSet(op)
    }
}

fn payload(op: &Op) -> Result<&MaskSet, CoreError> {
    match op {
        Op::MaskSet(s) => Ok(s),
        _ => Err(wrong_op(op)),
    }
}

/// Records the mask's paths of `item` on `track` (and one per key of `keyframes`).
pub(crate) fn record_mask(
    diff: &mut OpDiff<'_>,
    track: &str,
    item: &str,
    keyframes: &BTreeMap<String, Vec<Keyframe>>,
) {
    for p in MASK_PATHS {
        diff.record_path(track, item, p);
    }
    for (path, keys) in keyframes {
        for k in keys {
            diff.record_path(track, item, &key_param(path, &k.id));
        }
    }
}

/// `INVALID_OP` (with a fix) unless `id` names an asset of kind `matte`; `NOT_FOUND` when it
/// names none.
fn check_matte(project: &Project, item: &str, id: &str) -> Result<(), CoreError> {
    let a = asset(project, id)?;
    if a.kind == AssetKind::Matte {
        return Ok(());
    }
    let kind = serde_json::to_value(a.kind)
        .ok()
        .and_then(|k| k.as_str().map(str::to_string))
        .unwrap_or_default();
    Err(CoreError::new(
        "INVALID_OP",
        format!("asset {id} is a {kind} asset, not a matte"),
    )
    .with_details(json!({ "item": item, "asset": id, "kind": kind }))
    .with_fix("add the matte video with `fin asset add --matte <file>` and name that asset"))
}

/// `mask`'s numbers made canonical (finite, `-0.0` → `0.0`; structural) and, under policy,
/// within their registry ranges.
fn check_values(mask: &mut Mask, bindings: &Bindings) -> Result<(), CoreError> {
    for (path, v) in [
        ("mask.feather", &mut mask.feather),
        ("mask.choke", &mut mask.choke),
    ] {
        let mut value = ParamValue::Number(*v);
        normalize_value(path, &mut value)?;
        if bindings.policy()
            && let Some(spec) = params::specs()
                .iter()
                .find(|s| s.path == path && matches!(s.scope, Scope::Item { .. }))
        {
            params::check_range(spec, path, &value)?;
        }
        if let ParamValue::Number(x) = value {
            *v = x;
        }
    }
    Ok(())
}

/// The restored keyframes made canonical and checked against the item's (structural): only
/// an internal apply carries them, only the animatable mask paths, onto an item without a
/// mask or keys there.
fn check_keyframes(
    s: &MaskSet,
    item: &crate::model::Item,
    bindings: &Bindings,
) -> Result<BTreeMap<String, Vec<Keyframe>>, CoreError> {
    if s.keyframes.is_empty() {
        return Ok(BTreeMap::new());
    }
    let refuse = |message: String| {
        CoreError::new("INVALID_OP", message).with_details(json!({ "item": item.id }))
    };
    if !bindings.internal() {
        return Err(
            refuse("mask.set carries keyframes only as an undo's".into())
                .with_fix("set the mask without keyframes, then animate it with keyframe.set"),
        );
    }
    if item.common.mask.is_some() {
        return Err(refuse(format!(
            "item {} has a mask: keyframes come back only with a mask that was removed",
            item.id
        )));
    }
    let mut keyframes = s.keyframes.clone();
    if let Some(p) = keyframes
        .keys()
        .find(|p| !ANIMATED.contains(&p.as_str()) || item.common.keyframes.contains_key(*p))
    {
        return Err(refuse(format!(
            "keyframes at {p} are not the mask's to restore"
        )));
    }
    let held = item
        .common
        .keyframes
        .values()
        .flatten()
        .map(|k| k.id.as_str());
    check_key_lists(&keyframes, held, !bindings.policy())?;
    for (path, keys) in &mut keyframes {
        for k in keys {
            normalize_value(path, &mut k.value)?;
            normalize_interp(path, &mut k.interp)?;
        }
    }
    Ok(keyframes)
}

/// The inverse is one `mask.set` or `mask.remove`.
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
    let s = payload(op)?;
    let id = bindings.resolve(&s.item)?;
    let (ti, ci) = item_index(project, &id)?;
    let mut mask = s.mask.clone();
    mask.matte = bindings.resolve(&mask.matte)?;
    if !bindings.internal() {
        check_matte(project, &id, &mask.matte)?;
    }
    check_values(&mut mask, bindings)?;
    let keyframes = check_keyframes(s, &ti.get(project).items[ci], bindings)?;
    check_unlocked(ti.get(project), Some(&id), bindings)?;
    // Policy: the item must be one a mask can show on (an applied mask is not re-judged on replay).
    check_mask_domain(ti.get(project), &id, bindings)?;
    let track = ti.get_mut(project);
    let track_id = track.id.clone();
    let common = &mut track.items[ci].common;
    let old = common.mask.replace(mask);
    record_mask(diff, &track_id, &id, &keyframes);
    common.keyframes.extend(keyframes);
    Ok(vec![match old {
        Some(mask) => MaskSet {
            item: id,
            mask,
            keyframes: BTreeMap::new(),
        }
        .into(),
        None => MaskRemove { item: id }.into(),
    }])
}

/// Touches the item's `mask` group (its diff adds each mask path, and each restored key), and
/// uses the matte.
pub(crate) fn footprint(op: &Op, op_diff: &Diff) -> Footprint {
    let mut f = Footprint::on(None, op_diff);
    if let Op::MaskSet(s) = op {
        f.touches.push((s.item.clone(), Touch::Param(MASK.into())));
        f.uses.push(s.mask.matte.clone());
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
        Op::MaskSet(s) => {
            let item = s.item.clone();
            s.keyframes
                .values_mut()
                .flatten()
                .map(|k| (item.clone(), &mut k.at))
                .collect()
        }
        _ => Vec::new(),
    }
}

/// The wire name.
pub(crate) const NAME: &str = "mask.set";
/// Whether the op is produced only as an inverse and never accepted from clients.
pub(crate) const INTERNAL: bool = false;

/// Every id reference the op carries, mutably: the item, the matte, and each restored key's id
/// and the asset its value names.
pub(crate) fn refs_mut(op: &mut Op) -> Vec<&mut String> {
    match op {
        Op::MaskSet(s) => {
            let MaskSet {
                item,
                mask,
                keyframes,
            } = s;
            let mut out = vec![item, &mut mask.matte];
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
        Op::MaskSet(s) => {
            let mut out = vec![s.item.as_str(), s.mask.matte.as_str()];
            for k in s.keyframes.values().flatten() {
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
