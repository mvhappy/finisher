//! `canonicalSha256` (plugins-first-class spec §4.1; 8J plan Decision 7): the content hash of
//! an agent definition, RFC 8785 then SHA-256, from `fin_plugin_api::canonical_sha256`, so
//! `finisherd` never serialises the canonical form itself.

use napi::bindgen_prelude::*;
use napi_derive::napi;

use crate::reject;

/// The SHA-256 (64 lower-case hex digits) of the JSON text's RFC 8785 canonical form;
/// `INVALID_REQUEST {reason}` when it is not JSON or names an object member twice.
#[napi(catch_unwind)]
pub fn canonical_sha256(json: String) -> Result<String> {
    fin_plugin_api::canonical_sha256(&json).map_err(|e| {
        let reason = match e {
            fin_plugin_api::CanonicalError::NotJson(_) => "notJson",
            fin_plugin_api::CanonicalError::DuplicateKey(_) => "duplicateKey",
        };
        reject(
            fin_core::CoreError::new("INVALID_REQUEST", format!("no canonical JSON: {e}"))
                .with_details(serde_json::json!({ "reason": reason })),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_sha256_binding_matches_rust() {
        let json = r#"{"b": [1.0, "x"], "a": true}"#.to_string();
        assert_eq!(
            canonical_sha256(json.clone()).unwrap(),
            fin_plugin_api::canonical_sha256(&json).unwrap()
        );
        assert!(canonical_sha256("{".into()).is_err());
    }
}
