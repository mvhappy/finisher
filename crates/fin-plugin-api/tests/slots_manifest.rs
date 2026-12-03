//! The `slots` contribution (plan 8H Task 11; first-class spec §3.7): a plugin's own typed
//! values on a project, timeline, track, item or asset, each with a schema in the argument
//! subset and a byte cap. The kind is consumable only once the host announces `kind:slots`
//! (8H Task 13), so these tests validate against a feature set holding it.

use crate::support;

use std::collections::BTreeSet;

use fin_plugin_api::features::{FeatureId, PENDING_FEATURES};
use fin_plugin_api::manifest::{MAX_SLOT_BYTES, SlotContribution, SlotOn};
use fin_plugin_api::{
    ContributionKind, Invalid, Manifest, SourceClass, ValidateCtx, host_features,
};
use serde_json::{Value, json};
use support::{MemFiles, check, check_with, ctx, fixture, set};

const KIND: &str = "kind:slots";

fn look() -> Value {
    json!({
        "name": "look",
        "on": "item",
        "schema": {
            "type": "object",
            "additionalProperties": false,
            "properties": { "x": { "type": "number" }, "tags": { "type": "array", "items": { "type": "string" } } }
        },
        "maxBytes": 2048
    })
}

fn plugin_with(slots: Value) -> Value {
    let v = set(fixture("code-node"), "/requires", json!([KIND]));
    set(v, "/contributes", json!({ "slots": slots }))
}

fn plugin() -> Value {
    plugin_with(json!([look()]))
}

/// This host's features plus `kind:slots` (what Task 13 announces).
fn with_feature() -> ValidateCtx<'static> {
    let mut features: BTreeSet<FeatureId> = host_features();
    features.insert(FeatureId::parse(KIND).unwrap());
    ValidateCtx {
        features,
        ..ctx(SourceClass::Registry)
    }
}

fn run(v: &Value) -> Result<Manifest, Vec<Invalid>> {
    check_with(v, &MemFiles::full(), &with_feature())
}

fn one(v: &Value) -> Invalid {
    let errs = run(v).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:#?}");
    errs.into_iter().next().unwrap()
}

/// The only error is `PLUGIN_MANIFEST_INVALID` at `path` with `reason`.
fn refused(v: &Value, path: &str, reason: &str) -> Invalid {
    let e = one(v);
    assert_eq!(e.code, "PLUGIN_MANIFEST_INVALID", "{e:?}");
    assert_eq!((e.path(), e.reason()), (Some(path), Some(reason)), "{e:?}");
    e
}

#[test]
fn slot_schema_in_subset() {
    let m = run(&plugin()).unwrap();
    let slots = m.contributes.slots.as_ref().unwrap();
    assert_eq!(slots.len(), 1);
    assert_eq!(slots[0].on, SlotOn::Item);
    assert_eq!(slots[0].max_bytes, 2048);
    assert!(m.contributes.kinds().contains(&ContributionKind::Slots));
    // It serialises back unchanged.
    assert_eq!(
        serde_json::to_value(&m).unwrap()["contributes"]["slots"],
        json!([look()])
    );
    // Present but empty is still the kind.
    let empty = plugin_with(json!([]));
    assert!(run(&empty).unwrap().contributes.slots.unwrap().is_empty());
    // A schema outside the subset (an unsupported keyword, a non-object top) is refused at the
    // slot's `schema`, with where and what.
    for (bad, problem) in [
        (json!({ "type": "string" }), "topType"),
        (
            json!({ "type": "object", "oneOf": [{ "type": "object" }] }),
            "",
        ),
    ] {
        let e = one(&set(plugin(), "/contributes/slots/0/schema", bad));
        assert_eq!(e.code, "PLUGIN_MANIFEST_INVALID", "{e:?}");
        assert_eq!(e.path(), Some("/contributes/slots/0/schema"), "{e:?}");
        assert_eq!(e.reason(), Some("slotSchema"), "{e:?}");
        assert!(e.details.contains_key("at") && e.details.contains_key("problem"));
        if !problem.is_empty() {
            assert_eq!(e.details["problem"], json!(problem), "{e:?}");
        }
    }
}

#[test]
fn slot_schema_budget_refused() {
    // More patterns than the admission budget allows (`CompiledArgs::new`).
    let props: serde_json::Map<String, Value> = (0..80)
        .map(|i| {
            (
                format!("p{i}"),
                json!({ "type": "string", "pattern": format!("^a{i}$") }),
            )
        })
        .collect();
    let schema = json!({ "type": "object", "additionalProperties": false, "properties": props });
    let e = one(&set(plugin(), "/contributes/slots/0/schema", schema));
    assert_eq!(e.reason(), Some("slotSchema"), "{e:?}");
    assert_eq!(e.path(), Some("/contributes/slots/0/schema"));
    // The budget is what refused it, not another schema rule.
    assert_eq!(e.details["problem"], json!("budget"), "{e:?}");
}

