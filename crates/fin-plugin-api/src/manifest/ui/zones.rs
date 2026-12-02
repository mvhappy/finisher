//! Closed dock zones, density-unit sizes, `ui.layouts` contributions, and the consumer of 8I's
//! class-V key `ui.layout` (first-class spec §4.3, §5.7, §5.16; plan 8K Task 4).
//!
//! A layout names closed [`DockZone`]s and surfaces with fractional dock sizes, never screen
//! coordinates or pixel geometry. `floating` and `window:secondary` are in the closed set from
//! the start; a client that does not render one places its surfaces in their default zone.

use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::customise::check_value;

/// Minimum legal width or height in host density units (fc §5.16).
pub const MIN_DENSITY_SIZE: f64 = 1.0;

/// Maximum legal width or height in host density units (fc §5.16).
pub const MAX_DENSITY_SIZE: f64 = 4096.0;

/// The closed set of shell dock zones (fc §5.7, §5.16; preview).
/// Never includes a layer over the preview canvas (fc §5.8).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
pub enum DockZone {
    #[serde(rename = "left")]
    Left,
    #[serde(rename = "right")]
    Right,
    #[serde(rename = "bottom")]
    Bottom,
    #[serde(rename = "top")]
    Top,
    #[serde(rename = "floating")]
    Floating,
    #[serde(rename = "window:secondary")]
    WindowSecondary,
}

impl DockZone {
    /// Every closed dock zone, in canonical order.
    pub const ALL: [DockZone; 6] = [
        DockZone::Left,
        DockZone::Right,
        DockZone::Bottom,
        DockZone::Top,
        DockZone::Floating,
        DockZone::WindowSecondary,
    ];

    /// Its wire name.
    pub const fn as_str(self) -> &'static str {
        match self {
            DockZone::Left => "left",
            DockZone::Right => "right",
            DockZone::Bottom => "bottom",
            DockZone::Top => "top",
            DockZone::Floating => "floating",
            DockZone::WindowSecondary => "window:secondary",
        }
    }
}

/// Wire names of [`DockZone::ALL`], derived directly from [`DockZone::as_str`].
pub const DOCK_ZONES: &[&str] = &{
    let mut out = [""; DockZone::ALL.len()];
    let mut i = 0;
    while i < DockZone::ALL.len() {
        out[i] = DockZone::ALL[i].as_str();
        i += 1;
    }
    out
};

/// Minimum or preferred size of a pane or panel in the host's density units (fc §5.16).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DensitySize {
    pub width: f64,
    pub height: f64,
}

impl DensitySize {
    /// Whether both dimensions are finite numbers within `[MIN_DENSITY_SIZE, MAX_DENSITY_SIZE]`.
    pub fn is_valid(self) -> bool {
        let ok = |v: f64| v.is_finite() && (MIN_DENSITY_SIZE..=MAX_DENSITY_SIZE).contains(&v);
        ok(self.width) && ok(self.height)
    }
}

/// One dock zone's assignment inside a layout (fc §5.7): names a closed [`DockZone`], ordered
/// surface references, and an optional fractional size in `(0, 1]`. Never carries coordinates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DockAssignment {
    pub zone: DockZone,
    /// Surface refs (`@<publisher>/<pack>:<surface>` or bare content name for a kernel/own surface).
    pub surfaces: Vec<String>,
    /// Optional fraction of the available dock axis, strictly greater than 0 and at most 1; not
    /// allowed on `floating` or `window:secondary`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_fraction: Option<f64>,
}

/// One layout contribution under `contributes.ui.layouts` (fc §5.7).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LayoutContribution {
    /// `[a-z0-9][a-z0-9-]{0,63}`, unique in the pack.
    pub name: String,
    /// Optional message key in the plugin's `en` catalogue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Dock zone arrangements (each zone at most once).
    pub docks: Vec<DockAssignment>,
}

/// The built-in default layout used when `ui.layout` is unset or falls back.
pub fn default_layout() -> LayoutContribution {
    LayoutContribution {
        name: "default".to_string(),
        title: None,
        docks: vec![
            DockAssignment {
                zone: DockZone::Left,
                surfaces: Vec::new(),
                size_fraction: Some(0.2),
            },
            DockAssignment {
                zone: DockZone::Right,
                surfaces: Vec::new(),
                size_fraction: Some(0.25),
            },
            DockAssignment {
                zone: DockZone::Bottom,
                surfaces: Vec::new(),
                size_fraction: Some(0.3),
            },
        ],
    }
}

