//! `select_ui` (plan 8K Task 4; first-class spec §4.3, §5.6, §5.7): the `ui.theme` and
//! `ui.layout` values 8I's resolver answered, resolved against the themes and layouts of the
//! content packs a project is offered, each under `<pack id>:<name>`. The layers themselves are
//! finisherd's (`apps/finisherd/test/ui-appearance.test.ts` drives a project's value through them).

use fin_plugin_api::Manifest;
use fin_plugin_api::manifest::ui::selection::{UiSelection, UiSelectionRequest, select_ui};
use fin_plugin_api::manifest::ui::themes::{ThemeBase, ThemeFallbackReason};
use fin_plugin_api::manifest::ui::tokens::{TokenValue, base_tokens};
use fin_plugin_api::manifest::ui::zones::{DockZone, LayoutFallbackReason, default_layout};
use serde_json::{Value, json};

fn pack(id: &str, ui: Value) -> Manifest {
    serde_json::from_value(json!({
        "manifestVersion": 1,
        "id": id,
        "version": "1.0.0",
        "kind": "content",
        "license": "MIT",
        "publisher": { "name": "Acme" },
        "hostApi": "^1.6.0",
        "preview": ["ui.themes", "ui.layouts"],
        "requires": ["kind:ui.themes", "kind:ui.layouts", "field:preview"],
        "contributes": { "ui": ui }
    }))
    .expect("the pack's manifest parses")
}

fn brand() -> Manifest {
    pack(
        "@acme/brand",
        json!({
            "themes": [
                { "name": "midnight", "base": "dark", "tokens": { "bg-canvas": "#050608" } },
                { "name": "daylight", "base": "light", "tokens": {} }
            ],
            "layouts": [{
                "name": "edit",
                "docks": [
                    { "zone": "left", "surfaces": ["@acme/brand:looks", "@absent/pack:ghost"] },
                    { "zone": "right", "surfaces": ["inspector"] }
                ]
            }]
        }),
    )
}

fn request(theme: Value, layout: Value) -> UiSelectionRequest {
    UiSelectionRequest {
        theme: Some(theme),
        layout: Some(layout),
        base: ThemeBase::Light,
        packs: Vec::new(),
        surfaces: Some(vec!["@acme/brand:looks".into(), "inspector".into()]),
    }
}

#[test]
fn select_ui_names_offered_packs_contributions() {
    let brand = brand();
    let other = pack(
        "@other/look",
        json!({ "themes": [{ "name": "midnight", "base": "light", "tokens": {} }] }),
    );
    let picked = select_ui(
        &request(json!("@acme/brand:midnight"), json!("@acme/brand:edit")),
        &[&other, &brand],
    );
    assert_eq!(
        picked.theme.selected.as_deref(),
        Some("@acme/brand:midnight")
    );
    assert_eq!(picked.theme.base, ThemeBase::Dark);
    assert_eq!(
        picked.theme.tokens.get("bg-canvas"),
        Some(&TokenValue::String("#050608".into()))
    );
    assert_eq!(picked.theme.fallback, None);
    assert_eq!(picked.layout.selected.as_deref(), Some("@acme/brand:edit"));
    assert_eq!(picked.layout.docks[0].zone, DockZone::Left);
    assert_eq!(picked.layout.docks[0].surfaces, vec!["@acme/brand:looks"]);
    assert_eq!(picked.layout.skipped_surfaces, vec!["@absent/pack:ghost"]);

    // The same name in another pack is that pack's: `@other/look:midnight` is the light one.
    let theirs = select_ui(
        &request(json!("@other/look:midnight"), Value::Null),
        &[&other, &brand],
    );
    assert_eq!(
        theirs.theme.selected.as_deref(),
        Some("@other/look:midnight")
    );
    assert_eq!(theirs.theme.base, ThemeBase::Light);
    assert_eq!(theirs.layout.fallback, Some(LayoutFallbackReason::Unset));
}

#[test]
fn select_ui_falls_back_and_says_why() {
    let brand = brand();
    // A pack that is not offered (here: not passed) contributes nothing.
    let gone = select_ui(
        &request(json!("@acme/brand:midnight"), json!("@acme/brand:edit")),
        &[],
    );
    assert_eq!(gone.theme.selected, None);
    assert_eq!(
        gone.theme.requested.as_deref(),
        Some("@acme/brand:midnight")
    );
    assert_eq!(gone.theme.fallback, Some(ThemeFallbackReason::UnknownRef));
    assert_eq!(gone.theme.base, ThemeBase::Light);
    assert_eq!(gone.theme.tokens, base_tokens(ThemeBase::Light));
    assert_eq!(gone.layout.fallback, Some(LayoutFallbackReason::UnknownRef));
    assert_eq!(gone.layout.requested.as_deref(), Some("@acme/brand:edit"));
    assert_eq!(gone.layout.docks, default_layout().docks);

    let malformed = select_ui(&request(json!(42), json!("../edit.json")), &[&brand]);
    assert_eq!(
        malformed.theme.fallback,
        Some(ThemeFallbackReason::InvalidRef)
    );
    assert_eq!(
        malformed.layout.fallback,
        Some(LayoutFallbackReason::InvalidRef)
    );

    let mut unset = request(Value::Null, Value::Null);
    unset.theme = None;
    let unset = select_ui(&unset, &[&brand]);
    assert_eq!(unset.theme.fallback, Some(ThemeFallbackReason::Unset));
    assert_eq!(unset.layout.fallback, Some(LayoutFallbackReason::Unset));
}

#[test]
fn selection_wire_shape() {
    // The request finisherd sends and the answer fin-node returns, as `@finisher/core-types`
    // types them: camelCase, a fallback's ref kept, absent members left out.
    let req: UiSelectionRequest = serde_json::from_value(json!({
        "theme": "@acme/brand:gone",
        "layout": null,
        "base": "dark",
        "packs": ["store/@acme/brand/1.0.0-000000000000"]
    }))
    .unwrap();
    assert_eq!(req.layout, None);
    assert!(
        serde_json::from_value::<UiSelectionRequest>(json!({ "base": "dark", "extra": 1 }))
            .is_err()
    );
    let answer = serde_json::to_value(select_ui(&req, &[])).unwrap();
    assert_eq!(answer["theme"]["fallback"], json!("unknownRef"));
    assert_eq!(answer["theme"]["requested"], json!("@acme/brand:gone"));
    assert!(answer["theme"].get("selected").is_none());
    assert_eq!(answer["layout"]["fallback"], json!("unset"));
    assert_eq!(answer["layout"]["skippedSurfaces"], json!([]));
    let back: UiSelection = serde_json::from_value(answer).unwrap();
    assert_eq!(back.theme.base, ThemeBase::Dark);
}
