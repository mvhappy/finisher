//! The plugin UI host calls (plan 8K Task 9; fc §5.4, §5.9, §5.15): `ui.state.set`, `ui.notify`
//! and `ui.reveal` decode with their types, unknown fields refused (a call names no other plugin,
//! project or branch), a reveal's arguments are ids only, and each is served under its `call:` id.

use fin_plugin_api::features::FeatureId;
use fin_plugin_api::host_features;
use fin_plugin_api::protocol::HostMethod;
use fin_plugin_api::protocol::calls::decode_params;
use serde_json::json;

#[test]
fn ui_host_methods_decode_with_their_types() {
    let set = HostMethod::from_name("ui.state.set").expect("ui.state.set is a host method");
    assert_eq!(
        decode_params(set, &json!({"surface": "takes", "documentJson": "{}"})).unwrap(),
        json!({"surface": "takes", "documentJson": "{}"})
    );
    // Only the calling plugin's own surfaces: a call names no plugin.
    assert!(
        decode_params(
            set,
            &json!({"surface": "takes", "documentJson": "{}", "plugin": "@x/y"})
        )
        .is_err()
    );
    // State travels as text, never an open value.
    assert!(decode_params(set, &json!({"surface": "takes", "state": {}})).is_err());

    let notify = HostMethod::from_name("ui.notify").expect("ui.notify is a host method");
    assert!(decode_params(notify, &json!({"toast": "done"})).is_ok());
    assert!(decode_params(notify, &json!({"toast": "done", "text": "hi"})).is_err());

    let reveal = HostMethod::from_name("ui.reveal").expect("ui.reveal is a host method");
    assert!(
        decode_params(
            reveal,
            &json!({"surface": "takes", "args": {"takes": ["a1_x", "a2_x"]}})
        )
        .is_ok()
    );
    assert!(decode_params(reveal, &json!({"surface": "takes"})).is_ok());
    // Ids only: no text, no recipients, no project or branch of the caller's choosing.
    assert!(
        decode_params(
            reveal,
            &json!({"surface": "takes", "args": {"note": "pick one"}})
        )
        .is_err()
    );
    assert!(decode_params(reveal, &json!({"surface": "takes", "to": ["console"]})).is_err());
    assert!(decode_params(reveal, &json!({"surface": "takes", "branch": "b"})).is_err());
}

#[test]
fn ui_calls_are_served_features() {
    let served = host_features();
    for m in ["ui.state.set", "ui.notify", "ui.reveal"] {
        assert!(
            served.contains(&FeatureId::call(m)),
            "call:{m} is not served"
        );
    }
}
