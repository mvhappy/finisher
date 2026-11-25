//! `effect.add`: adds an effect of a registry kind to an item (plan 4C Decision 27), appended or
//! at index `at`, with sparse initial params. Its id (`$fx` → `fx<n>`) comes from the
//! project-wide effect counter; the effect is addressed as `(item, effect)` (`<item>/<fx>`,
//! Decision 10), since a split copies effects with their ids.
//!
//! An `at` past the end is structural (`INVALID_RANGE`); an unknown kind is client policy
//! (`PARAM_UNKNOWN {reason: notYet}`; internal applies and replay take it within the bounds of
//! [`crate::ops::util::kind_params`]: at most 256 params, names, finite floats, existing
//! assets); for a known kind each param must be one of its (structural) with a value of its
//! shape (structural) and range (policy). `enabled` is not a param: added effects are
//! enabled (`param.set effects.<fx>.enabled` turns one off). The change is the effect's
//! `added`, plus the item's `effects` order when `at` is given; the inverse is `effect.remove`.
//! A registry kind's domain must match the item's track (plan 6C Decision 13): a visual effect
//! on an item of an audio track, and an audio effect (`eq`, `compressor`, `gate`, `deEsser`)
//! on an item of any other track, are `TRACK_KIND_MISMATCH` (policy, `check_effect_domains`,
//! shared with `effect.restore`, `item.move` and `item.restore`); an audio effect on an
//! audio-track item that is not a clip (a nested item) is `INVALID_OP` until nested-bus
//! processing exists. An unknown kind has no domain and is judged by the kind check alone.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::CoreError;
use crate::ids::{IdAlloc, IdKind};
use crate::model::{Effect, ParamValue, Project};
use crate::ops::util::kind_params::{self, MAX_KIND_PARAMS};
use crate::ops::util::param_check::{about_item, check_value};
use crate::ops::util::{
    OpDiff, check_effect_domains, check_unlocked, invalid_range, item_index, wrong_op,
};
use crate::ops::{Bindings, EffectRemove, Op};
use crate::params::{self, ScopeOf};
use crate::rebase::{Footprint, Touch};
use crate::time::Rational;
use crate::tx::{ChangeKind, Diff, EntityKind};

/// The item path its effect order is recorded and judged under (Decision 20).
pub(crate) const EFFECTS: &str = "effects";

/// `effect.add`: an effect of `kind` on `item` at index `at` (appended when absent).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EffectAdd {
    pub item: String,
    pub id: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "u32")]
    pub at: Option<u32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, ParamValue>,
}

impl From<EffectAdd> for Op {
    fn from(op: EffectAdd) -> Op {
        Op::EffectAdd(op)
    }
}

fn payload(op: &Op) -> Result<&EffectAdd, CoreError> {
    match op {
        Op::EffectAdd(a) => Ok(a),
        _ => Err(wrong_op(op)),
    }
}

/// The checked params of `a`, values canonical and asset placeholders resolved.
fn checked_params(
    project: &Project,
    a: &EffectAdd,
    bindings: &Bindings,
) -> Result<BTreeMap<String, ParamValue>, CoreError> {
    // The reserved switch first: no update makes it a param, so a pack kind's `notYet` must
    // not mask it (#607).
    if a.params.contains_key("enabled") {
        let path = format!("effects.{}.enabled", a.id);
        return Err(CoreError::new(
            "PARAM_UNKNOWN",
            format!("{path}: enabled is not an effect param"),
        )
        .with_details(json!({ "path": path, "alternatives": [] }))
        .with_fix("an added effect is enabled; turn it off with param.set"));
    }
    let known = params::effect_kinds().contains(&a.kind.as_str());
    let mut out = BTreeMap::new();
    for (k, v) in &a.params {
        let path = format!("effects.{}.{k}", a.id);
        let mut v = v.clone();
        if known {
            let spec = params::find(&ScopeOf::Effect { kind: &a.kind }, k)?;
            check_value(project, spec, &path, &mut v, bindings)?;
        } else {
            // No spec: the structural bounds of `kind_params` only.
            kind_params::check_param_name(&path, k)?;
            kind_params::check_value(project, bindings, &path, &mut v)?;
        }
        out.insert(k.clone(), v);
    }
    if !known {
        let owner = format!("effect {}", a.id);
        kind_params::check_param_count(&owner, EFFECTS, out.len(), MAX_KIND_PARAMS)?;
        // An unknown (pack) kind has no spec until 8H: refused from a client only, so replay
        // and internal applies (undo, merge copies, a later schema's records) keep it. After
        // its params' structural bounds, which need no spec (#757).
        if bindings.policy() && !bindings.internal() {
            params::find(&ScopeOf::Effect { kind: &a.kind }, "")?;
        }
    }
    Ok(out)
}

