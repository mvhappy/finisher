//! Customisation's codes (plan 2026-11-28 sub-project 8I, Task 4; fc §9): each row exists at the
//! class the catalogue gives it, takes its typed details and refuses a key or value it does not
//! declare; the generated catalogue (`packages/contracts/errors.json`) lists them; the two status
//! warnings carry the warning class.

use fin_errors::{Class, find};
use serde_json::{Value, json};

const CUSTOMISE: [(&str, Class); 9] = [
    ("NAME_UNQUALIFIED", Class::Validation),
    ("PROVIDER_AMBIGUOUS", Class::Conflict),
    ("CUSTOMISE_KEY_UNKNOWN", Class::Validation),
    ("CUSTOMISE_LOCKED", Class::Denied),
    ("CUSTOMISE_NOT_PROJECT_SETTABLE", Class::Validation),
    ("CUSTOMISE_VALUE_TOO_LARGE", Class::Validation),
    ("PROFILE_UNKNOWN", Class::Validation),
    ("PROFILE_CHANGED", Class::Unavailable),
    ("CUSTOMISE_EDITED", Class::Unavailable),
];

fn ok(code: &str, v: Value) {
    let e = find(code).unwrap_or_else(|| panic!("{code} has no row"));
    (e.check)(&v).unwrap_or_else(|m| panic!("{code} {v}: {m}"));
}

fn bad(code: &str, v: Value) {
    let e = find(code).unwrap_or_else(|| panic!("{code} has no row"));
    assert!((e.check)(&v).is_err(), "{code} accepted {v}");
}

#[test]
fn customise_codes_typed() {
    for (code, class) in CUSTOMISE {
        let e = find(code).unwrap_or_else(|| panic!("{code} has no row"));
        assert_eq!(e.feature, "customise", "{code}");
        assert_eq!(e.class, class, "{code}");
        assert!(!e.open && !e.retired, "{code}");
    }
    let e =
        find("PLUGIN_NOT_ENABLED_FOR_PROJECT").expect("PLUGIN_NOT_ENABLED_FOR_PROJECT has no row");
    assert_eq!((e.feature, e.class), ("plugins", Class::Unavailable));
    assert!(!e.open && !e.retired);
    // 8L's code, not 8I's.
    assert!(find("WORKFLOW_CHANGED").is_none_or(|e| e.feature != "customise"));

    // A short name with no definition (with its candidates), or a command given none and no default.
    ok(
        "NAME_UNQUALIFIED",
        json!({"kind": "template", "name": "tall", "candidates": ["@acme/pack:tall"]}),
    );
    ok(
        "NAME_UNQUALIFIED",
        json!({"kind": "template", "reason": "noDefault"}),
    );
    bad("NAME_UNQUALIFIED", json!({"name": "tall"}));
    bad(
        "NAME_UNQUALIFIED",
        json!({"kind": "template", "reason": "other"}),
    );
    bad("NAME_UNQUALIFIED", json!({"kind": "template", "extra": 1}));

    ok(
        "PROVIDER_AMBIGUOUS",
        json!({"capability": "transcribe", "candidates": ["@a/x", "@b/y"]}),
    );
    bad("PROVIDER_AMBIGUOUS", json!({"capability": "transcribe"}));
    bad(
        "PROVIDER_AMBIGUOUS",
        json!({"capability": "transcribe", "candidates": [], "default": "@a/x"}),
    );

    for code in ["CUSTOMISE_KEY_UNKNOWN", "CUSTOMISE_NOT_PROJECT_SETTABLE"] {
        ok(code, json!({"key": "defaults.render.template"}));
        bad(code, json!({}));
        bad(code, json!({"key": "k", "layer": "user"}));
    }
    ok(
        "CUSTOMISE_LOCKED",
        json!({"key": "agent.harness", "by": "managed"}),
    );
    bad(
        "CUSTOMISE_LOCKED",
        json!({"key": "agent.harness", "by": "user"}),
    );
    bad("CUSTOMISE_LOCKED", json!({"key": "agent.harness"}));

    // A personal value over its key's cap (sub-project 9 Task 46): the key, the cap and the size.
    ok(
        "CUSTOMISE_VALUE_TOO_LARGE",
        json!({"key": "ui.arrangements", "max": 32768, "size": 40000}),
    );
    bad(
        "CUSTOMISE_VALUE_TOO_LARGE",
        json!({"key": "ui.arrangements"}),
    );
    bad(
        "CUSTOMISE_VALUE_TOO_LARGE",
        json!({"key": "ui.arrangements", "max": 32768, "size": 40000, "value": "x"}),
    );

    ok("PROFILE_UNKNOWN", json!({"id": "@acme/pack:studio"}));
    bad("PROFILE_UNKNOWN", json!({}));
    bad(
        "PROFILE_UNKNOWN",
        json!({"id": "@acme/pack:studio", "layer": "user"}),
    );
    bad(
        "PLUGIN_NOT_ENABLED_FOR_PROJECT",
        json!({"plugin": "@acme/x", "projectId": "p", "by": "person", "branch": "main"}),
    );

    let by = ["server", "managed", "profile", "projectFile", "person"];
    for b in by {
        ok(
            "PLUGIN_NOT_ENABLED_FOR_PROJECT",
            json!({"plugin": "@acme/x", "projectId": "p", "by": b}),
        );
    }
    bad(
        "PLUGIN_NOT_ENABLED_FOR_PROJECT",
        json!({"plugin": "@acme/x", "projectId": "p", "by": "agent"}),
    );
    // Without a project (8I Task 11b): `managed` narrows a call that names none, and a kind it
    // forbids is named (Task 11c).
    ok(
        "PLUGIN_NOT_ENABLED_FOR_PROJECT",
        json!({"plugin": "@acme/x", "by": "managed"}),
    );
    ok(
        "PLUGIN_NOT_ENABLED_FOR_PROJECT",
        json!({"plugin": "@acme/x", "by": "managed", "kind": "hooks"}),
    );
    ok(
        "PLUGIN_NOT_ENABLED_FOR_PROJECT",
        json!({"plugin": "@acme/x", "projectId": "p", "by": "managed", "kind": "commands"}),
    );
    // `projectId` is optional for every `by`: the schema does not tie it to `by` (one struct, so
    // the generated TypeScript stays one shape); the server never sends `person` without one.
    ok(
        "PLUGIN_NOT_ENABLED_FOR_PROJECT",
        json!({"plugin": "@acme/x", "by": "person"}),
    );
    bad(
        "PLUGIN_NOT_ENABLED_FOR_PROJECT",
        json!({"plugin": "@acme/x", "by": "managed", "kind": 3}),
    );
    bad("PLUGIN_NOT_ENABLED_FOR_PROJECT", json!({"by": "managed"}));
}

