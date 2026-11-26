//! The parameters of a kind-named entity (a generator item's `params`, schema 9, arch D47; an
//! effect of a pack's kind), before 8H pins the pack whose `ParamSpec`s validate them:
//! **policy-only**. A client edit of one (a set, a key set or removed) is
//! `INVALID_OP {reason: notYet}` for a generator's and `PARAM_UNKNOWN {reason: notYet}` for a
//! pack effect's ([`kind_gate`]; its `enabled` is the registry's bool switch, not a kind
//! param); replay and internal applies store any value of the shape, so a later
//! schema's records (or an undo) never fail or skip on them. The client's value rules
//! (`PARAM_ANIMATED`, Bézier ranges) never bind them: no client reaches them. Only
//! structural bounds hold in every mode, so a stored map stays bounded and addressable:
//!
//! - at most [`MAX_KIND_PARAMS`] parameters (`INVALID_OP`, `details.max`), counting the distinct
//!   names of its stored params and of the keyframes that animate it (`params.<name>`,
//!   `effects.<fx>.<name>`), incoming and already held, so keyframes cannot carry a map past
//!   the cap. An effect's `enabled` is its own switch, never a param: it is not counted, and a
//!   pack effect's `params` may not hold it (`INVALID_OP`, `details.path`);
//! - a name of 1 to [`MAX_PARAM_NAME_BYTES`] bytes with no `.`, no `#` and no control
//!   character (`INVALID_OP`, `details.path`): `params.<name>` is then one path segment, and
//!   no name collides with a key's `<path>#<key>` (`ops::util::keys::key_param`);
//! - every float finite (`INVALID_RANGE`, [`crate::ops::util::normalize_value`]), and an
//!   asset a value names exists once its placeholder resolves (`NOT_FOUND`).
//!
//! These bounds refuse no record already written. Before schema 9 (and on it before #314), an
//! effect of a kind this build has no spec for was refused whenever policy ran, from clients
//! and internal applies alike, and a known kind's params were registry paths; only replay
//! skipped the check, and replay re-runs committed records, which a policy apply wrote. So no
//! stored record or snapshot holds a pack effect or a generator, and the bounds need no
//! gate on the record's schema version.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::json;

use crate::error::CoreError;
use crate::model::{Effect, Item, ItemBody, Keyframe, ParamValue, Project};
use crate::ops::Bindings;
use crate::ops::util::param_check::about_item;
use crate::ops::util::{asset, normalize_value};
use crate::params::{ScopeOf, effect_path};

/// The most parameters a kind-named entity holds (structural).
pub(crate) const MAX_KIND_PARAMS: usize = 256;
/// The longest parameter name, in bytes (structural).
pub(crate) const MAX_PARAM_NAME_BYTES: usize = 64;

/// Whether `name` is a parameter name (module docs).
pub(crate) fn param_name_ok(name: &str) -> bool {
    (1..=MAX_PARAM_NAME_BYTES).contains(&name.len())
        && !name.contains(['.', '#'])
        && !name.chars().any(char::is_control)
}

/// `INVALID_OP` naming `path` (`<prefix>.<name>`) when `name` is not a parameter name.
pub(crate) fn check_param_name(path: &str, name: &str) -> Result<(), CoreError> {
    if param_name_ok(name) {
        return Ok(());
    }
    Err(CoreError::new(
        "INVALID_OP",
        format!("{path:?} is not a parameter path"),
    )
    .with_details(json!({ "path": path, "maxNameBytes": MAX_PARAM_NAME_BYTES }))
    .with_fix(format!(
        "name a parameter with 1 to {MAX_PARAM_NAME_BYTES} bytes, no '.', '#' or control characters"
    )))
}

/// `INVALID_OP` when `count` parameters exceed `max` on `owner`.
pub(crate) fn check_param_count(
    owner: &str,
    path: &str,
    count: usize,
    max: usize,
) -> Result<(), CoreError> {
    if count <= max {
        return Ok(());
    }
    Err(CoreError::new(
        "INVALID_OP",
        format!("{owner} holds at most {max} parameters, not {count}"),
    )
    .with_details(json!({ "path": path, "max": max, "count": count }))
    .with_fix(format!("keep at most {max} parameters")))
}

