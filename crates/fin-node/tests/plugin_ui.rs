//! A surface's state document and a render's context (`src/plugin_ui.rs`, the native half of
//! `pluginUiState` and `pluginUiRenderContext`; plan 8K Task 8, first-class spec §5.4, §5.13).
//! The crate is a napi `cdylib` with nothing to link natively, so this includes the napi-free
//! module by path.

#[path = "../src/plugin_ui.rs"]
mod plugin_ui;

use plugin_ui::{render_context, state_check};
use serde_json::{Value, json};

/// A pane's declared `state`: `{rows: [{title: string ≤ 40}] ≤ 3}`.
fn schema() -> String {
    json!({
        "type": "object",
        "properties": {
            "rows": {
                "type": "array",
                "maxItems": 3,
                "items": { "type": "object", "properties": { "title": { "type": "string", "maxLength": 40 } }, "required": ["title"], "additionalProperties": false }
            }
        },
        "required": ["rows"],
        "additionalProperties": false
    })
    .to_string()
}

fn check(state: Value) -> Value {
    state_check(&schema(), &state.to_string()).unwrap()
}

#[test]
fn state_within_schema_accepted() {
    assert_eq!(
        check(json!({ "rows": [{ "title": "Take 1" }] })),
        json!({ "ok": true })
    );
}

#[test]
fn state_over_schema_refused() {
    let got = check(json!({ "rows": [{ "title": 3 }, { "name": "x" }] }));
    assert_eq!(got["ok"], json!(false));
    let problems = got["problems"].as_array().unwrap();
    assert!(!problems.is_empty(), "{got}");
    // Every problem names where it is and why, never the value itself.
    for p in problems {
        assert!(
            p["path"].is_string() && p["reason"].is_string() && p["message"].is_string(),
            "{p}"
        );
    }
    assert!(
        problems
            .iter()
            .any(|p| p["path"].as_str().unwrap().starts_with("/rows/0")),
        "{got}"
    );
    // A state that is no JSON value at all is refused the same way, not a crash.
    assert!(state_check(&schema(), "{").is_err());
}

#[test]
fn state_over_64k_refused() {
    // Within the schema item by item, but 64 KiB + 1 serialised: one `size` problem, checked first.
    let open = json!({ "type": "object", "properties": { "blob": { "type": "string" } }, "additionalProperties": false }).to_string();
    let fits = "x".repeat(64 * 1024 - r#"{"blob":""}"#.len());
    assert_eq!(
        state_check(&open, &json!({ "blob": fits }).to_string()).unwrap(),
        json!({ "ok": true })
    );
    let over = format!("{fits}x");
    let got = state_check(&open, &json!({ "blob": over }).to_string()).unwrap();
    assert_eq!(got["ok"], json!(false));
    assert_eq!(got["problems"].as_array().unwrap().len(), 1, "{got}");
    assert_eq!(got["problems"][0]["path"], json!(""));
    assert_eq!(got["problems"][0]["reason"], json!("size"));
}

#[test]
fn render_context_has_no_live_sources() {
    // A surface declares host-context paths; the client's context holds live sources and
    // undeclared paths too. Only the declared host-context paths reach the render, the project
    // and branch are the host's, and a missing one reads null.
    let depends = json!([
        "selection.count",
        "playhead",
        "project.id",
        "branch.id",
        "settings.mode",
        "transport.time"
    ])
    .to_string();
    let client = json!({
        "selection.count": 2,
        "selection.ids": ["c1"],
        "playhead": "3/2",
        "project.id": "forged",
        "transport.time": 1.5,
        "transport.playing": true,
        "audio.levels.master": 0.7,
        "job.progress": 0.3,
        "render.progress": 0.9
    })
    .to_string();
    let got: Value =
        serde_json::from_str(&render_context(&depends, &client, "01P", "01B").unwrap()).unwrap();
    assert_eq!(
        got,
        json!({ "selection.count": 2, "playhead": "3/2", "project.id": "01P", "branch.id": "01B", "settings.mode": null })
    );
    // A level change gives the same context: nothing reruns.
    let louder = client.replace("0.7", "0.1").replace("1.5", "9.5");
    assert_eq!(
        render_context(&depends, &louder, "01P", "01B").unwrap(),
        got.to_string()
    );
    // A client context that is no object is refused.
    assert!(render_context(&depends, "[1]", "01P", "01B").is_err());
}

/// A reveal's ids are resolved on its branch (plan 8K Task 9, fc §5.15): those the project does
/// not hold come back, in order; a project that does not decode is an error.
#[test]
fn reveal_ids_missing_on_the_branch() {
    let project = fin_core::model::new_project(
        "p1".into(),
        "P".into(),
        fin_core::time::Rational::new(30, 1).unwrap(),
    )
    .unwrap();
    let json = serde_json::to_string(&project).unwrap();
    assert_eq!(
        plugin_ui::missing_ids(&json, r#"["tl1","t1","t2"]"#).unwrap(),
        Vec::<String>::new()
    );
    assert_eq!(
        plugin_ui::missing_ids(&json, r#"["t1","gone","tl1","x"]"#).unwrap(),
        vec!["gone".to_string(), "x".to_string()]
    );
    assert!(plugin_ui::missing_ids("{}", r#"["t1"]"#).is_err());
}
