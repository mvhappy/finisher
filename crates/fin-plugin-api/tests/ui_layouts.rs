//! Dock zones, density sizes, layouts, rail item targets and the `ui.layout` class-V key consumer
//! (plan 8K Task 4; first-class spec §4.3, §5.3, §5.7, §5.16).

use crate::support;

use std::collections::{BTreeMap, BTreeSet};

use fin_plugin_api::customise::{PrecedenceClass, check_value, kernel_key};
use fin_plugin_api::features::{Feature, PREVIEW};
use fin_plugin_api::manifest::ui::zones::{
    DOCK_ZONES, DensitySize, DockAssignment, DockZone, InstalledLayout, LayoutContribution,
    LayoutFallbackReason, default_layout, place_in_supported_zones, resolve_ui_layout,
};
use fin_plugin_api::{ContributionKind, Invalid, Manifest, SourceClass, ValidateCtx};
use serde_json::{Value, json};
use support::{MemFiles, check_with, ctx, fixture, set};

fn consuming(kinds: &[ContributionKind]) -> ValidateCtx<'static> {
    let mut c = ctx(SourceClass::Registry);
    c.features
        .extend(kinds.iter().map(|k| Feature::Kind(*k).id()));
    c
}

fn ui_pack(ui: Value, kinds: &[ContributionKind]) -> Value {
    let mut v = fixture("content-pack");
    v = set(v, "/contributes/ui", ui);
    let preview: Vec<&str> = kinds.iter().map(|k| k.key()).collect();
    let mut requires: Vec<String> = vec!["kind:fontCatalogs".into(), "kind:captionStyles".into()];
    requires.extend(kinds.iter().map(|k| format!("kind:{}", k.key())));
    requires.push(PREVIEW.id().to_string());
    v = set(v, "/preview", json!(preview));
    set(v, "/requires", json!(requires))
}

fn files() -> MemFiles {
    let en = json!({
        "style.boldPop": "Bold pop",
        "model.tiny": "Finds things",
        "layout.edit": "Edit workspace",
        "pane.looks": "Looks",
        "rail.looks": "Looks",
        "rail.panel": "Panel",
        "rail.styles": "Styles",
        "empty.none": "Nothing here",
    });
    MemFiles::full()
        .with("i18n/en.json", en.to_string().as_bytes())
        .with("ui/scopes.html", b"<!doctype html>")
}

fn validate_ui(ui: Value, kinds: &[ContributionKind]) -> Result<Manifest, Vec<Invalid>> {
    let v = ui_pack(ui, kinds);
    check_with(&v, &files(), &consuming(kinds))
}

#[test]
fn zones_closed_with_floating_and_secondary_window() {
    // Closed zone set includes `floating` and `window:secondary` from the start (fc §5.7, §5.16),
    // and excludes preview/overlay layers.
    let expected_zones: Vec<&str> = DockZone::ALL.iter().map(|z| z.as_str()).collect();
    assert_eq!(DOCK_ZONES, expected_zones.as_slice());
    assert!(DockZone::ALL.contains(&DockZone::Left));
    assert!(DockZone::ALL.contains(&DockZone::Right));
    assert!(DockZone::ALL.contains(&DockZone::Bottom));
    assert!(DockZone::ALL.contains(&DockZone::Top));
    assert!(DockZone::ALL.contains(&DockZone::Floating));
    assert!(DockZone::ALL.contains(&DockZone::WindowSecondary));
    assert_eq!(
        serde_json::to_value(DockZone::Floating).unwrap(),
        json!("floating")
    );
    assert_eq!(
        serde_json::to_value(DockZone::WindowSecondary).unwrap(),
        json!("window:secondary")
    );

    // Every closed zone parses; an unknown zone (like `preview`, `modal`, `center`) is a schema error.
    for zone in DOCK_ZONES {
        let parsed: DockZone = serde_json::from_value(json!(zone)).expect(zone);
        assert_eq!(parsed.as_str(), *zone);
    }
    for bad in ["preview", "modal", "center", "window:tertiary", ""] {
        assert!(
            serde_json::from_value::<DockZone>(json!(bad)).is_err(),
            "zone {bad:?} must not parse"
        );
    }

    // A client that lacks `floating` and `window:secondary` places those surfaces in their
    // default zone (fc §5.7).
    let layout = LayoutContribution {
        name: "dual-screen".into(),
        title: None,
        docks: vec![
            DockAssignment {
                zone: DockZone::Left,
                surfaces: vec!["@acme/pack:browser".into()],
                size_fraction: Some(0.2),
            },
            DockAssignment {
                zone: DockZone::Floating,
                surfaces: vec!["@acme/pack:scopes".into()],
                size_fraction: None,
            },
            DockAssignment {
                zone: DockZone::WindowSecondary,
                surfaces: vec!["@acme/pack:monitor".into()],
                size_fraction: None,
            },
        ],
    };
    let supported = [DockZone::Left, DockZone::Right, DockZone::Bottom];
    let mut defaults = BTreeMap::new();
    defaults.insert("@acme/pack:scopes".into(), DockZone::Right);
    defaults.insert("@acme/pack:monitor".into(), DockZone::Bottom);
    let placed = place_in_supported_zones(&layout, &supported, &defaults);
    assert!(placed.iter().all(|d| supported.contains(&d.zone)));
    let right = placed.iter().find(|d| d.zone == DockZone::Right).unwrap();
    assert_eq!(right.surfaces, vec!["@acme/pack:scopes"]);
    let bottom = placed.iter().find(|d| d.zone == DockZone::Bottom).unwrap();
    assert_eq!(bottom.surfaces, vec!["@acme/pack:monitor"]);
}

