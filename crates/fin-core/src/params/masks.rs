//! The params of an item's mask list entries (arch D47, #314): `masks.<mk>.<param>` on an item,
//! listed at the paths `masks.<id>.<param>`. Every entry has `feather`, `choke`, `invert`,
//! `enabled` and `mode`; a shape entry also `center`, `size`, `rotation` and `radius`.
//! `feather`, `choke` and the shape's numbers are animatable.

use serde_json::json;

use crate::error::CoreError;
use crate::model::{Item, mask_path};
use crate::params::check::unknown;
use crate::params::item::{ALL, MASK_CHOKE};
use crate::params::{
    DefaultValue, Names, ParamSpec, ParamType, Scope, borrowed, borrowed_opt, names,
};

const fn spec(
    path: &'static str,
    ty: ParamType,
    animatable: bool,
    default: DefaultValue,
    unit: Option<&'static str>,
    fix: &'static str,
) -> ParamSpec {
    ParamSpec {
        path: borrowed(path),
        scope: Scope::Item { kinds: ALL },
        ty,
        animatable,
        default,
        unit: borrowed_opt(unit),
        fix: borrowed(fix),
    }
}

/// The mask modes, as a parameter's values.
pub(crate) const MODES: Names = names!["add", "subtract", "intersect"];

pub(super) const MASKS: &[ParamSpec] = &[
    spec(
        "masks.<id>.feather",
        ParamType::Number {
            min: 0.0,
            max: 1000.0,
        },
        true,
        DefaultValue::Number(0.0),
        Some("px"),
        "use a feather from {min} to {max} {unit}",
    ),
    spec(
        "masks.<id>.choke",
        ParamType::Number {
            min: -MASK_CHOKE,
            max: MASK_CHOKE,
        },
        true,
        DefaultValue::Number(0.0),
        Some("px"),
        "use a choke from {min} to {max} {unit}",
    ),
    spec(
        "masks.<id>.invert",
        ParamType::Bool,
        false,
        DefaultValue::Bool(false),
        None,
        "use true or false",
    ),
    spec(
        "masks.<id>.enabled",
        ParamType::Bool,
        false,
        DefaultValue::Bool(true),
        None,
        "use true or false",
    ),
    spec(
        "masks.<id>.mode",
        ParamType::Enum { values: MODES },
        false,
        DefaultValue::text("intersect"),
        None,
        "use add, subtract or intersect",
    ),
    spec(
        "masks.<id>.center",
        ParamType::Vec2 {
            min: [-10.0, -10.0],
            max: [10.0, 10.0],
        },
        true,
        DefaultValue::Vec2([0.5, 0.5]),
        None,
        "use a centre from {min} to {max} (x,y; item-normalised, 0.5,0.5 is the item's centre)",
    ),
    spec(
        "masks.<id>.size",
        ParamType::Vec2 {
            min: [0.0, 0.0],
            max: [10.0, 10.0],
        },
        true,
        DefaultValue::Vec2([1.0, 1.0]),
        None,
        "use a size from {min} to {max} (w,h; item-normalised, 1,1 is the item's size)",
    ),
    spec(
        "masks.<id>.rotation",
        ParamType::Number {
            min: -3600.0,
            max: 3600.0,
        },
        true,
        DefaultValue::Number(0.0),
        Some("deg"),
        "use a rotation from {min} to {max} {unit}",
    ),
    spec(
        "masks.<id>.radius",
        ParamType::Number { min: 0.0, max: 1.0 },
        true,
        DefaultValue::Number(0.0),
        None,
        "use a corner radius from {min} to {max} (of the shorter half-side)",
    ),
];

/// The spec of a mask entry's `param`, whatever the entry.
pub(crate) fn mask_spec(param: &str) -> Option<&'static ParamSpec> {
    MASKS
        .iter()
        .find(|s| s.path.strip_prefix("masks.<id>.") == Some(param))
}

/// The spec `path` (`masks.<mk>.<param>`) names on `item`: `PARAM_UNKNOWN` when the item has
/// no entry `mk`, or the entry's source has no such param (a matte has no `center`).
pub(super) fn find(item: &Item, path: &str) -> Result<&'static ParamSpec, CoreError> {
    let (mk, param) = mask_path(path).unwrap_or(("", ""));
    let ids: Vec<&str> = item.common.masks.iter().map(|m| m.id.as_str()).collect();
    let Some(entry) = item.common.masks.iter().find(|m| m.id == mk) else {
        let candidates: Vec<String> = ids.iter().map(|m| format!("masks.{m}.{param}")).collect();
        return Err(unknown(
            format!("item {} has no mask {mk}", item.id),
            path,
            json!({ "item": item.id, "masks": ids }),
            &candidates,
        ));
    };
    match mask_spec(param) {
        Some(s) if entry.has_param(param) => Ok(s),
        _ => {
            let candidates: Vec<String> = MASKS
                .iter()
                .filter_map(|s| s.path.strip_prefix("masks.<id>."))
                .filter(|p| entry.has_param(p))
                .map(|p| format!("masks.{mk}.{p}"))
                .collect();
            Err(unknown(
                format!(
                    "mask {mk} of item {} ({}) has no parameter {param}",
                    item.id,
                    entry.source.kind()
                ),
                path,
                json!({ "item": item.id, "mask": mk, "kind": entry.source.kind() }),
                &candidates,
            ))
        }
    }
}