/// The warnings name the layer they come from: the value order's layers (owner answer 3), `folder`
/// reserved but a layer name all the same.
#[test]
fn warning_class_for_status_codes() {
    // Warnings in `server.status`, `fin status` and a session's start, never what a command exits
    // with: the catalogue's warning class, as the other status warnings (`SANDBOX_DISABLED`).
    for code in ["PROFILE_CHANGED", "CUSTOMISE_EDITED"] {
        assert_eq!(
            find(code).unwrap().class,
            find("SANDBOX_DISABLED").unwrap().class,
            "{code}"
        );
    }
    let layers = [
        "managed", "local", "project", "folder", "user", "server", "plugin", "bundled", "kernel",
    ];
    for layer in layers {
        ok(
            "PROFILE_CHANGED",
            json!({"id": "@acme/pack:studio", "layer": layer}),
        );
        ok(
            "CUSTOMISE_EDITED",
            json!({"layer": layer, "keys": ["agent.harness"]}),
        );
    }
    bad(
        "PROFILE_CHANGED",
        json!({"id": "@acme/pack:studio", "layer": "workspace"}),
    );
    bad("PROFILE_CHANGED", json!({"id": "@acme/pack:studio"}));
    bad("CUSTOMISE_EDITED", json!({"layer": "user"}));
    bad(
        "PROFILE_CHANGED",
        json!({"id": "@acme/pack:studio", "layer": "user", "sha256": "aa"}),
    );
    bad(
        "CUSTOMISE_EDITED",
        json!({"layer": "user", "keys": [], "by": "person"}),
    );
    bad(
        "CUSTOMISE_EDITED",
        json!({"layer": "user", "keys": "agent.harness"}),
    );
}

/// The generated catalogue the TypeScript side reads lists every 8I code at its class and feature.
#[test]
fn catalogue_has_8i_codes() {
    let path = format!(
        "{}/../../packages/contracts/errors.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let codes = doc["codes"].as_array().unwrap();
    let row = |code: &str| {
        codes
            .iter()
            .find(|r| r["code"] == code)
            .unwrap_or_else(|| panic!("{code} not in errors.json (run `pnpm regen`)"))
    };
    for (code, class) in CUSTOMISE {
        let r = row(code);
        assert_eq!(r["feature"], "customise", "{code}");
        assert_eq!(r["class"], class.to_string(), "{code}");
        assert!(r["details"]["$ref"].is_string(), "{code} details are typed");
    }
    assert_eq!(row("PLUGIN_NOT_ENABLED_FOR_PROJECT")["feature"], "plugins");
    // The warnings' layers are exactly the value order's (owner answer 3), `folder` reserved and
    // no `workspace`: a new or renamed layer is a change of this catalogue, not of a reader.
    let layers: Vec<&str> = doc["$defs"]["CustomiseLayer"]["enum"]
        .as_array()
        .expect("CustomiseLayer is a string enum")
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(
        layers,
        [
            "kernel", "bundled", "plugin", "server", "user", "folder", "project", "local",
            "managed"
        ]
    );
}
