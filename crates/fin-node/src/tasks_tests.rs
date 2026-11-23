//! `parse_tx`: the native boundary refuses the members only server code sets (arch D44, #309).

use serde_json::json;

use super::parse_tx;

fn tx(extra: serde_json::Value) -> String {
    let mut tx = json!({
        "txId": "t1",
        "author": "fin",
        "branch": "main",
        "baseRev": 0,
        "schemaVersion": fin_core::SCHEMA_VERSION,
        "ops": [],
    });
    tx.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    tx.to_string()
}

#[test]
fn a_client_tx_naming_stack_or_subject_is_refused() {
    assert!(parse_tx(&tx(json!({}))).is_ok());
    for (key, value) in [
        ("stack", json!("agent:editor:s1")),
        ("stack", json!("owner")),
        ("stack", json!(null)),
        ("subject", json!("owner")),
    ] {
        let err = parse_tx(&tx(json!({ key: value }))).unwrap_err();
        let e = crate::error_value(&err);
        assert_eq!(e["code"], "INVALID_OP", "{key}: {e}");
        assert_eq!(e["details"]["path"], key, "{e}");
    }
}
