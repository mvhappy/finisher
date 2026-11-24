//! What a plugin command returned, checked against the host's model (`src/plugin_outcome.rs`,
//! the native half of `pluginCommandOutcome`; plan arch-schema9 step 8.3). The crate is a napi
//! `cdylib` with nothing to link natively, so this includes the napi-free module by path.

#[path = "../src/plugin_outcome.rs"]
mod plugin_outcome;

use fin_core::{Rational, SCHEMA_VERSION, new_project};
use plugin_outcome::command_outcome;
use serde_json::{Value, json};

fn outcome(out: Value) -> Value {
    let project = new_project("p1".into(), "Demo".into(), Rational::from_int(30)).unwrap();
    let fields = json!({
        "txId": "01jd0000000000000000000009", "author": "user:a", "branch": "main", "baseRev": 0,
        "via": { "plugin": "acme.tools", "command": "mark" },
    });
    command_outcome(
        &serde_json::to_string(&project).unwrap(),
        &out.to_string(),
        &fields.to_string(),
    )
    .unwrap()
}

#[test]
fn a_plugin_tx_stamped_8_without_asset_ops_applies_at_9() {
    let out = outcome(json!({
        "kind": "tx", "schemaVersion": 8,
        "ops": [{ "op": "marker.add", "id": "$m", "timeline": "tl1", "at": "1", "label": "m" }],
    }));
    assert_eq!(out["ok"], true, "{out}");
    assert_eq!(out["kind"], "tx");
    assert_eq!(out["tx"]["schemaVersion"], SCHEMA_VERSION);
    assert_eq!(out["tx"]["ops"][0]["op"], "marker.add");
    assert!(out["bindings"]["$m"].is_string(), "{out}");
}

#[test]
fn a_plugin_tx_stamped_8_with_an_asset_add_is_invalid_with_the_steps_error() {
    let fp1 = format!("fp1:{}", "a".repeat(64));
    let add = json!({ "op": "asset.add", "id": "$a", "kind": "media", "path": "/m/a.mov",
                      "fingerprint": fp1 });
    let out = outcome(json!({
        "kind": "tx", "schemaVersion": 8,
        "ops": [{ "op": "marker.add", "id": "$m", "timeline": "tl1", "at": "1" }, add],
    }));
    // The host answers `invalid` as `PLUGIN_TX_INVALID` carrying this error
    // (`apps/finisherd/src/plugins/host/command-run.ts`).
    assert_eq!(out["ok"], false, "{out}");
    let e = &out["invalid"];
    assert_eq!(e["code"], "SCHEMA_VERSION", "{out}");
    assert_eq!(
        e["details"],
        json!({ "expected": 9, "actual": 8, "opIndex": 1, "op": "asset.add",
                "reason": "assetLocation" })
    );
    assert_eq!(e["fix"], "probe the file again and send the schema-9 shape");
}