#[test]
fn layout_names_zones_and_surfaces_never_coordinates() {
    // Valid layout naming zones, surfaces and fractional sizes passes.
    let valid = json!({
        "layouts": [{
            "name": "edit",
            "title": "layout.edit",
            "docks": [
                { "zone": "left", "surfaces": ["@acme/pack:looks"], "sizeFraction": 0.22 },
                { "zone": "right", "surfaces": ["inspector"], "sizeFraction": 0.28 },
                { "zone": "bottom", "surfaces": ["@acme/pack:timeline-notes"], "sizeFraction": 0.3 },
                { "zone": "floating", "surfaces": ["@acme/pack:scopes"] },
                { "zone": "window:secondary", "surfaces": ["@acme/pack:reference"] }
            ]
        }]
    });
    validate_ui(valid, &[ContributionKind::UiLayouts]).expect("valid layout passes");

    // Any coordinate or pixel geometry field on a layout or dock is a schema error.
    for bad_dock in [
        json!({ "zone": "left", "surfaces": ["looks"], "x": 0, "y": 0 }),
        json!({ "zone": "left", "surfaces": ["looks"], "width": 300 }),
        json!({ "zone": "left", "surfaces": ["looks"], "height": 500 }),
        json!({ "zone": "left", "surfaces": ["looks"], "bounds": { "x": 0, "y": 0, "w": 300, "h": 400 } }),
        json!({ "zone": "left", "surfaces": ["looks"], "rect": [0, 0, 300, 400] }),
    ] {
        let ui = json!({ "layouts": [{ "name": "coords", "docks": [bad_dock] }] });
        let errs = validate_ui(ui, &[ContributionKind::UiLayouts]).unwrap_err();
        assert_eq!(errs[0].reason(), Some("schema"), "{errs:?}");
    }

    // Invalid size fractions (<= 0, > 1, on non-axis zones, or opposing docks summing > 1).
    for frac in [0.0, -0.2, 1.01] {
        let ui = json!({
            "layouts": [{
                "name": "bad-frac",
                "docks": [{ "zone": "left", "surfaces": ["looks"], "sizeFraction": frac }]
            }]
        });
        let errs = validate_ui(ui, &[ContributionKind::UiLayouts]).unwrap_err();
        assert_eq!(
            errs[0].reason(),
            Some("sizeFraction"),
            "frac={frac}: {errs:?}"
        );
    }
    for zone in ["floating", "window:secondary"] {
        let ui = json!({
            "layouts": [{
                "name": "non-axis-frac",
                "docks": [{ "zone": zone, "surfaces": ["looks"], "sizeFraction": 0.3 }]
            }]
        });
        let errs = validate_ui(ui, &[ContributionKind::UiLayouts]).unwrap_err();
        assert_eq!(
            errs[0].reason(),
            Some("sizeFraction"),
            "zone={zone}: {errs:?}"
        );
        assert_eq!(
            errs[0].path(),
            Some("/contributes/ui/layouts/0/docks/0/sizeFraction")
        );
    }
    let over_one = json!({
        "layouts": [{
            "name": "too-wide",
            "docks": [
                { "zone": "left", "surfaces": ["a"], "sizeFraction": 0.6 },
                { "zone": "right", "surfaces": ["b"], "sizeFraction": 0.5 }
            ]
        }]
    });
    let errs = validate_ui(over_one, &[ContributionKind::UiLayouts]).unwrap_err();
    assert_eq!(errs[0].reason(), Some("sizeFractionSum"), "{errs:?}");

    // Duplicate zone in one layout refused.
    let dup_zone = json!({
        "layouts": [{
            "name": "dup-zone",
            "docks": [
                { "zone": "left", "surfaces": ["a"] },
                { "zone": "left", "surfaces": ["b"] }
            ]
        }]
    });
    let errs = validate_ui(dup_zone, &[ContributionKind::UiLayouts]).unwrap_err();
    assert_eq!(errs[0].reason(), Some("duplicateZone"), "{errs:?}");

    // Invalid surface reference (e.g. coordinates or path) refused.
    let bad_ref = json!({
        "layouts": [{
            "name": "bad-ref",
            "docks": [{ "zone": "left", "surfaces": ["100,200"] }]
        }]
    });
    let errs = validate_ui(bad_ref, &[ContributionKind::UiLayouts]).unwrap_err();
    assert_eq!(errs[0].reason(), Some("surfaceRef"), "{errs:?}");

    // Duplicate surface across zones in one layout refused.
    let dup_surf = json!({
        "layouts": [{
            "name": "dup-surf",
            "docks": [
                { "zone": "left", "surfaces": ["@acme/pack:looks"] },
                { "zone": "right", "surfaces": ["@acme/pack:looks"] }
            ]
        }]
    });
    let errs = validate_ui(dup_surf, &[ContributionKind::UiLayouts]).unwrap_err();
    assert_eq!(errs[0].reason(), Some("duplicateLayoutSurface"), "{errs:?}");
}