/// The structural bounds of a whole map (`prefix` is `params`): count, names and finite
/// floats. The assets values name are the caller's to resolve (they may be placeholders).
pub(crate) fn check_params(
    owner: &str,
    prefix: &str,
    params: &BTreeMap<String, ParamValue>,
    max: usize,
) -> Result<(), CoreError> {
    check_param_count(owner, prefix, params.len(), max)?;
    for (name, v) in params {
        let path = format!("{prefix}.{name}");
        check_param_name(&path, name)?;
        normalize_value(&path, &mut v.clone())?;
    }
    Ok(())
}

/// One value's structural shape: finite floats (`-0.0` stored as `0.0`) and an existing asset,
/// its placeholder (one an earlier op of the transaction bound) resolved in place.
pub(crate) fn check_value(
    project: &Project,
    bindings: &Bindings,
    path: &str,
    v: &mut ParamValue,
) -> Result<(), CoreError> {
    normalize_value(path, v)?;
    if let Some(a) = v.asset_mut() {
        *a = bindings.resolve(a)?;
        asset(project, a)?;
    }
    Ok(())
}

/// The parameter name of `path` when it is `params.<name>` on a generator item.
pub(crate) fn generator_param<'a>(item: &Item, path: &'a str) -> Option<&'a str> {
    match &item.body {
        ItemBody::Generator { .. } => path.strip_prefix("params."),
        _ => None,
    }
}

/// Whether `path` is `effects.<fx>.<param>` of an effect of `item` of a kind this build has
/// no spec for (a pack's until 8H). Its `enabled` is not: that is every effect's own switch,
/// the registry's bool in every mode.
fn pack_effect_param(item: &Item, path: &str) -> bool {
    effect_path(path).is_some_and(|(fx, name)| {
        name != "enabled"
            && item
                .common
                .effects
                .iter()
                .any(|e| e.id == fx && pack_kind(&e.kind))
    })
}

/// The gate of an edit of `path` on `item` (a set, a key set, restored or removed): `true` for
/// a kind-named param (a generator's `params.<name>`, a pack effect's `effects.<fx>.<name>`)
/// a replay or internal apply may write, its name checked; `false` for any other path. From a
/// client a kind-named param is refused: `INVALID_OP {reason: notYet}` for a generator's,
/// `PARAM_UNKNOWN {reason: notYet}` (the registry's answer) for a pack effect's.
pub(crate) fn kind_gate(item: &Item, path: &str, bindings: &Bindings) -> Result<bool, CoreError> {
    let name = match generator_param(item, path) {
        Some(name) => name,
        None if pack_effect_param(item, path) => effect_path(path).map_or("", |(_, n)| n),
        None => return Ok(false),
    };
    if bindings.policy() && !bindings.internal() {
        if generator_param(item, path).is_some() {
            return Err(crate::params::generator_not_yet(item, path));
        }
        let scope = ScopeOf::Item {
            item,
            template: None,
        };
        let refused = crate::params::find(&scope, path).err().unwrap_or_else(|| {
            crate::params::spec_only(
                CoreError::new("PARAM_UNKNOWN", format!("{path} has no spec yet"))
                    .with_details(json!({ "reason": "notYet", "path": path })),
            )
        });
        return Err(about_item(refused, &item.id));
    }
    check_param_name(path, name)?;
    Ok(true)
}

/// The distinct names of an entity's params: `params`, the names `keyframes` animate under
/// `prefix` (`params.`, `effects.<fx>.`; an effect's `enabled` is not a param), and `extra`.
fn names<'a>(
    params: &'a BTreeMap<String, ParamValue>,
    keyframes: &'a BTreeMap<String, Vec<Keyframe>>,
    prefix: &str,
    extra: Option<&'a str>,
) -> BTreeSet<&'a str> {
    let keyed = keyframes.keys().filter_map(|p| p.strip_prefix(prefix));
    params
        .keys()
        .map(String::as_str)
        .chain(keyed)
        .chain(extra)
        .filter(|n| !(prefix.starts_with("effects.") && *n == "enabled"))
        .collect()
}

/// The structural bounds of the names an entity holds (module docs): each a parameter name,
/// and no more than [`MAX_KIND_PARAMS`] of them.
fn check_names(owner: &str, prefix: &str, names: &BTreeSet<&str>) -> Result<(), CoreError> {
    for name in names {
        check_param_name(&format!("{prefix}{name}"), name)?;
    }
    check_param_count(
        owner,
        prefix.trim_end_matches('.'),
        names.len(),
        MAX_KIND_PARAMS,
    )
}

/// Whether `kind` is an effect kind this build has no spec for (a pack's, until 8H).
pub(crate) fn pack_kind(kind: &str) -> bool {
    !crate::params::effect_kinds().contains(&kind)
}

