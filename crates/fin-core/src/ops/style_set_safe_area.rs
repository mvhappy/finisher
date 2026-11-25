//! `style.setSafeArea` (schema 10, arch D48, #316): sets a project style's copied safe area,
//! or clears it with no `area`, leaving its `safeZone` name as it is (the name reads the frozen
//! v1 table while there is no area). Presets are read only (`INVALID_OP`); the area keeps its
//! structural bounds in every mode ([`crate::model::SafeArea::check`]: `INVALID_RANGE`). The
//! diff records the style's parameter `safeArea`; the inverse sets the previous area (or
//! clears it). It touches the parameter `safeZone`, so it conflicts with a concurrent
//! `style.set safeZone` (which clears the area) as two sets of one parameter do.
//!
//! An additive op: it writes only the member new in its step, so a reader one schema behind
//! skips it and keeps every field it knows (arch D39).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::ids::IdAlloc;
use crate::model::{Project, SafeArea};
use crate::ops::util::{OpDiff, bounds_error, not_found, project_style, wrong_op};
use crate::ops::{Bindings, Op};
use crate::rebase::{Footprint, Touch};
use crate::time::Rational;
use crate::tx::{Diff, EntityKind};

/// `style.setSafeArea`: `style` takes `area`; no `area` clears it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StyleSetSafeArea {
    pub style: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "SafeArea")]
    pub area: Option<SafeArea>,
}

impl From<StyleSetSafeArea> for Op {
    fn from(op: StyleSetSafeArea) -> Op {
        Op::StyleSetSafeArea(op)
    }
}

pub(crate) fn apply(
    project: &mut Project,
    op: &Op,
    bindings: &mut Bindings,
    _ids: &mut dyn IdAlloc,
    diff: &mut OpDiff<'_>,
) -> Result<Vec<Op>, CoreError> {
    let Op::StyleSetSafeArea(s) = op else {
        return Err(wrong_op(op));
    };
    let id = project_style(project, &bindings.resolve(&s.style)?)?;
    if let Some(area) = &s.area {
        area.check().map_err(bounds_error)?;
    }
    let Some(style) = project.styles.get_mut(&id) else {
        return Err(not_found("style", &id));
    };
    let old = std::mem::replace(&mut style.safe_area, s.area.clone());
    diff.record_path_of(EntityKind::Style, &id, None, "safeArea");
    Ok(vec![
        StyleSetSafeArea {
            style: id,
            area: old,
        }
        .into(),
    ])
}

/// Sets the style's parameter `safeZone` (module docs).
pub(crate) fn footprint(op: &Op, op_diff: &Diff) -> Footprint {
    let mut f = Footprint::on(None, op_diff);
    if let Op::StyleSetSafeArea(s) = op {
        f.touches
            .push((s.style.clone(), Touch::Param("safeZone".into())));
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

/// The inverse is one `style.setSafeArea`.
pub(crate) fn inverse_len(_op: &Op, _own: &Diff) -> usize {
    1
}

/// The wire name.
pub(crate) const NAME: &str = "style.setSafeArea";
/// Whether the op is produced only as an inverse and never accepted from clients.
pub(crate) const INTERNAL: bool = false;

/// Every id reference the op carries, mutably.
pub(crate) fn refs_mut(op: &mut Op) -> Vec<&mut String> {
    match op {
        Op::StyleSetSafeArea(s) => vec![&mut s.style],
        _ => Vec::new(),
    }
}

/// Every id the op names (the fields [`refs_mut`] lists).
pub(crate) fn ids(op: &Op) -> Vec<&str> {
    match op {
        Op::StyleSetSafeArea(s) => vec![&s.style],
        _ => Vec::new(),
    }
}

/// The placeholder the op binds to a newly allocated id, if any.
pub(crate) fn allocates(_: &Op) -> Option<&str> {
    None
}
