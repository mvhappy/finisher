//! A pack's own slots and the UI bindings to them (plan 8H Task 11; plan 8K Task 2): a handle or
//! an inspector may bind a slot of its own plugin only when it declares that slot in `slots`,
//! by name; another plugin's slot is never bound for writing.

use crate::support;

use fin_plugin_api::features::FeatureId;
use fin_plugin_api::{Invalid, Manifest};
use serde_json::{Value, json};
use support::set;
use support::ui::{files, host, pack};

const KEYS: &[&str] = &["cmd.noop", "handle.pos"];

fn commands() -> Value {
    json!([{ "name": "noop", "title": "cmd.noop", "args": { "type": "object", "additionalProperties": false } }])
}

fn slot(name: &str) -> Value {
    json!({
        "name": name,
        "on": "item",
        "schema": {
            "type": "object",
            "additionalProperties": false,
            "properties": { "x": { "type": "number" }, "y": { "type": "number" } }
        },
        "maxBytes": 1024
    })
}

/// `@acme/glue` with a point handle on an item kind bound to `x` and `y` slot paths, declaring
/// `slots` (none when `None`), on a host that has `kind:slots`.
fn pack_with(binds: Value, slots: Option<Value>) -> Value {
    let ui = json!({ "handles": [
        { "id": "pos", "on": "preview", "for": "item:clip", "shape": "point", "space": "canvas",
          "binds": binds, "label": "handle.pos" }
    ]});
    let mut v = pack(commands(), ui);
    let mut requires: Vec<Value> = v["requires"].as_array().unwrap().clone();
    if let Some(slots) = slots {
        v = set(v, "/contributes/slots", slots);
        requires.push(json!("kind:slots"));
    }
    set(v, "/requires", Value::Array(requires))
}

fn run(v: &Value) -> Result<Manifest, Vec<Invalid>> {
    let mut ctx = host();
    ctx.features.insert(FeatureId::parse("kind:slots").unwrap());
    support::check_with(v, &files(KEYS), &ctx)
}

fn own(path: &str) -> Value {
    json!({ "x": format!("@acme/glue:{path}/x"), "y": format!("@acme/glue:{path}/y") })
}

#[test]
fn pack_declares_and_binds_own_slot() {
    let m = run(&pack_with(own("look"), Some(json!([slot("look")])))).unwrap();
    assert_eq!(m.contributes.slots.unwrap()[0].name, "look");
    // The whole slot (no pointer) is a binding target too.
    run(&pack_with(
        json!({ "x": "@acme/glue:look", "y": "@acme/glue:look" }),
        Some(json!([slot("look")])),
    ))
    .unwrap();
}

#[test]
fn binding_to_undeclared_own_slot_name_refused() {
    // `slots` exists but does not declare `other`: `slotUndeclared` names the slot.
    let v = pack_with(own("other"), Some(json!([slot("look")])));
    let errs = run(&v).unwrap_err();
    assert_eq!(errs.len(), 2, "{errs:#?}");
    for (e, part) in errs.iter().zip(["x", "y"]) {
        assert_eq!(e.code, "PLUGIN_MANIFEST_INVALID", "{e:?}");
        assert_eq!(e.reason(), Some("slotUndeclared"), "{e:?}");
        assert_eq!(
            e.path(),
            Some(format!("/contributes/ui/handles/0/binds/{part}").as_str())
        );
        assert_eq!(e.details["slot"], json!(format!("@acme/glue:other/{part}")));
    }
    // A name that is only a prefix of a declared one is not it either.
    let errs = run(&pack_with(own("loo"), Some(json!([slot("look")])))).unwrap_err();
    assert!(errs.iter().all(|e| e.reason() == Some("slotUndeclared")));
    // Nor is any slot declared when `slots` is absent.
    let errs = run(&pack_with(own("look"), None)).unwrap_err();
    assert_eq!(errs.len(), 2, "{errs:#?}");
    assert!(errs.iter().all(|e| e.reason() == Some("slotUndeclared")));
}

#[test]
fn foreign_slot_write_refused() {
    // (Regression) another plugin's slot is never a handle's, declared or not.
    let v = pack_with(
        json!({ "x": "@other/pack:look/x", "y": "@acme/glue:look/y" }),
        Some(json!([slot("look")])),
    );
    let errs = run(&v).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:#?}");
    assert_eq!(errs[0].reason(), Some("foreignSlot"), "{:?}", errs[0]);
    assert_eq!(errs[0].details["slot"], json!("@other/pack:look/x"));
}
