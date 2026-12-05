//! The UI contributions' codes (plan 8K Task 3, fc §5.12, §9): each row exists in the `plugins`
//! feature at its class (which fixes its exit), its details are typed, and the manifest refusals
//! of `contributes.ui` carry only keys `PLUGIN_MANIFEST_INVALID` declares.

use fin_errors::{Class, find};
use serde_json::{Value, json};

fn ok(code: &str, v: Value) {
    (find(code).unwrap().check)(&v).unwrap_or_else(|m| panic!("{code} {v}: {m}"));
}

fn bad(code: &str, v: Value) {
    assert!(
        (find(code).unwrap().check)(&v).is_err(),
        "{code} accepted {v}"
    );
}

#[test]
fn ui_codes_registered() {
    for code in ["UI_SPACE_UNKNOWN", "UI_TOOL_GESTURE_UNSUPPORTED"] {
        let e = find(code).unwrap_or_else(|| panic!("{code} has no row"));
        assert_eq!(e.feature, "plugins", "{code}");
        assert_eq!(e.class, Class::Validation, "{code}");
        assert!(!e.retired && !e.open, "{code}");
    }
}

#[test]
fn ui_details_are_typed() {
    ok(
        "UI_SPACE_UNKNOWN",
        json!({"space": "frame", "path": "/contributes/ui/handles/0/space"}),
    );
    ok(
        "UI_SPACE_UNKNOWN",
        json!({"space": "frame", "plugin": "@acme/glue"}),
    );
    bad("UI_SPACE_UNKNOWN", json!({}));
    bad("UI_SPACE_UNKNOWN", json!({"space": "frame", "tool": "x"}));
    ok(
        "UI_TOOL_GESTURE_UNSUPPORTED",
        json!({"tool": "crop-tool", "gesture": "rect"}),
    );
    ok(
        "UI_TOOL_GESTURE_UNSUPPORTED",
        json!({"tool": "crop-tool", "gesture": "rect", "plugin": "@acme/glue"}),
    );
    bad("UI_TOOL_GESTURE_UNSUPPORTED", json!({"tool": "crop-tool"}));
    bad(
        "UI_TOOL_GESTURE_UNSUPPORTED",
        json!({"tool": "crop-tool", "gesture": "rect", "space": "canvas"}),
    );
}

#[test]
fn ui_manifest_refusals_are_declared() {
    // The keys `fin-plugin-api`'s UI checks add (8K Tasks 2–3), each as one refusal shapes it.
    for details in [
        json!({"path": "/p", "reason": "liveSource", "source": "transport.time"}),
        json!({"path": "/p", "reason": "liveSource", "source": {"live": "transport.time"}}),
        json!({"path": "/p", "reason": "contextPath", "value": "nope"}),
        json!({"path": "/p", "reason": "argPointer", "command": "apply", "pointer": "/x"}),
        json!({"path": "/p", "reason": "linkOrigin", "origins": ["https://a.example"]}),
        json!({"path": "/p", "reason": "kernelParamTitle", "param": "blur.radius"}),
        json!({"path": "/p", "reason": "surfaceUnknown", "surface": "looks"}),
        json!({"path": "/p", "reason": "duplicateSurface", "id": "looks"}),
        json!({"path": "/p", "reason": "reserved", "name": "view"}),
        json!({"path": "/p", "reason": "handleParts", "shape": "box"}),
        json!({"path": "/p", "reason": "bindType", "param": "opacity"}),
        json!({"path": "/p", "reason": "slotUndeclared", "slot": "@acme/glue:look"}),
        json!({"path": "/p", "reason": "slotTarget", "slot": "@acme/glue:other/x"}),
        json!({"path": "/p", "reason": "foreignParam", "param": "rot"}),
        json!({"path": "/p", "reason": "toolGeometry", "command": "crop", "geometry": "rect"}),
    ] {
        ok("PLUGIN_MANIFEST_INVALID", details);
    }
}

#[test]
fn ui_rate_limited_registered_and_typed() {
    // 8K Task 9 (fc §6.4, §9): the host calls' budgets; a call may succeed later.
    let e = find("UI_RATE_LIMITED").expect("UI_RATE_LIMITED has no row");
    assert_eq!(e.feature, "plugins");
    assert_eq!(e.class, Class::Unavailable);
    assert!(!e.retired && !e.open);
    ok(
        "UI_RATE_LIMITED",
        json!({"plugin": "@acme/glue", "method": "ui.notify", "retryAfterMs": 9000}),
    );
    bad(
        "UI_RATE_LIMITED",
        json!({"plugin": "@acme/glue", "method": "ui.notify"}),
    );
    bad(
        "UI_RATE_LIMITED",
        json!({"plugin": "@acme/glue", "method": "ui.notify", "retryAfterMs": -1}),
    );
    // The surface a refusal names, when it names one.
    ok(
        "UI_SURFACE_UNKNOWN",
        json!({"plugin": "@acme/glue", "surface": "takes", "reason": "notRevealable"}),
    );
}
