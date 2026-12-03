//! `contributes.ui` typed by surface, the five kinds 8K adds, the stability marks and the
//! `preview` key (plan 8K Task 1; first-class spec §3.13, §3.14, §5).

use crate::support;

use std::collections::BTreeSet;

use fin_plugin_api::features::{Feature, PREVIEW};
use fin_plugin_api::{
    ContributionKind, FeatureId, Manifest, SourceClass, Stability, ValidateCtx, host_features,
};
use serde_json::{Value, json};
use support::{MemFiles, check, check_with, ctx, fixture, reasons, set, ui_contributes};

fn ui_keys() -> Vec<&'static str> {
    ContributionKind::ALL
        .iter()
        .map(|k| k.key())
        .filter(|k| k.starts_with("ui."))
        .collect()
}

/// The content pack contributing `ui` beside its font catalog and caption style, with
/// `requires` listing what it uses (and `field:preview` when `preview` is set).
fn ui_pack(ui: Value, preview: Option<Value>) -> Value {
    let mut v = set(fixture("content-pack"), "/contributes/ui", ui.clone());
    let contributes: Manifest = serde_json::from_value(v.clone()).unwrap();
    let mut requires: Vec<String> = contributes
        .contributes
        .kinds()
        .iter()
        .map(|k| format!("kind:{}", k.key()))
        .collect();
    if let Some(p) = preview {
        v = set(v, "/preview", p);
        requires.push(PREVIEW.id().to_string());
    }
    set(v, "/requires", json!(requires))
}

/// A host that also consumes `kinds` (as a later 8K task's will).
fn consuming(kinds: &[ContributionKind]) -> ValidateCtx<'static> {
    let mut c = ctx(SourceClass::Registry);
    c.features
        .extend(kinds.iter().map(|k| Feature::Kind(*k).id()));
    c
}

fn kinds_of(ui: Value) -> Vec<ContributionKind> {
    let m: Manifest =
        serde_json::from_value(set(fixture("content-pack"), "/contributes/ui", ui)).unwrap();
    m.contributes
        .kinds()
        .into_iter()
        .filter(|k| k.key().starts_with("ui."))
        .collect()
}

fn invalid_kinds(e: &fin_plugin_api::Invalid) -> &Value {
    &e.details["kinds"]
}