#[test]
fn max_bytes_over_16k_refused() {
    assert_eq!(MAX_SLOT_BYTES, 16_384);
    // Exactly the cap is fine.
    run(&set(
        plugin(),
        "/contributes/slots/0/maxBytes",
        json!(16_384),
    ))
    .unwrap();
    for bad in [16_385, 0] {
        let e = refused(
            &set(plugin(), "/contributes/slots/0/maxBytes", json!(bad)),
            "/contributes/slots/0/maxBytes",
            "slotMaxBytes",
        );
        assert_eq!(e.details["max"], json!(16_384));
    }
}

#[test]
fn slot_on_closed_set() {
    for (on, want) in [
        ("project", SlotOn::Project),
        ("timeline", SlotOn::Timeline),
        ("track", SlotOn::Track),
        ("item", SlotOn::Item),
        ("asset", SlotOn::Asset),
    ] {
        let m = run(&set(plugin(), "/contributes/slots/0/on", json!(on))).unwrap();
        assert_eq!(m.contributes.slots.unwrap()[0].on, want, "{on}");
    }
    let schema = serde_json::to_value(schemars::schema_for!(SlotContribution)).unwrap();
    let values = support::ui::enum_values(schema["$defs"]["SlotOn"].clone());
    assert_eq!(values, ["project", "timeline", "track", "item", "asset"]);
    for bad in ["clip", "Item", "", "effect"] {
        let e = one(&set(plugin(), "/contributes/slots/0/on", json!(bad)));
        assert_eq!(e.code, "PLUGIN_MANIFEST_INVALID", "{bad}: {e:?}");
        assert_eq!(e.reason(), Some("schema"), "{bad}: {e:?}");
    }
    // An unknown field is a schema error too.
    let e = one(&set(plugin(), "/contributes/slots/0/extra", json!(1)));
    assert_eq!(e.reason(), Some("schema"), "{e:?}");
}

#[test]
fn slot_names_follow_the_grammar() {
    for ok in ["a", "look", "lookV2", &format!("a{}", "b".repeat(63))] {
        run(&set(plugin(), "/contributes/slots/0/name", json!(ok))).unwrap();
    }
    for bad in [
        "",
        "Look",
        "2look",
        "look-v2",
        "look.v2",
        "look/x",
        "look:x",
        &format!("a{}", "b".repeat(64)),
    ] {
        refused(
            &set(plugin(), "/contributes/slots/0/name", json!(bad)),
            "/contributes/slots/0/name",
            "slotName",
        );
    }
}

#[test]
fn duplicate_slot_refused() {
    let mut second = look();
    second["on"] = json!("asset");
    let e = refused(
        &plugin_with(json!([look(), second])),
        "/contributes/slots/1/name",
        "duplicateSlot",
    );
    assert!(e.message.contains("look"), "{e:?}");
    // Two distinct names are fine, whatever they are on.
    let mut other = look();
    other["name"] = json!("grade");
    run(&plugin_with(json!([look(), other]))).unwrap();
}

#[test]
fn slot_identity_is_qualified() {
    let m = run(&plugin()).unwrap();
    let slot = &m.contributes.slots.as_ref().unwrap()[0];
    assert_eq!(slot.qualified(&m.id), "@acme/glue:look");
    // The identity is the one UI bindings and the model name a slot by.
    let other = SlotContribution {
        name: "grade".into(),
        ..slot.clone()
    };
    assert_eq!(other.qualified(&m.id), "@acme/glue:grade");
    assert_eq!(
        m.contributes.slot_ids(&m.id),
        ["@acme/glue:look".to_string()]
    );
}

#[test]
fn slots_unsupported_until_served() {
    // (Regression) the host as it ships has no `kind:slots`: the kind is refused by presence,
    // and the typed kind keeps its feature id.
    let errs = check(&plugin()).unwrap_err();
    let hit: Vec<&Invalid> = errs
        .iter()
        .filter(|e| e.code == "PLUGIN_CONTRIBUTION_UNSUPPORTED")
        .collect();
    assert_eq!(hit.len(), 1, "{errs:#?}");
    assert_eq!(hit[0].details["kind"], json!("slots"));
    assert_eq!(hit[0].details["feature"], json!(KIND));
    // The typed kind is reserved until the batch that serves it.
    assert!(
        PENDING_FEATURES
            .iter()
            .any(|(f, _)| f.id().to_string() == KIND)
    );
    assert!(!host_features().contains(&FeatureId::parse(KIND).unwrap()));
}

#[test]
fn generated_schema_carries_the_name_and_cap_rules() {
    // The JSON Schema agrees with validation: a schema-validated manifest does not accept a
    // name or a cap that `validate` refuses.
    let schema = serde_json::to_value(schemars::schema_for!(SlotContribution)).unwrap();
    let props = &schema["properties"];
    assert_eq!(props["name"]["pattern"], json!("^[a-z][A-Za-z0-9]{0,63}$"));
    assert_eq!(props["maxBytes"]["minimum"], json!(1));
    assert_eq!(props["maxBytes"]["maximum"], json!(MAX_SLOT_BYTES));
}
