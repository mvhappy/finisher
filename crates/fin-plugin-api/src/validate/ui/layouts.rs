//! Validation of `contributes.ui.layouts` and pane dock-zone/density-size declarations
//! (first-class spec §5.7, §5.16; plan 8K Task 4).

use std::collections::{BTreeMap, BTreeSet};

use crate::content_ref::{ContentRef, is_content_name};
use crate::manifest::Manifest;
use crate::manifest::ui::surfaces::Pane;
use crate::manifest::ui::zones::{DensitySize, DockZone, MAX_DENSITY_SIZE, MIN_DENSITY_SIZE};
use crate::validate::Invalid;

const LAYOUTS: &str = "/contributes/ui/layouts";

pub(super) fn check(m: &Manifest, out: &mut Vec<Invalid>) {
    let Some(layouts) = m.contributes.ui.as_ref().and_then(|u| u.layouts.as_ref()) else {
        return;
    };
    let mut seen: BTreeMap<&str, String> = BTreeMap::new();
    for (i, layout) in layouts.iter().enumerate() {
        let at = format!("{LAYOUTS}/{i}");
        let name_at = format!("{at}/name");
        if !is_content_name(&layout.name) {
            out.push(Invalid::manifest(
                &name_at,
                "layoutName",
                format!(
                    "{:?} is not a layout name ([a-z0-9][a-z0-9-]{{0,63}})",
                    layout.name
                ),
            ));
        } else if let Some(first) = seen.insert(layout.name.as_str(), name_at.clone()) {
            out.push(
                Invalid::manifest(
                    &name_at,
                    "duplicateLayout",
                    format!("layout {:?} is also {first}", layout.name),
                )
                .with("name", layout.name.as_str()),
            );
        }

        let mut seen_zones: BTreeSet<DockZone> = BTreeSet::new();
        let mut seen_surfaces: BTreeMap<&str, String> = BTreeMap::new();
        let mut axis_fractions: BTreeMap<DockZone, f64> = BTreeMap::new();

        for (j, dock) in layout.docks.iter().enumerate() {
            let dock_at = format!("{at}/docks/{j}");
            if !seen_zones.insert(dock.zone) {
                out.push(
                    Invalid::manifest(
                        &format!("{dock_at}/zone"),
                        "duplicateZone",
                        format!(
                            "zone {:?} is listed twice in layout {:?}",
                            dock.zone.as_str(),
                            layout.name
                        ),
                    )
                    .with("zone", dock.zone.as_str()),
                );
            }
            if let Some(frac) = dock.size_fraction {
                if matches!(dock.zone, DockZone::Floating | DockZone::WindowSecondary) {
                    out.push(
                        Invalid::manifest(
                            &format!("{dock_at}/sizeFraction"),
                            "sizeFraction",
                            format!(
                                "sizeFraction is not allowed on {:?} docks",
                                dock.zone.as_str()
                            ),
                        )
                        .with("zone", dock.zone.as_str()),
                    );
                } else if !frac.is_finite() || frac <= 0.0 || frac > 1.0 {
                    out.push(Invalid::manifest(
                        &format!("{dock_at}/sizeFraction"),
                        "sizeFraction",
                        format!("sizeFraction {frac} must be finite and in (0, 1]"),
                    ));
                } else {
                    axis_fractions.insert(dock.zone, frac);
                }
            }
            for (k, surface) in dock.surfaces.iter().enumerate() {
                let s_at = format!("{dock_at}/surfaces/{k}");
                if !is_surface_ref(surface) {
                    out.push(
                        Invalid::manifest(
                            &s_at,
                            "surfaceRef",
                            format!(
                                "{surface:?} is not a surface reference (@<publisher>/<pack>:<name> or bare content name)"
                            ),
                        )
                        .with("surface", surface.as_str()),
                    );
                } else if let Some(first) = seen_surfaces.insert(surface.as_str(), s_at.clone()) {
                    out.push(
                        Invalid::manifest(
                            &s_at,
                            "duplicateLayoutSurface",
                            format!("surface {surface:?} is also placed at {first}"),
                        )
                        .with("surface", surface.as_str()),
                    );
                }
            }
        }

        // Opposing docked zones on the same axis cannot exceed 1.0 together.
        for (a, b) in [
            (DockZone::Left, DockZone::Right),
            (DockZone::Top, DockZone::Bottom),
        ] {
            if let (Some(&fa), Some(&fb)) = (axis_fractions.get(&a), axis_fractions.get(&b))
                && fa + fb > 1.0
            {
                out.push(Invalid::manifest(
                    &format!("{at}/docks"),
                    "sizeFractionSum",
                    format!("{} ({fa}) + {} ({fb}) exceeds 1.0", a.as_str(), b.as_str()),
                ));
            }
        }
    }
}

