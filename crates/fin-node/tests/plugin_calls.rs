//! What a plugin command returned, checked against the host's model (`src/plugin_outcome.rs`,
//! the native half of `pluginCommandOutcome`; plan arch-schema9 step 8.3). The crate is a napi
//! `cdylib` with nothing to link natively, so this includes the napi-free module by path.

#[path = "../src/plugin_outcome.rs"]
mod plugin_outcome;

use fin_core::plugin_paths::{Roots, redact_for_plugin_in};
use fin_core::{Project, Rational, SCHEMA_VERSION, new_project};
use plugin_outcome::command_outcome;
use serde_json::{Value, json};

fn outcome(out: Value) -> Value {
    let project = new_project("p1".into(), "Demo".into(), Rational::from_int(30)).unwrap();
    outcome_on(&project, None, out)
}

fn outcome_on(project: &Project, seen: Option<&Project>, out: Value) -> Value {
    let fields = json!({
        "txId": "01jd0000000000000000000009", "author": "user:a", "branch": "main", "baseRev": 0,
        "via": { "plugin": "acme.tools", "command": "mark" },
    });
    let seen = seen.map(|s| serde_json::to_string(s).unwrap());
    command_outcome(
        &serde_json::to_string(project).unwrap(),
        &out.to_string(),
        &fields.to_string(),
        seen.as_deref(),
    )
    .unwrap()
}

/// #545: a text the plugin writes back as it read it is the real one in the transaction, read
/// against the pinned redacted project the host passes (redacted under the host's folders).
#[test]
fn a_text_written_back_as_read_commits_the_real_text() {
    let mut project = new_project("p1".into(), "Demo".into(), Rational::from_int(30)).unwrap();
    project.timelines[0].name = "From /Users/Jo Ann/plan.txt".into();
    let seen = redact_for_plugin_in(
        &project,
        &Roots::with_case_folding(["/Users/Jo Ann"], false),
    );
    assert_eq!(seen.timelines[0].name, "From plan.txt");
    let out = json!({ "kind": "tx", "ops": [
        { "op": "timeline.set", "timeline": "tl1", "path": "name", "value": "From plan.txt" },
    ] });
    let checked = outcome_on(&project, Some(&seen), out.clone());
    assert_eq!(checked["ok"], true, "{checked}");
    assert_eq!(
        checked["tx"]["ops"][0]["value"],
        "From /Users/Jo Ann/plan.txt"
    );
    // Without the pinned project, the restore reads the project redacted with no known root,
    // which the plugin did not read: the text is kept as written.
    let unpinned = outcome_on(&project, None, out);
    assert_eq!(unpinned["tx"]["ops"][0]["value"], "From plan.txt");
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

/// A plugin built against an SDK one model step ahead of the host (#720): its tx, stamped
/// host + 1, is refused before its ops decode, as `SCHEMA_VERSION` naming both versions, with
/// the fix of a host that is too old (update Finisher), not a rebuild against an older SDK.
#[test]
fn a_plugin_tx_stamped_host_plus_one_is_refused_naming_both_versions() {
    let ahead = SCHEMA_VERSION + 1;
    let out = outcome(json!({
        "kind": "tx", "schemaVersion": ahead,
        "ops": [{ "op": "marker.add", "id": "$m", "timeline": "tl1", "at": "1", "label": "m" }],
    }));
    assert_eq!(out["ok"], false, "{out}");
    let e = &out["invalid"];
    assert_eq!(e["code"], "SCHEMA_VERSION", "{out}");
    assert_eq!(
        e["details"],
        json!({ "expected": SCHEMA_VERSION, "actual": ahead })
    );
    let message = e["message"].as_str().unwrap_or_default();
    for v in [SCHEMA_VERSION, ahead] {
        assert!(message.contains(&v.to_string()), "{message}");
    }
    let fix = e["fix"].as_str().unwrap_or_default();
    assert!(
        fix.contains(&format!("update Finisher to model schema {ahead}")),
        "{fix}"
    );
}
