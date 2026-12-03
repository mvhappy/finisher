//! Applying a built-in caption preset or safe zone copies it into the project (arch D48, #316;
//! plan `2026-11-23-arch-vocabularies.md` Task 4). Builders read the **catalogue**
//! (`captions::presets`, free to change) and write values, never a name a later release could
//! read differently:
//!
//! - [`copy_of`] (a preset) and [`copy_of_style`] (a pack's style, or any style): every style
//!   path but `name` as `set` values, the safe zone as an area (the style's own, else its
//!   zone name's in the catalogue), and the `origin` it was copied from;
//!   [`StyleCopy::add`] makes the `style.add` (`fin style add --from`: always a new style);
//! - [`apply_preset`] names a project style for a preset (`fin caption import --style`,
//!   `fin caption style`): one whose `origin` is the preset and whose values still equal the
//!   catalogue's, else a new copy;
//! - [`apply_zone`] sets a style's zone: the v1 name when it is one (so a reader one schema
//!   behind shows that zone), then the catalogue's area.
//!
//! A name sent directly (`caption.setStyle {style: "preset:bold"}`) stays valid with its frozen
//! meaning; no builder emits one (tested).

use std::collections::BTreeMap;

use crate::captions::{PRESET_PREFIX, SafeZone, frozen_v1, presets};
use crate::error::CoreError;
use crate::model::{CaptionStyle, ParamValue, Project, SafeArea};
use crate::ops::util::not_found;
use crate::ops::{Op, StyleAdd, StyleSet, StyleSetSafeArea};
use crate::params::{Scope, get_style, specs};

/// A style as values a `style.add` carries: `set` (every style path but `name` that has a
/// value), the copied `safe_area` and the `origin` (`preset:<name>`, `@publisher/pack:<name>`).
#[derive(Debug, Clone, PartialEq)]
pub struct StyleCopy {
    pub set: BTreeMap<String, ParamValue>,
    pub safe_area: Option<SafeArea>,
    pub origin: String,
}

impl StyleCopy {
    /// The `style.add` of the copy as a new style `id` (a placeholder) named `name`, with
    /// `own` set on top. A `safeZone` in `own` takes that zone's catalogue area in place of the
    /// copy's (none for a name the catalogue lacks: the op then refuses the name).
    pub fn add(self, id: &str, name: &str, own: BTreeMap<String, ParamValue>) -> StyleAdd {
        let mut safe_area = self.safe_area;
        if let Some(ParamValue::Text(zone)) = own.get("safeZone") {
            safe_area = presets::safe_zone(zone).map(SafeZone::area);
        }
        let mut set = self.set;
        set.extend(own);
        StyleAdd {
            id: id.to_string(),
            name: name.to_string(),
            from: None,
            set,
            safe_area,
            origin: Some(self.origin),
        }
    }
}

/// The catalogue's preset `reference` (`preset:<name>`) as a copy; `NOT_FOUND` for another
/// reference or an unknown preset.
pub fn copy_of(reference: &str) -> Result<StyleCopy, CoreError> {
    let style = reference
        .starts_with(PRESET_PREFIX)
        .then(|| presets::preset(reference))
        .flatten()
        .ok_or_else(|| not_found("style", reference))?;
    copy_of_style(style, reference)
}

/// `style` as a copy whose origin is `origin`: its own area kept as it is, else its zone name
/// looked up in the catalogue (a name the catalogue lacks copies no area). A style path the
/// style cannot be read at is that read's error (`PARAM_UNKNOWN`), never a silently smaller
/// copy.
pub fn copy_of_style(style: &CaptionStyle, origin: &str) -> Result<StyleCopy, CoreError> {
    let mut set = BTreeMap::new();
    for spec in specs()
        .iter()
        .filter(|s| s.scope == Scope::Style && s.path != "name")
    {
        if let Some(value) = get_style(style, &spec.path)? {
            set.insert(spec.path.to_string(), value);
        }
    }
    let safe_area = style
        .safe_area
        .clone()
        .or_else(|| presets::safe_zone(&style.safe_zone).map(SafeZone::area));
    Ok(StyleCopy {
        set,
        safe_area,
        origin: origin.to_string(),
    })
}

/// The style a caption takes for `reference`, and the `style.add` that makes it if one does:
/// for a preset, a project style whose `origin` is the reference and whose values and stored
/// area equal the catalogue's copy now ([`copy_of`]), else a new copy bound to `id` (a
/// placeholder) named as the preset; any other reference as it is.
#[derive(Debug, Clone, PartialEq)]
pub struct PresetStyle {
    pub style: String,
    pub op: Option<Op>,
}

/// [`PresetStyle`] for `reference` in `project`; `NOT_FOUND` for an unknown preset.
pub fn apply_preset(
    project: &Project,
    reference: &str,
    id: &str,
) -> Result<PresetStyle, CoreError> {
    if !reference.starts_with(PRESET_PREFIX) {
        return Ok(PresetStyle {
            style: reference.to_string(),
            op: None,
        });
    }
    let copy = copy_of(reference)?;
    // The stored area, not a fallback to the zone name: a style whose area was cleared is no
    // longer pinned, so it is not the copy.
    for s in project.styles.values() {
        if s.origin.as_deref() == Some(reference)
            && s.safe_area == copy.safe_area
            && copy_of_style(s, reference)?.set == copy.set
        {
            return Ok(PresetStyle {
                style: s.id.clone(),
                op: None,
            });
        }
    }
    let name = presets::preset(reference).map_or(reference, |p| p.name.as_str());
    Ok(PresetStyle {
        style: id.to_string(),
        op: Some(copy.add(id, name, BTreeMap::new()).into()),
    })
}

/// The ops that give project style `style` the catalogue's zone `name`: a `style.set safeZone`
/// when `name` is a v1 name (which drops the old area), then a `style.setSafeArea` of the
/// zone's area. `NOT_FOUND` (kind `safeZone`) for a name the catalogue lacks.
pub fn apply_zone(style: &str, name: &str) -> Result<Vec<Op>, CoreError> {
    let zone = presets::safe_zone(name)
        .ok_or_else(|| not_found("safeZone", name).with_fix("fin style ls lists the safe zones"))?;
    let mut ops = Vec::with_capacity(2);
    if frozen_v1::zone(name).is_some() {
        ops.push(
            StyleSet {
                style: style.to_string(),
                path: "safeZone".into(),
                value: Some(ParamValue::Text(name.to_string())),
            }
            .into(),
        );
    }
    ops.push(
        StyleSetSafeArea {
            style: style.to_string(),
            area: Some(zone.area()),
        }
        .into(),
    );
    Ok(ops)
}