#[test]
fn min_and_preferred_size_in_density_units() {
    // A pane declares supported zones, default zone, and min/preferred sizes in density units.
    let pane = |extra: Value| {
        let mut p = json!({
            "id": "looks",
            "title": "pane.looks",
            "tree": [{ "type": "empty", "text": { "key": "empty.none" } }]
        });
        if let (Some(dst), Some(src)) = (p.as_object_mut(), extra.as_object()) {
            for (k, v) in src {
                dst.insert(k.clone(), v.clone());
            }
        }
        json!({ "surfaces": { "panes": [p] } })
    };

    // Valid zones + density sizes.
    let ok = pane(json!({
        "zones": ["left", "right", "floating"],
        "defaultZone": "right",
        "minSize": { "width": 240, "height": 180 },
        "preferredSize": { "width": 320, "height": 420 }
    }));
    let m = validate_ui(ok, &[ContributionKind::UiSurfaces]).expect("valid pane sizes pass");
    let p = &m.contributes.ui.unwrap().surfaces.unwrap().panes.unwrap()[0];
    assert_eq!(p.default_zone, Some(DockZone::Right));
    assert_eq!(
        p.min_size,
        Some(DensitySize {
            width: 240.0,
            height: 180.0
        })
    );
    assert_eq!(
        p.preferred_size,
        Some(DensitySize {
            width: 320.0,
            height: 420.0
        })
    );

    // CSS pixel strings are refused as schema errors (must be numeric density units).
    let css_size = pane(json!({ "minSize": { "width": "240px", "height": "180px" } }));
    let errs = validate_ui(css_size, &[ContributionKind::UiSurfaces]).unwrap_err();
    assert_eq!(errs[0].reason(), Some("schema"), "{errs:?}");

    // Zero, negative, or oversized density units refused.
    for bad_size in [
        json!({ "width": 0, "height": 180 }),
        json!({ "width": -10, "height": 180 }),
        json!({ "width": 240, "height": 9999 }),
    ] {
        let ui = pane(json!({ "minSize": bad_size }));
        let errs = validate_ui(ui, &[ContributionKind::UiSurfaces]).unwrap_err();
        assert_eq!(errs[0].reason(), Some("densitySize"), "{errs:?}");
    }

    // `preferredSize` smaller than `minSize` refused.
    let inverted = pane(json!({
        "minSize": { "width": 300, "height": 200 },
        "preferredSize": { "width": 250, "height": 200 }
    }));
    let errs = validate_ui(inverted, &[ContributionKind::UiSurfaces]).unwrap_err();
    assert_eq!(errs[0].reason(), Some("sizeRange"), "{errs:?}");

    // `defaultZone` not in `zones` refused.
    let bad_default = pane(json!({
        "zones": ["left", "right"],
        "defaultZone": "bottom"
    }));
    let errs = validate_ui(bad_default, &[ContributionKind::UiSurfaces]).unwrap_err();
    assert_eq!(
        errs[0].reason(),
        Some("defaultZoneOutsideZones"),
        "{errs:?}"
    );

    // `defaultZone` without `zones` refused.
    let default_without_zones = pane(json!({
        "defaultZone": "right"
    }));
    let errs = validate_ui(default_without_zones, &[ContributionKind::UiSurfaces]).unwrap_err();
    assert_eq!(
        errs[0].reason(),
        Some("defaultZoneOutsideZones"),
        "{errs:?}"
    );
    assert_eq!(
        errs[0].path(),
        Some("/contributes/ui/surfaces/panes/0/defaultZone")
    );

    // Duplicate zone in pane's `zones` refused.
    let dup_zones = pane(json!({ "zones": ["left", "left"] }));
    let errs = validate_ui(dup_zones, &[ContributionKind::UiSurfaces]).unwrap_err();
    assert_eq!(errs[0].reason(), Some("duplicateZone"), "{errs:?}");

    // Empty `zones` list refused.
    let empty_zones = pane(json!({ "zones": [] }));
    let errs = validate_ui(empty_zones, &[ContributionKind::UiSurfaces]).unwrap_err();
    assert_eq!(errs[0].reason(), Some("zonesEmpty"), "{errs:?}");
}