#[test]
fn ui_unknown_surface_is_schema_error() {
    // Decision 1: `contributes.ui` is typed, so an unknown surface fails the parse, at its
    // pointer, instead of reaching PLUGIN_CONTRIBUTION_UNSUPPORTED as an unknown kind.
    for (ui, path) in [
        (json!({ "nonsense": [] }), "/contributes/ui/nonsense"),
        (
            json!({ "overlays": { "timeline": [], "audio": [] } }),
            "/contributes/ui/overlays/audio",
        ),
        (
            json!({ "surfaces": { "cardz": [] } }),
            "/contributes/ui/surfaces/cardz",
        ),
        // A sub-kind is a key inside its parent, never a dotted key of `ui`.
        (
            json!({ "overlays.clip": [] }),
            "/contributes/ui/overlays.clip",
        ),
    ] {
        let v = set(fixture("content-pack"), "/contributes/ui", ui.clone());
        let errs = check(&v).unwrap_err();
        assert_eq!(errs.len(), 1, "{ui}: {errs:?}");
        assert_eq!(errs[0].code, "PLUGIN_MANIFEST_INVALID", "{ui}");
        assert_eq!(errs[0].reason(), Some("schema"), "{ui}");
        assert_eq!(errs[0].path(), Some(path), "{ui}");
        assert!(errs[0].message.contains("contributes.ui"), "{errs:?}");
    }
    // An explicit `null` is refused, never read as absent (it would contribute no kind and
    // skip every check), at its pointer.
    for (ui, path) in [
        (json!({ "panels": null }), "/contributes/ui/panels"),
        (json!({ "overlays": null }), "/contributes/ui/overlays"),
        (json!({ "surfaces": null }), "/contributes/ui/surfaces"),
        (
            json!({ "overlays": { "clip": null } }),
            "/contributes/ui/overlays/clip",
        ),
        (
            json!({ "surfaces": { "cards": null } }),
            "/contributes/ui/surfaces/cards",
        ),
        (
            json!({ "surfaces": { "panes": [], "toasts": null } }),
            "/contributes/ui/surfaces/toasts",
        ),
    ] {
        let v = set(fixture("content-pack"), "/contributes/ui", ui.clone());
        let errs = check(&v).unwrap_err();
        assert_eq!(errs.len(), 1, "{ui}: {errs:?}");
        assert_eq!(errs[0].reason(), Some("schema"), "{ui}");
        assert_eq!(errs[0].path(), Some(path), "{ui}");
    }
    // Another schema error in `ui` (a member that is not a list) is not pinned on a later
    // unknown key: only serde's unknown-field error is.
    let v = set(
        fixture("content-pack"),
        "/contributes/ui",
        json!({ "menus": 5, "nonsense": [] }),
    );
    let errs = check(&v).unwrap_err();
    assert_eq!(errs[0].reason(), Some("schema"));
    assert_eq!(errs[0].path(), Some(""), "{errs:?}");
    // A schema error elsewhere (an unknown top-level key, read before `contributes`) keeps the
    // manifest's own pointer, even beside a bad `ui`.
    let v = set(
        set(
            fixture("content-pack"),
            "/contributes/ui",
            json!({ "nonsense": [] }),
        ),
        "/aardvark",
        json!(1),
    );
    let errs = check(&v).unwrap_err();
    assert_eq!(errs[0].reason(), Some("schema"));
    assert_eq!(errs[0].path(), Some(""));
    // Every key of the tables parses.
    for key in fin_plugin_api::manifest::ui::UI_KEYS {
        let ui = match *key {
            "surfaces" | "overlays" => json!({ *key: {} }),
            _ => json!({ *key: [] }),
        };
        let v = set(fixture("content-pack"), "/contributes/ui", ui);
        assert!(serde_json::from_value::<Manifest>(v).is_ok(), "{key}");
    }
}

#[test]
fn ui_overlays_clip_is_its_own_kind() {
    use ContributionKind::{UiOverlays, UiOverlaysClip};
    assert_eq!(
        kinds_of(json!({ "overlays": { "clip": [] } })),
        [UiOverlaysClip]
    );
    assert_eq!(
        kinds_of(json!({ "overlays": { "timeline": [] } })),
        [UiOverlays]
    );
    assert_eq!(
        kinds_of(json!({ "overlays": { "preview": [] } })),
        [UiOverlays]
    );
    assert_eq!(
        kinds_of(json!({ "overlays": { "timeline": [], "preview": [], "clip": [] } })),
        [UiOverlays, UiOverlaysClip]
    );
    // An `overlays` naming no target contributes nothing, as an empty `ui`.
    assert_eq!(kinds_of(json!({ "overlays": {} })), []);
    // Each is refused by its own kind and feature id.
    let v = set(
        fixture("content-pack"),
        "/contributes/ui",
        json!({ "overlays": { "clip": [{ "id": "pauses", "for": "item:clip", "artifact": "transcript", "marks": "silences", "as": "ticks", "space": "itemTime" }] } }),
    );
    let errs = check(&v).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].code, "PLUGIN_CONTRIBUTION_UNSUPPORTED");
    assert_eq!(errs[0].details["kind"], json!("ui.overlays.clip"));
    assert_eq!(errs[0].details["feature"], json!("kind:ui.overlays.clip"));
}