/// The structural bounds of a new value at `path` (`params.<name>` of a generator,
/// `effects.<fx>.<name>` of a pack effect) of `item`: the name, and the count of the names the
/// entity holds with it (its params and keyframed names).
pub(crate) fn check_new_name(item: &Item, path: &str) -> Result<(), CoreError> {
    if let (ItemBody::Generator { params, .. }, Some(name)) =
        (&item.body, generator_param(item, path))
    {
        let names = names(params, &item.common.keyframes, "params.", Some(name));
        return check_names(&format!("generator {}", item.id), "params.", &names);
    }
    let Some((fx, name)) = crate::params::effect_path(path) else {
        return Ok(());
    };
    let Some(e) = item.common.effects.iter().find(|e| e.id == fx) else {
        return Ok(());
    };
    let prefix = format!("effects.{fx}.");
    let names = names(&e.params, &item.common.keyframes, &prefix, Some(name));
    check_names(&format!("effect {fx}"), &prefix, &names)
}

/// The structural bounds of a pack effect `e` brought back whole with `keyframes` (an
/// `effect.restore`'s, or its item's) onto an item holding `held` (the restore's item's own
/// keyframes; empty when `keyframes` are the item's): `enabled` not among its params, the
/// names and count of `e`'s params and of both sets of keyframed names, and the assets its
/// values name. The values' placeholders are the caller's to resolve first.
pub(crate) fn check_pack_effect(
    project: &Project,
    e: &Effect,
    keyframes: &BTreeMap<String, Vec<Keyframe>>,
    held: &BTreeMap<String, Vec<Keyframe>>,
) -> Result<(), CoreError> {
    let prefix = format!("effects.{}.", e.id);
    check_no_enabled(&prefix, e)?;
    let none = BTreeMap::new();
    let mut all = names(&e.params, keyframes, &prefix, None);
    all.extend(names(&none, held, &prefix, None));
    check_names(&format!("effect {}", e.id), &prefix, &all)?;
    let keyed = keyframes
        .iter()
        .filter(|(p, _)| p.starts_with(&prefix))
        .flat_map(|(_, keys)| keys.iter().map(|k| &k.value));
    for a in e.params.values().chain(keyed).filter_map(ParamValue::asset) {
        asset(project, a)?;
    }
    Ok(())
}

/// The structural bounds of the kind-named params of `item`, brought back whole (an
/// `item.restore`'s, or an item of a track or timeline restore): its generator params and
/// each pack effect's, with the names keyframes animate, and the assets their values name.
pub(crate) fn check_item(project: &Project, item: &Item) -> Result<(), CoreError> {
    let keyframes = &item.common.keyframes;
    if let ItemBody::Generator { params, .. } = &item.body {
        let owner = format!("generator {}", item.id);
        check_names(
            &owner,
            "params.",
            &names(params, keyframes, "params.", None),
        )?;
        let keyed = keyframes
            .iter()
            .filter(|(p, _)| p.starts_with("params."))
            .flat_map(|(_, keys)| keys.iter().map(|k| &k.value));
        for a in params.values().chain(keyed).filter_map(ParamValue::asset) {
            asset(project, a)?;
        }
    }
    for e in item.common.effects.iter().filter(|e| pack_kind(&e.kind)) {
        check_pack_effect(project, e, keyframes, &BTreeMap::new())?;
    }
    Ok(())
}

/// `INVALID_OP` naming `<prefix>enabled` when pack effect `e`'s `params` hold `enabled`, the
/// effect's own switch (module docs).
fn check_no_enabled(prefix: &str, e: &Effect) -> Result<(), CoreError> {
    if !e.params.contains_key("enabled") {
        return Ok(());
    }
    let path = format!("{prefix}enabled");
    Err(CoreError::new(
        "INVALID_OP",
        format!("{path}: enabled is not an effect param"),
    )
    .with_details(json!({ "path": path }))
    .with_fix("an effect's enabled is its own switch, not one of its params"))
}

/// The count bound of a new pack effect `e` (an internal `effect.add`'s) on an item holding
/// `held` keyframes: its params with the names already keyframed under its prefix.
pub(crate) fn check_new_effect(
    e: &Effect,
    held: &BTreeMap<String, Vec<Keyframe>>,
) -> Result<(), CoreError> {
    let prefix = format!("effects.{}.", e.id);
    check_names(
        &format!("effect {}", e.id),
        &prefix,
        &names(&e.params, held, &prefix, None),
    )
}
