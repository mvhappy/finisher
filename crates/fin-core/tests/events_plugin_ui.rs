//! 8K Task 8: the `plugin.ui` v1 diagnostics event (one render of a surface's state document),
//! keyed through `fin-node`'s `recordPlugin` (`plugin_payloads`): the surface hashed with the
//! plugin's id, bundled-only plugin naming, and never the state or the context.

use fin_core::events::payloads::*;
use fin_core::events::*;
use serde_json::json;

fn key(data: &[u8]) -> [u8; 16] {
    let full = blake3::keyed_hash(&[7; 32], data);
    full.as_bytes()[..16].try_into().unwrap()
}

fn hash(s: &str) -> Option<Hashed> {
    Some(Hashed::from_bytes(&key(s.as_bytes())))
}

fn id_ref(s: &str) -> Option<IdRef> {
    Some(IdRef::classify(s).unwrap_or_else(|_| IdRef::from_hashed(hash(s).unwrap())))
}

const ON: PluginKeys = PluginKeys {
    hash: &hash,
    id_ref: &id_ref,
    training: true,
};

fn none(_: &str) -> Option<Hashed> {
    None
}

#[test]
fn plugin_ui_registered_v1() {
    let spec = kind("plugin.ui", 1).expect("plugin.ui v1 registered");
    assert!(!spec.reserved && !spec.training_only);
    assert_eq!(spec.sources, &[Source::Finisherd]);
    let schema = (spec.schema)();
    assert_eq!(
        schema["properties"]["surface"]["$ref"],
        json!("#/$defs/Hashed"),
        "{schema}"
    );
    assert_eq!(
        schema["$defs"]["PluginUiOutcome"]["enum"],
        json!(["ok", "invalid", "timeout", "failed"])
    );
    let sample = AnyPayload::from(PluginUiEvent {
        plugin: PluginRef::of("@acme/looks", hash).unwrap(),
        surface: hash("@acme/looks/takes").unwrap(),
        outcome: PluginUiOutcome::Invalid,
        code: Some(Code::parse("UI_STATE_INVALID").unwrap()),
        micros: 9_000,
    });
    let v = serde_json::to_value(&sample).unwrap();
    assert_eq!(decode_payload(spec, &v).unwrap(), sample);
    assert_eq!(
        validate_payload(spec, &v, &key, &ScrubCtx::default()).unwrap(),
        sample
    );
}

#[test]
fn plugin_ui_row_hashes_surface_and_keeps_no_state() {
    let raw = json!({
        "plugin": { "bundled": "finisher/looks" },
        "surface": "takes",
        "outcome": "ok",
        "micros": 3_000,
        "state": { "rows": [{ "title": "client-secret.mov" }] },
        "context": { "selection.ids": ["c1"] }
    });
    let ps = plugin_payloads("plugin.ui", 1, "@acme/looks", raw.clone(), &ON).unwrap();
    assert_eq!(ps.len(), 1);
    let AnyPayload::PluginUi(e) = &ps[0] else {
        panic!("expected PluginUi");
    };
    assert_eq!(e.plugin, PluginRef::of("@acme/looks", hash).unwrap());
    assert_eq!(e.surface, hash("@acme/looks/takes").unwrap());
    assert_eq!(e.outcome, PluginUiOutcome::Ok);
    let text = serde_json::to_string(&ps[0]).unwrap();
    for leaked in [
        "takes",
        "client-secret",
        "selection",
        "rows",
        "finisher/looks",
    ] {
        assert!(!text.contains(leaked), "{leaked} in {text}");
    }
    // A bundled plugin is named in the clear; its surface is still hashed.
    let b = plugin_payloads("plugin.ui", 1, "@finisher/formats", raw.clone(), &ON).unwrap();
    let AnyPayload::PluginUi(b) = &b[0] else {
        panic!("expected PluginUi");
    };
    assert_eq!(
        serde_json::to_value(&b.plugin).unwrap(),
        json!({ "bundled": "finisher/formats" })
    );
    assert_eq!(b.surface, hash("@finisher/formats/takes").unwrap());
    // The journal off: nothing.
    let off = PluginKeys {
        hash: &none,
        id_ref: &|_| None,
        training: false,
    };
    assert!(
        plugin_payloads("plugin.ui", 1, "@acme/looks", raw, &off)
            .unwrap()
            .is_empty()
    );
    // A surface that is not a string is refused.
    assert!(
        plugin_payloads(
            "plugin.ui",
            1,
            "@acme/looks",
            json!({ "surface": 3, "outcome": "ok", "micros": 1 }),
            &ON
        )
        .is_err()
    );
}