#[test]
fn ui_surfaces_cards_is_its_own_kind() {
    use ContributionKind::{UiSurfaces, UiSurfacesCards};
    assert_eq!(
        kinds_of(json!({ "surfaces": { "cards": [] } })),
        [UiSurfacesCards]
    );
    for target in ["statusItems", "badges", "toasts", "panes"] {
        assert_eq!(
            kinds_of(json!({ "surfaces": { target: [] } })),
            [UiSurfaces],
            "{target}"
        );
    }
    assert_eq!(
        kinds_of(json!({ "surfaces": { "panes": [], "cards": [] } })),
        [UiSurfaces, UiSurfacesCards]
    );
    assert_eq!(kinds_of(json!({ "surfaces": {} })), []);
    // The typed `ui` survives a round trip through the manifest's serialisation.
    let v = set(
        fixture("content-pack"),
        "/contributes/ui",
        json!({ "surfaces": { "cards": [{ "for": "tidy", "tree": [], "state": { "type": "object", "additionalProperties": false, "properties": {} } }] }, "railItems": [] }),
    );
    let m: Manifest = serde_json::from_value(v).unwrap();
    let again: Manifest = serde_json::from_value(serde_json::to_value(&m).unwrap()).unwrap();
    assert_eq!(again, m);
    assert_eq!(
        serde_json::to_value(&m).unwrap()["contributes"]["ui"],
        json!({ "surfaces": { "cards": [{ "for": "tidy", "tree": [], "state": { "type": "object", "additionalProperties": false, "properties": {} } }] }, "railItems": [] })
    );
}

#[test]
fn every_ui_kind_is_preview() {
    // Owner decision 2026-11-28 (fc §14.0 Q6): every `ui.*` kind is preview; the rest stable.
    assert_eq!(ContributionKind::ALL.len(), 45);
    for kind in ContributionKind::ALL {
        let want = if kind.key().starts_with("ui.") {
            Stability::Preview
        } else {
            Stability::Stable
        };
        assert_eq!(kind.stability(), want, "{kind:?}");
    }
    assert_eq!(ui_keys().len(), 15);
    for key in [
        "ui.handles",
        "ui.tools",
        "ui.overlays.clip",
        "ui.editors",
        "ui.surfaces.cards",
    ] {
        let kind = ContributionKind::from_key(key).expect(key);
        assert_eq!(serde_json::to_value(kind).unwrap(), json!(key));
        assert_eq!(kind.stability(), Stability::Preview);
    }
    assert_eq!(
        serde_json::to_value(Stability::Preview).unwrap(),
        json!("preview")
    );
    assert_eq!(
        serde_json::to_value(Stability::Stable).unwrap(),
        json!("stable")
    );
}

#[test]
fn preview_undeclared_refused() {
    use ContributionKind::{UiPanels, UiThemes};
    let c = consuming(&[UiPanels, UiThemes]);
    let ui = json!({ "panels": [], "themes": [] });
    // Neither listed.
    let v = ui_pack(ui.clone(), None);
    let errs = check_with(&v, &MemFiles::full(), &c).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("previewUndeclared"));
    assert_eq!(errs[0].path(), Some("/preview"));
    assert_eq!(invalid_kinds(&errs[0]), &json!(["ui.themes", "ui.panels"]));
    // One listed, one not.
    let v = ui_pack(ui.clone(), Some(json!(["ui.panels"])));
    let errs = check_with(&v, &MemFiles::full(), &c).unwrap_err();
    assert_eq!(reasons(Err(errs.clone())), ["previewUndeclared"]);
    assert_eq!(invalid_kinds(&errs[0]), &json!(["ui.themes"]));
    // Both, in any order: valid, and `preview` round-trips.
    let v = ui_pack(ui.clone(), Some(json!(["ui.themes", "ui.panels"])));
    let m = check_with(&v, &MemFiles::full(), &c).unwrap();
    assert_eq!(m.preview, Some(vec![UiThemes, UiPanels]));
    // A kind this host does not consume is refused as unsupported, not asked for in preview.
    let v = ui_pack(ui, None);
    let errs = check_with(&v, &MemFiles::full(), &consuming(&[UiThemes])).unwrap_err();
    let got: Vec<(&str, Option<&str>)> =
        errs.iter().map(|e| (e.code.as_str(), e.reason())).collect();
    assert!(
        got.contains(&("PLUGIN_MANIFEST_INVALID", Some("previewUndeclared"))),
        "{got:?}"
    );
    let undeclared = errs
        .iter()
        .find(|e| e.reason() == Some("previewUndeclared"))
        .unwrap();
    assert_eq!(invalid_kinds(undeclared), &json!(["ui.themes"]));
    let unsupported: Vec<&Value> = errs
        .iter()
        .filter(|e| e.code == "PLUGIN_CONTRIBUTION_UNSUPPORTED")
        .map(|e| &e.details["kind"])
        .collect();
    assert_eq!(unsupported, [&json!("ui.panels")], "{errs:?}");
}