#[test]
fn rail_item_opens_pane_panel_or_browser() {
    let kinds = [
        ContributionKind::UiSurfaces,
        ContributionKind::UiPanels,
        ContributionKind::UiRailItems,
    ];
    let base_ui = |rail: Value| {
        json!({
            "surfaces": {
                "panes": [{
                    "id": "looks",
                    "title": "pane.looks",
                    "tree": [{ "type": "empty", "text": { "key": "empty.none" } }]
                }]
            },
            "panels": [{ "id": "scopes", "title": "rail.panel", "entry": "ui/scopes.html", "zones": ["right"] }],
            "railItems": rail
        })
    };

    // Opens a pane, a panel, or any of the four closed host browsers: all valid.
    let valid = base_ui(json!([
        { "id": "r-pane", "label": "rail.looks", "icon": "sparkles", "opens": { "pane": "looks" } },
        { "id": "r-panel", "label": "rail.panel", "icon": "sliders", "opens": { "panel": "scopes" } },
        { "id": "r-styles", "label": "rail.styles", "icon": "type", "opens": { "browser": "styles" } }
    ]));
    validate_ui(valid, &kinds).expect("rail items opening pane, panel, browser pass");

    for browser in ["styles", "templates", "effects", "presets"] {
        let ui = base_ui(json!([
            { "id": "r-b", "label": "rail.styles", "icon": "type", "opens": { "browser": browser } }
        ]));
        validate_ui(ui, &kinds).expect(browser);
    }

    // Missing pane id refused with `surfaceUnknown`.
    let bad_pane = base_ui(json!([
        { "id": "r-pane", "label": "rail.looks", "icon": "sparkles", "opens": { "pane": "missing" } }
    ]));
    let errs = validate_ui(bad_pane, &kinds).unwrap_err();
    assert_eq!(errs[0].reason(), Some("surfaceUnknown"), "{errs:?}");
    assert_eq!(errs[0].path(), Some("/contributes/ui/railItems/0/opens"));

    // Missing panel id refused with `surfaceUnknown`.
    let bad_panel = base_ui(json!([
        { "id": "r-panel", "label": "rail.panel", "icon": "sliders", "opens": { "panel": "missing" } }
    ]));
    let errs = validate_ui(bad_panel, &kinds).unwrap_err();
    assert_eq!(errs[0].reason(), Some("surfaceUnknown"), "{errs:?}");
    assert_eq!(errs[0].path(), Some("/contributes/ui/railItems/0/opens"));

    // Unknown browser kind or non-target (e.g. URL) is a schema error.
    for bad_target in [
        json!({ "browser": "plugins" }),
        json!({ "url": "https://example.com" }),
    ] {
        let ui = base_ui(json!([
            { "id": "r-bad", "label": "rail.looks", "icon": "sparkles", "opens": bad_target }
        ]));
        let errs = validate_ui(ui, &kinds).unwrap_err();
        assert_eq!(errs[0].reason(), Some("schema"), "{errs:?}");
    }
}