/// Remaps a layout's docks onto `supported_zones` (fc §5.7): any surface assigned to a zone the
/// client does not support (e.g. `floating` or `window:secondary`) is moved into its default zone
/// from `surface_defaults` (falling back to the first supported zone if unlisted).
pub fn place_in_supported_zones(
    layout: &LayoutContribution,
    supported_zones: &[DockZone],
    surface_defaults: &BTreeMap<String, DockZone>,
) -> Vec<DockAssignment> {
    let Some(&fallback_zone) = supported_zones.first() else {
        return Vec::new();
    };
    let mut order: Vec<DockZone> = Vec::new();
    let mut by_zone: BTreeMap<DockZone, (Vec<String>, Option<f64>)> = BTreeMap::new();
    for dock in &layout.docks {
        if supported_zones.contains(&dock.zone) {
            let entry = by_zone.entry(dock.zone).or_insert_with(|| {
                order.push(dock.zone);
                (Vec::new(), dock.size_fraction)
            });
            if entry.1.is_none() {
                entry.1 = dock.size_fraction;
            }
            entry.0.extend(dock.surfaces.iter().cloned());
        } else {
            for surface in &dock.surfaces {
                let target = surface_defaults
                    .get(surface)
                    .copied()
                    .filter(|z| supported_zones.contains(z))
                    .unwrap_or(fallback_zone);
                let entry = by_zone.entry(target).or_insert_with(|| {
                    order.push(target);
                    (Vec::new(), None)
                });
                entry.0.push(surface.clone());
            }
        }
    }
    order
        .into_iter()
        .map(|zone| {
            let (surfaces, size_fraction) = by_zone.remove(&zone).unwrap_or_default();
            DockAssignment {
                zone,
                surfaces,
                size_fraction,
            }
        })
        .collect()
}

/// An installed layout offered to the consumer of 8I's class-V key `ui.layout`.
#[derive(Debug, Clone, PartialEq)]
pub struct InstalledLayout<'a> {
    /// Qualified id (`@<publisher>/<pack>:<name>`), or a bare name for a bundled default.
    pub id: String,
    pub layout: &'a LayoutContribution,
}

/// Why [`resolve_ui_layout`] fell back to [`default_layout`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum LayoutFallbackReason {
    /// `ui.layout` was unset (`None` or `null`).
    Unset,
    /// `ui.layout`'s value failed [`check_value`].
    InvalidRef,
    /// No installed layout matched the requested ref.
    UnknownRef,
}

/// The resolved active layout for a client or project.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolvedLayout {
    /// Selected layout id, or `None` when falling back to [`default_layout`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<String>,
    /// The `ui.layout` ref requested (retained when falling back so callers can report it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested: Option<String>,
    /// Active dock assignments, with absent surfaces removed when `available_surfaces` was given.
    pub docks: Vec<DockAssignment>,
    /// Surfaces named by the selected layout that were absent from `available_surfaces` and skipped
    /// (fc §5.7).
    pub skipped_surfaces: Vec<String>,
    /// Present when the default layout was used instead of a named layout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback: Option<LayoutFallbackReason>,
}

/// Consumer of 8I's class-V key `ui.layout` (fc §4.3, §5.7; plan 8K Task 4).
///
/// Resolves `key_value` (the winning layer's value for `ui.layout`, e.g. from a trusted `project`
/// layer) against `installed`. When `available_surfaces` is `Some`, any surface not present in
/// that set is skipped and listed in [`ResolvedLayout::skipped_surfaces`] (fc §5.7). Falls back to
/// [`default_layout`] when unset, malformed, or unknown, recording why in [`ResolvedLayout::fallback`].
pub fn resolve_ui_layout(
    key_value: Option<&Value>,
    installed: &[InstalledLayout<'_>],
    available_surfaces: Option<&BTreeSet<String>>,
) -> ResolvedLayout {
    let fallback = |reason: LayoutFallbackReason, requested: Option<String>| ResolvedLayout {
        selected: None,
        requested,
        docks: default_layout().docks,
        skipped_surfaces: Vec::new(),
        fallback: Some(reason),
    };
    let Some(val) = key_value.filter(|v| !v.is_null()) else {
        return fallback(LayoutFallbackReason::Unset, None);
    };
    if check_value("ui.layout", val).is_err() {
        return fallback(
            LayoutFallbackReason::InvalidRef,
            val.as_str().map(str::to_string),
        );
    }
    let Some(ref_str) = val.as_str() else {
        return fallback(LayoutFallbackReason::InvalidRef, None);
    };
    let Some(found) = installed.iter().find(|l| l.id == ref_str) else {
        return fallback(LayoutFallbackReason::UnknownRef, Some(ref_str.to_string()));
    };
    let mut skipped = Vec::new();
    let docks = found
        .layout
        .docks
        .iter()
        .map(|d| {
            let surfaces = match available_surfaces {
                Some(avail) => d
                    .surfaces
                    .iter()
                    .filter(|s| {
                        if avail.contains(*s) {
                            true
                        } else {
                            skipped.push((*s).clone());
                            false
                        }
                    })
                    .cloned()
                    .collect(),
                None => d.surfaces.clone(),
            };
            DockAssignment {
                zone: d.zone,
                surfaces,
                size_fraction: d.size_fraction,
            }
        })
        .collect();
    ResolvedLayout {
        selected: Some(found.id.clone()),
        requested: Some(ref_str.to_string()),
        docks,
        skipped_surfaces: skipped,
        fallback: None,
    }
}
