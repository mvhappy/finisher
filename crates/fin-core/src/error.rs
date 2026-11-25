//! The one error shape used everywhere: `{ code, message, details, fix? }` (spec §19).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The typed details of one error code (arch D51, #323): `CODE` is the code they belong to. The
/// error catalogue (`fin-errors`) names the type in that code's row; a type built from kernel
/// types lives in `fin-core` beside its raise site, every other in `fin-errors`.
pub trait Details: Serialize {
    const CODE: &'static str;
}

/// A structured, machine-readable error. `code` is a stable `SCREAMING_SNAKE` string.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, thiserror::Error)]
#[serde(rename_all = "camelCase")]
#[error("{code}: {message}")]
pub struct CoreError {
    pub code: String,
    pub message: String,
    /// An object (arch §19; the output conventions type it so, #571).
    #[schemars(with = "serde_json::Map<String, Value>")]
    pub details: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl CoreError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        CoreError {
            code: code.to_string(),
            message: message.into(),
            details: json!({}),
            fix: None,
        }
    }

    /// An error of `D::CODE` with `details` as its details.
    pub fn typed<D: Details>(message: impl Into<String>, details: &D) -> Self {
        // A derived `Serialize` of a details type only fails for a map with non-string keys,
        // which no details type has (the catalogue's `check` would refuse it in tests).
        let details = serde_json::to_value(details).unwrap_or_else(|_| json!({}));
        CoreError::new(D::CODE, message).with_details(details)
    }

    pub fn with_details(mut self, details: Value) -> Self {
        self.details = details;
        self
    }

    /// Sets one field of `details` (an object; any other value is replaced by one), so a crate
    /// that does not link `serde_json` can still name its details (`{stage}`, `{reason}` …).
    pub fn with_detail(mut self, key: &str, value: impl Into<Value>) -> Self {
        if !self.details.is_object() {
            self.details = json!({});
        }
        if let Value::Object(map) = &mut self.details {
            map.insert(key.to_string(), value.into());
        }
        self
    }

    pub fn with_fix(mut self, fix: impl Into<String>) -> Self {
        self.fix = Some(fix.into());
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn with_detail_sets_fields_of_an_object() {
        let e = CoreError::new("ANALYSIS_FAILED", "m")
            .with_detail("stage", "align")
            .with_detail("frames", 3);
        assert_eq!(e.details, json!({"stage": "align", "frames": 3}));
        let e = CoreError::new("X", "m")
            .with_details(json!([1]))
            .with_detail("stage", "boundary");
        assert_eq!(e.details, json!({"stage": "boundary"}));
    }

    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Stale {
        seen_rev: u64,
    }

    impl Details for Stale {
        const CODE: &'static str = "BASE_REV_AHEAD";
    }

    #[test]
    fn typed_takes_the_code_and_details_of_its_type() {
        let e = CoreError::typed("stale", &Stale { seen_rev: 7 });
        assert_eq!(e.code, "BASE_REV_AHEAD");
        assert_eq!(e.details, json!({"seenRev": 7}));
        assert_eq!(e.fix, None);
    }
}
