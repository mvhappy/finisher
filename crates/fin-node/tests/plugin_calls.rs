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

/// A plugin built against an SDK below the host's breaking step (the newest schema the host's
/// client-op steps cannot bring up) is refused with the plugin's own fix, a rebuild against this
/// host's SDK; never the "update Finisher" fix of a plugin ahead of the host (#720).
#[test]
fn a_plugin_tx_below_the_breaking_step_keeps_the_rebuild_fix() {
    let old = (0..SCHEMA_VERSION)
        .rev()
        .find(|&v| !fin_core::upgrade::client_ops::client_ops_readable(v))
        .expect("a schema below every client-op step");
    let out = outcome(json!({
        "kind": "tx", "schemaVersion": old,
        "ops": [{ "op": "marker.add", "id": "$m", "timeline": "tl1", "at": "1", "label": "m" }],
    }));
    assert_eq!(out["ok"], false, "{out}");
    let e = &out["invalid"];
    assert_eq!(e["code"], "SCHEMA_VERSION", "{out}");
    assert_eq!(
        e["details"],
        json!({ "expected": SCHEMA_VERSION, "actual": old })
    );
    assert_eq!(
        e["fix"], "rebuild the plugin against this host's SDK",
        "{out}"
    );
}

/// #720 (owner ruling, option 1): a plugin outcome stamped host + 1 with a floor the host meets
/// and plain ops is read by the host's strict read and applied at the host's version, the floor
/// taken off; the same with a floor above the host keeps the `SCHEMA_VERSION` refusal above.
#[test]
fn a_plugin_tx_one_step_ahead_with_a_met_floor_applies_at_the_hosts_version() {
    let ahead = SCHEMA_VERSION + 1;
    let ops =
        json!([{ "op": "marker.add", "id": "$m", "timeline": "tl1", "at": "1", "label": "m" }]);
    let out = outcome(json!({
        "kind": "tx", "schemaVersion": ahead, "minSchemaVersion": SCHEMA_VERSION, "ops": ops,
    }));
    assert_eq!(out["ok"], true, "{out}");
    assert_eq!(out["tx"]["schemaVersion"], SCHEMA_VERSION);
    assert!(out["tx"].get("minSchemaVersion").is_none(), "{out}");
    assert!(out["bindings"]["$m"].is_string(), "{out}");
    let above = outcome(json!({
        "kind": "tx", "schemaVersion": ahead, "minSchemaVersion": ahead, "ops": ops,
    }));
    assert_eq!(above["invalid"]["code"], "SCHEMA_VERSION", "{above}");
}

/// #720: what the Rust SDK sends to a host announcing `wire:tx.minSchemaVersion` (its version and
/// its floor, `CommandOut::with_floor_for`) is accepted by a host one step behind it, plain ops
/// committed at the host's version; this host announces it. The host one step
/// behind this build is older code whose rule is relative to its version, so the outcome is
/// shifted up one step and given to this build's host, as a host at `SCHEMA_VERSION` reads a
/// plugin built one step ahead of it.
#[test]
fn the_rust_sdks_outcome_one_step_ahead_applies_at_the_hosts_version() {
    let op = serde_json::from_value(
        json!({ "op": "marker.add", "id": "$m", "timeline": "tl1", "at": "1", "label": "m" }),
    )
    .unwrap();
    let host = fin_plugin_api::host_features();
    let reads = host.contains(&fin_plugin_api::features::TX_FLOOR.id());
    assert!(reads, "this host announces it reads the floor");
    let out = fin_plugin_api::protocol::CommandOut::tx(vec![op]).with_floor_for(reads);
    let mut sent = serde_json::to_value(out).unwrap();
    assert_eq!(sent["schemaVersion"], SCHEMA_VERSION);
    // After a breaking last step (schema 11, #724) there is no floor and no host one step
    // behind reads this SDK's ops: nothing more to check until an additive step.
    let Some(floor) = fin_core::upgrade::floor_for(SCHEMA_VERSION) else {
        assert!(sent.get("minSchemaVersion").is_none(), "{sent}");
        return;
    };
    assert_eq!(sent["minSchemaVersion"], floor, "{sent}");
    sent["schemaVersion"] = json!(SCHEMA_VERSION + 1);
    sent["minSchemaVersion"] = json!(floor + 1);
    let out = outcome(sent);
    assert_eq!(out["ok"], true, "{out}");
    assert_eq!(out["tx"]["schemaVersion"], SCHEMA_VERSION);
    assert!(out["bindings"]["$m"].is_string(), "{out}");
}

/// #720: a plugin outcome one step ahead with an op or key the host cannot read is refused for
/// that outcome only, `EDIT_TOO_NEW {serverSchema, clientSchema, op?, key?}`, the error a client's
/// edit gets (not a protocol error).
#[test]
fn a_plugin_tx_one_step_ahead_with_an_unknown_op_or_key_is_edit_too_new() {
    let ahead = SCHEMA_VERSION + 1;
    let marker =
        json!({ "op": "marker.add", "id": "$m", "timeline": "tl1", "at": "1", "label": "m" });
    let mut glow = marker.clone();
    glow["glow"] = json!(true);
    for (ops, details) in [
        (
            json!([marker, { "op": "skew.probe", "value": "seen" }]),
            json!({ "serverSchema": SCHEMA_VERSION, "clientSchema": ahead, "op": "skew.probe" }),
        ),
        (
            json!([glow]),
            json!({ "serverSchema": SCHEMA_VERSION, "clientSchema": ahead, "op": "marker.add",
                    "key": "glow" }),
        ),
        // Review finding 4: decodes, but names a parameter the host has no spec for at apply.
        (
            json!([{ "op": "timeline.set", "timeline": "tl1", "path": "futureParam",
                     "value": 1 }]),
            json!({ "serverSchema": SCHEMA_VERSION, "clientSchema": ahead,
                    "key": "futureParam" }),
        ),
    ] {
        let out = outcome(json!({
            "kind": "tx", "schemaVersion": ahead, "minSchemaVersion": SCHEMA_VERSION, "ops": ops,
        }));
        assert_eq!(out["ok"], false, "{out}");
        let e = &out["invalid"];
        assert_eq!(e["code"], "EDIT_TOO_NEW", "{out}");
        assert_eq!(e["details"], details);
        assert!(
            e["message"]
                .as_str()
                .unwrap_or_default()
                .contains("server update needed"),
            "{out}"
        );
        assert_eq!(
            e["fix"],
            json!(format!("update the server to model schema {ahead}"))
        );
    }
}
