//! The one error shape used everywhere: `{ code, message, details, fix? }` (spec §19).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// A structured, machine-readable error. `code` is a stable `SCREAMING_SNAKE` string.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, thiserror::Error)]
#[serde(rename_all = "camelCase")]
#[error("{code}: {message}")]
pub struct CoreError {
    pub code: String,
    pub message: String,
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
}