#[test]
fn ui_key_tables_match_the_types() {
    // `unknown_key`'s tables and the structs' fields are the same sets, both ways.
    use fin_plugin_api::manifest::ui::{UI_KEYS, UI_OVERLAY_KEYS, UI_SURFACE_KEYS};
    use fin_plugin_api::manifest::{UiContributions, UiOverlays, UiSurfaces};
    fn props(schema: schemars::Schema) -> BTreeSet<String> {
        let v = serde_json::to_value(schema).unwrap();
        v["properties"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect()
    }
    let set_of = |keys: &[&str]| keys.iter().map(|k| k.to_string()).collect::<BTreeSet<_>>();
    assert_eq!(
        props(schemars::schema_for!(UiContributions)),
        set_of(UI_KEYS)
    );
    assert_eq!(
        props(schemars::schema_for!(UiSurfaces)),
        set_of(UI_SURFACE_KEYS)
    );
    assert_eq!(
        props(schemars::schema_for!(UiOverlays)),
        set_of(UI_OVERLAY_KEYS)
    );
}

#[test]
fn contributes_schema_gains_ui_with_its_first_consumed_kind() {
    // `ui` stays out of `Contributes`' schema while no `ui.*` kind is consumed (the schema lists
    // the consumed kinds, and the freeze needs a `kind:ui.*` id to cover its fields); the
    // commit that consumes one must add it.
    let schema = serde_json::to_value(schemars::schema_for!(Manifest)).unwrap();
    let has_ui = schema["$defs"]["Contributes"]["properties"]
        .as_object()
        .unwrap()
        .contains_key("ui");
    let consumed_ui = fin_plugin_api::consumable(&host_features())
        .iter()
        .any(|k| k.key().starts_with("ui."));
    assert_eq!(
        has_ui, consumed_ui,
        "Contributes' schema has `ui` exactly when the host consumes a ui.* kind"
    );
}

#[test]
fn kinds_are_listed_in_table_order() {
    // Every `kinds` list (previewUndeclared, previewUnused, previewApi, the order of
    // PLUGIN_CONTRIBUTION_UNSUPPORTED) follows `ContributionKind::ALL`, which is the enum's order.
    assert!(ContributionKind::ALL.windows(2).all(|w| w[0] < w[1]));
}

#[test]
fn preview_unused_refused() {
    use ContributionKind::UiThemes;
    let c = consuming(&[UiThemes]);
    let ui = json!({ "themes": [] });
    // A stable kind, contributed or not, and a preview kind not contributed.
    for (listed, unused) in [
        (
            json!(["ui.themes", "captionStyles"]),
            json!(["captionStyles"]),
        ),
        (json!(["ui.themes", "skills"]), json!(["skills"])),
        (json!(["ui.themes", "ui.panels"]), json!(["ui.panels"])),
    ] {
        let v = ui_pack(ui.clone(), Some(listed.clone()));
        let errs = check_with(&v, &MemFiles::full(), &c).unwrap_err();
        assert_eq!(errs.len(), 1, "{listed}: {errs:?}");
        assert_eq!(errs[0].reason(), Some("previewUnused"), "{listed}");
        assert_eq!(errs[0].path(), Some("/preview"));
        assert_eq!(invalid_kinds(&errs[0]), &unused, "{listed}");
    }
    // A pack with no preview kind lists none; an empty list is fine.
    let v = ui_pack(json!({}), Some(json!(["ui.themes"])));
    assert_eq!(reasons(check(&v)), ["previewUnused"]);
    let v = ui_pack(json!({}), Some(json!([])));
    assert!(check(&v).is_ok(), "{:?}", check(&v));
    // Listed twice.
    let v = ui_pack(ui.clone(), Some(json!(["ui.themes", "ui.themes"])));
    let errs = check_with(&v, &MemFiles::full(), &c).unwrap_err();
    assert_eq!(reasons(Err(errs.clone())), ["duplicatePreview"]);
    assert_eq!(errs[0].path(), Some("/preview/1"));
    // Not a kind, or `null`: a schema error.
    for bad in [json!(["ui.nonsense"]), json!(null), json!("ui.themes")] {
        let v = ui_pack(ui.clone(), Some(bad.clone()));
        assert_eq!(
            reasons(check_with(&v, &MemFiles::full(), &c)),
            ["schema"],
            "{bad}"
        );
    }
}

#[test]
fn preview_needs_field_id() {
    use ContributionKind::UiThemes;
    let c = consuming(&[UiThemes]);
    assert!(host_features().contains(&PREVIEW.id()));
    assert_eq!(PREVIEW.id().as_str(), "field:preview");
    assert!(fin_plugin_api::features::DERIVED_FIELDS.contains(&PREVIEW));
    // `requires` without `field:preview`.
    let v = ui_pack(json!({ "themes": [] }), Some(json!(["ui.themes"])));
    let mut requires: Vec<Value> = v["requires"].as_array().unwrap().clone();
    requires.retain(|f| f != "field:preview");
    let v2 = set(v.clone(), "/requires", json!(requires));
    let errs = check_with(&v2, &MemFiles::full(), &c).unwrap_err();
    assert_eq!(reasons(Err(errs.clone())), ["featureUndeclared"]);
    assert_eq!(errs[0].details["features"], json!(["field:preview"]));
    // A legacy manifest (no `requires`) using it.
    let v3 = support::remove(v.clone(), "/requires");
    let errs = check_with(&v3, &MemFiles::full(), &c).unwrap_err();
    let undeclared = errs
        .iter()
        .find(|e| e.reason() == Some("featureUndeclared"))
        .unwrap();
    // With every feature the host announces (`ctx.features`), the theme kind too.
    let listed = undeclared.details["features"].as_array().unwrap();
    assert!(listed.contains(&json!("field:preview")), "{listed:?}");
    // A host without the id refuses the pack as PLUGIN_HOST_API, naming it.
    let mut older = consuming(&[UiThemes]);
    older.features.remove(&PREVIEW.id());
    let errs = check_with(&v, &MemFiles::full(), &older).unwrap_err();
    assert_eq!(errs[0].code, "PLUGIN_HOST_API", "{errs:?}");
    assert_eq!(errs[0].details["missing"], json!(["field:preview"]));
}

#[test]
fn ui_kinds_still_unsupported_until_served() {
    // Typed is not served: this host consumes no `ui.*` kind yet, so each is refused with its
    // own `kind:` feature id.
    let host = host_features();
    let ui: BTreeSet<FeatureId> = ui_keys()
        .iter()
        .map(|k| FeatureId::parse(&format!("kind:{k}")).unwrap())
        .collect();
    assert!(host.intersection(&ui).next().is_none());
    for key in ui_keys() {
        let v = set(
            fixture("content-pack"),
            "/contributes/ui",
            ui_contributes(key),
        );
        let errs = check(&v).unwrap_err();
        assert_eq!(errs.len(), 1, "{key}: {errs:?}");
        assert_eq!(errs[0].code, "PLUGIN_CONTRIBUTION_UNSUPPORTED", "{key}");
        assert_eq!(errs[0].details["kind"], json!(key));
        assert_eq!(errs[0].details["feature"], json!(format!("kind:{key}")));
    }
}