/// The inverse is one `effect.remove`.
pub(crate) fn inverse_len(_op: &Op, _own: &Diff) -> usize {
    1
}

pub(crate) fn apply(
    project: &mut Project,
    op: &Op,
    bindings: &mut Bindings,
    ids: &mut dyn IdAlloc,
    diff: &mut OpDiff<'_>,
) -> Result<Vec<Op>, CoreError> {
    let a = payload(op)?;
    let item = bindings.resolve(&a.item)?;
    let (ti, ci) = item_index(project, &item)?;
    let len = ti.get(project).items[ci].common.effects.len();
    let index = match a.at {
        Some(at) if at as usize > len => {
            return Err(invalid_range(
                format!("item {item} has {len} effects: there is no index {at}"),
                json!({ "item": item, "at": at, "min": 0, "max": len }),
                format!("use an index from 0 to {len}, or none to append"),
            ));
        }
        Some(at) => at as usize,
        None => len,
    };
    check_unlocked(ti.get(project), Some(&item), bindings)?;
    check_effect_domains(
        ti.get(project),
        &ti.get(project).items[ci],
        [a.kind.as_str()],
        bindings,
    )?;
    let params = checked_params(project, a, bindings).map_err(|e| about_item(e, &item))?;
    let fx = bindings.create(project, &a.id, IdKind::Effect, ids)?;
    let effect = Effect {
        id: fx.clone(),
        kind: a.kind.clone(),
        enabled: true,
        params,
    };
    if kind_params::pack_kind(&a.kind) {
        // Names the item already keyframes under the effect's prefix count too.
        let held = &ti.get(project).items[ci].common.keyframes;
        kind_params::check_new_effect(&effect, held).map_err(|e| about_item(e, &item))?;
    }
    let track = ti.get_mut(project);
    track.items[ci].common.effects.insert(index, effect);
    let track_id = track.id.clone();
    diff.record_on(
        &track_id,
        EntityKind::Effect,
        &format!("{item}/{fx}"),
        ChangeKind::Added,
    );
    if a.at.is_some() {
        diff.record_path(&track_id, &item, EFFECTS);
    }
    Ok(vec![EffectRemove { item, effect: fx }.into()])
}

/// Creates `<item>/<fx>` and touches the item as a whole (so a re-run that fails on the
/// item's effect list blames it); an index touches the item's effect order.
pub(crate) fn footprint(op: &Op, op_diff: &Diff) -> Footprint {
    let mut f = Footprint::on(None, op_diff);
    if let Op::EffectAdd(a) = op {
        f.creates.push(format!("{}/{}", a.item, a.id));
        f.touches.push((a.item.clone(), Touch::Exists));
        f.uses.push(crate::ops::util::lists::effects(&a.item));
        f.uses.extend(
            a.params
                .values()
                .filter_map(ParamValue::asset)
                .map(str::to_string),
        );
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
pub(crate) const NAME: &str = "effect.add";
/// Whether the op is produced only as an inverse and never accepted from clients.
pub(crate) const INTERNAL: bool = false;

/// Every id reference the op carries, mutably: the item, the new id, assets its params name.
pub(crate) fn refs_mut(op: &mut Op) -> Vec<&mut String> {
    match op {
        Op::EffectAdd(a) => {
            let mut out = vec![&mut a.item, &mut a.id];
            out.extend(a.params.values_mut().filter_map(ParamValue::asset_mut));
            out
        }
        _ => Vec::new(),
    }
}

/// Every id the op names (the fields [`refs_mut`] lists).
pub(crate) fn ids(op: &Op) -> Vec<&str> {
    match op {
        Op::EffectAdd(a) => {
            let mut out = vec![a.item.as_str(), a.id.as_str()];
            out.extend(a.params.values().filter_map(ParamValue::asset));
            out
        }
        _ => Vec::new(),
    }
}

/// The placeholder the op binds to a newly allocated id, if any.
pub(crate) fn allocates(op: &Op) -> Option<&str> {
    match op {
        Op::EffectAdd(a) => Some(a.id.as_str()).filter(|id| id.starts_with('$')),
        _ => None,
    }
}