/// Validates a pane's optional `zones`, `defaultZone`, `minSize`, and `preferredSize` fields
/// (fc §5.7, §5.16).
pub(super) fn check_pane_geometry(pane: &Pane, at: &str, out: &mut Vec<Invalid>) {
    if let Some(zones) = &pane.zones {
        if zones.is_empty() {
            out.push(Invalid::manifest(
                &format!("{at}/zones"),
                "zonesEmpty",
                "zones, when present, must list at least one dock zone",
            ));
        }
        let mut seen = BTreeSet::new();
        for (i, z) in zones.iter().enumerate() {
            if !seen.insert(*z) {
                out.push(
                    Invalid::manifest(
                        &format!("{at}/zones/{i}"),
                        "duplicateZone",
                        format!("zone {:?} is listed twice", z.as_str()),
                    )
                    .with("zone", z.as_str()),
                );
            }
        }
        if let Some(def) = pane.default_zone
            && !zones.contains(&def)
        {
            out.push(
                Invalid::manifest(
                    &format!("{at}/defaultZone"),
                    "defaultZoneOutsideZones",
                    format!("defaultZone {:?} is not in zones", def.as_str()),
                )
                .with("zone", def.as_str()),
            );
        }
    } else if let Some(def) = pane.default_zone {
        out.push(
            Invalid::manifest(
                &format!("{at}/defaultZone"),
                "defaultZoneOutsideZones",
                format!(
                    "defaultZone {:?} requires zones to be declared",
                    def.as_str()
                ),
            )
            .with("zone", def.as_str()),
        );
    }
    check_sizes(pane.min_size, pane.preferred_size, at, out);
}

/// A pane's or panel's `minSize` and `preferredSize` at `at` (fc §5.16): each in density units,
/// the preferred one at least the minimum.
pub(super) fn check_sizes(
    min_size: Option<DensitySize>,
    preferred_size: Option<DensitySize>,
    at: &str,
    out: &mut Vec<Invalid>,
) {
    check_size(min_size, &format!("{at}/minSize"), out);
    check_size(preferred_size, &format!("{at}/preferredSize"), out);
    if let (Some(min), Some(pref)) = (min_size, preferred_size)
        && min.is_valid()
        && pref.is_valid()
        && (pref.width < min.width || pref.height < min.height)
    {
        out.push(Invalid::manifest(
            &format!("{at}/preferredSize"),
            "sizeRange",
            format!(
                "preferredSize ({}x{}) must be at least minSize ({}x{})",
                pref.width, pref.height, min.width, min.height
            ),
        ));
    }
}

fn check_size(size: Option<DensitySize>, at: &str, out: &mut Vec<Invalid>) {
    if let Some(s) = size
        && !s.is_valid()
    {
        out.push(Invalid::manifest(
            at,
            "densitySize",
            format!(
                "width ({}) and height ({}) must be finite density units in {MIN_DENSITY_SIZE}..={MAX_DENSITY_SIZE}",
                s.width, s.height
            ),
        ));
    }
}

fn is_surface_ref(s: &str) -> bool {
    is_content_name(s) || ContentRef::parse(s).is_ok()
}