#[test]
fn resolve_ui_layout_picks_installed_ref_or_falls_back() {
    // The helper under `select_ui` (`tests/ui_selection.rs`); the plan's
    // `ui_layout_key_resolves_layout_ref` drives a project's value through the layers to it in
    // `apps/finisherd/test/ui-appearance.test.ts`.
    // 8I Task 1's kernel key row for `ui.layout`: class V, project-settable, ref of `layout`.
    let key = kernel_key("ui.layout").expect("ui.layout is in KERNEL_KEYS");
    assert_eq!(key.class, PrecedenceClass::V);
    assert!(key.project_settable);
    assert!(!key.guarded);
    assert!(check_value("ui.layout", &json!("@acme/brand:edit")).is_ok());

    let custom = LayoutContribution {
        name: "edit".into(),
        title: None,
        docks: vec![
            DockAssignment {
                zone: DockZone::Left,
                surfaces: vec!["@acme/brand:looks".into(), "@absent/pack:ghost".into()],
                size_fraction: Some(0.25),
            },
            DockAssignment {
                zone: DockZone::Right,
                surfaces: vec!["inspector".into()],
                size_fraction: Some(0.25),
            },
        ],
    };
    let installed = [InstalledLayout {
        id: "@acme/brand:edit".into(),
        layout: &custom,
    }];
    let available: BTreeSet<String> = ["@acme/brand:looks".into(), "inspector".into()].into();

    // A `ui.layout` ref naming an installed layout selects it; absent plugin surfaces are skipped
    // (fc §5.7).
    let picked = resolve_ui_layout(
        Some(&json!("@acme/brand:edit")),
        &installed,
        Some(&available),
    );
    assert_eq!(picked.selected.as_deref(), Some("@acme/brand:edit"));
    assert_eq!(picked.requested.as_deref(), Some("@acme/brand:edit"));
    assert_eq!(picked.fallback, None);
    assert_eq!(picked.docks[0].surfaces, vec!["@acme/brand:looks"]);
    assert_eq!(picked.skipped_surfaces, vec!["@absent/pack:ghost"]);

    // An unknown ref falls back to the default layout and says so.
    let missing = resolve_ui_layout(Some(&json!("@acme/brand:gone")), &installed, None);
    assert_eq!(missing.selected, None);
    assert_eq!(missing.requested.as_deref(), Some("@acme/brand:gone"));
    assert_eq!(missing.fallback, Some(LayoutFallbackReason::UnknownRef));
    assert_eq!(missing.docks, default_layout().docks);

    // Unset and malformed refs fall back with their reasons.
    let unset = resolve_ui_layout(None, &installed, None);
    assert_eq!(unset.fallback, Some(LayoutFallbackReason::Unset));
    let invalid = resolve_ui_layout(Some(&json!(true)), &installed, None);
    assert_eq!(invalid.fallback, Some(LayoutFallbackReason::InvalidRef));
}

#[test]
fn layout_title_message_key_checked() {
    // Missing message key on layout `title` refused by `validate::messages`.
    let missing = json!({
        "layouts": [{
            "name": "edit",
            "title": "layout.missing",
            "docks": [{ "zone": "left", "surfaces": ["looks"] }]
        }]
    });
    let errs = validate_ui(missing, &[ContributionKind::UiLayouts]).unwrap_err();
    assert_eq!(errs[0].reason(), Some("messageKeyMissing"), "{errs:?}");
    assert_eq!(errs[0].path(), Some("/contributes/ui/layouts/0/title"));

    // Malformed message key on layout `title` refused.
    let malformed = json!({
        "layouts": [{
            "name": "edit",
            "title": "Not A Key",
            "docks": [{ "zone": "left", "surfaces": ["looks"] }]
        }]
    });
    let errs = validate_ui(malformed, &[ContributionKind::UiLayouts]).unwrap_err();
    assert_eq!(errs[0].reason(), Some("messageKey"), "{errs:?}");
    assert_eq!(errs[0].path(), Some("/contributes/ui/layouts/0/title"));
}

#[test]
fn place_in_supported_zones_edge_cases() {
    let layout = LayoutContribution {
        name: "multi".into(),
        title: None,
        docks: vec![DockAssignment {
            zone: DockZone::WindowSecondary,
            surfaces: vec!["@acme/pack:monitor".into()],
            size_fraction: None,
        }],
    };

    // When a surface's declared default zone is also unsupported by the client, fall back to the
    // first supported zone.
    let mut defaults = BTreeMap::new();
    defaults.insert("@acme/pack:monitor".into(), DockZone::Floating);
    let supported = [DockZone::Left, DockZone::Right];
    let placed = place_in_supported_zones(&layout, &supported, &defaults);
    assert_eq!(placed.len(), 1);
    assert_eq!(placed[0].zone, DockZone::Left);
    assert_eq!(placed[0].surfaces, vec!["@acme/pack:monitor"]);

    // When `supported_zones` is empty, nothing is placed.
    let none = place_in_supported_zones(&layout, &[], &defaults);
    assert!(none.is_empty());
}
