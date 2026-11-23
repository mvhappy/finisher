//! The parameters of a kind-named entity (a generator item's `params`, schema 9, arch D47; an
//! effect of a pack's kind), before 8H pins the pack whose `ParamSpec`s validate them:
//! **policy-only**. A client edit of
//! one is `INVALID_OP {reason: notYet}`; replay and internal applies store any value of the
//! shape, so a later schema's records (or an undo) never fail or skip on them. Only
//! structural bounds hold in every mode, so a stored map stays bounded and addressable:
//!
//! - at most [`MAX_KIND_PARAMS`] parameters (`INVALID_OP`, `details.max`);
//! - a name of 1 to [`MAX_PARAM_NAME_BYTES`] bytes with no `.` and no control character
//!   (`INVALID_OP`, `details.path`): `params.<name>` is then one path segment;
//! - every float finite (`INVALID_RANGE`, [`crate::ops::util::normalize_value`]), and an
//!   asset a value names exists (`NOT_FOUND`).

use std::collections::BTreeMap;

use serde_json::json;

use crate::error::CoreError;
use crate::model::{Item, ItemBody, ParamValue, Project};
use crate::ops::Bindings;
use crate::ops::util::{asset, normalize_value};

/// The most parameters a kind-named entity holds (structural).
pub(crate) const MAX_KIND_PARAMS: usize = 256;
/// The longest parameter name, in bytes (structural).
pub(crate) const MAX_PARAM_NAME_BYTES: usize = 64;

/// Whether `name` is a parameter name (module docs).
pub(crate) fn param_name_ok(name: &str) -> bool {
    (1..=MAX_PARAM_NAME_BYTES).contains(&name.len())
        && !name.contains('.')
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
        "name a parameter with 1 to {MAX_PARAM_NAME_BYTES} bytes, no '.' and no control characters"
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

/// One value's structural shape: finite floats (`-0.0` stored as `0.0`) and an existing asset.
pub(crate) fn check_value(
    project: &Project,
    path: &str,
    v: &mut ParamValue,
) -> Result<(), CoreError> {
    normalize_value(path, v)?;
    if let Some(a) = v.asset() {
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

/// Whether `path` is `effects.<fx>.<param>` of an effect of a kind this build has no spec for
/// (a pack's until 8H) and the apply is not a client's: such a param is stored with its shape
/// checked only. From a client the registry lookup refuses it (`PARAM_UNKNOWN`).
pub(crate) fn pack_effect_param(item: &Item, path: &str, bindings: &Bindings) -> bool {
    if bindings.policy() && !bindings.internal() {
        return false;
    }
    crate::params::effect_path(path).is_some_and(|(fx, _)| {
        item.common
            .effects
            .iter()
            .any(|e| e.id == fx && !crate::params::effect_kinds().contains(&e.kind.as_str()))
    })
}

/// The gate of an edit of `path` on `item`: `Some(name)` for a generator param an apply may
/// write (its name checked), `None` for any other path, and `INVALID_OP {reason: notYet}`
/// for a generator param from a client.
pub(crate) fn generator_gate<'a>(
    item: &Item,
    path: &'a str,
    bindings: &Bindings,
) -> Result<Option<&'a str>, CoreError> {
    let Some(name) = generator_param(item, path) else {
        return Ok(None);
    };
    if bindings.policy() && !bindings.internal() {
        return Err(crate::params::generator_not_yet(item, path));
    }
    check_param_name(path, name)?;
    Ok(Some(name))
}
