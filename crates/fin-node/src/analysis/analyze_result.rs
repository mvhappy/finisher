//! The host's decode of an `analyze` job's answer (8C Task 15, Decision 14; napi-free, so
//! `tests/analyze_result.rs` includes it by path): `fin_plugin_api::protocol::AnalyzeResult`
//! (`deny_unknown_fields`), then its own `check()` (plain names, well-formed hashes). Which kinds
//! and how many artifacts the analyzer may write is finisherd's check (`jobs/kinds/analyze.ts`,
//! from the manifest). Any failure is `PLUGIN_OUTPUT_INVALID {reason: schema, rule}`; neither its
//! message nor its details repeat the plugin's text (a name may hold anything).

use fin_core::CoreError;
use fin_plugin_api::protocol::AnalyzeResult;
use serde_json::json;

fn invalid(rule: &str, message: &str) -> CoreError {
    CoreError::new("PLUGIN_OUTPUT_INVALID", message.to_string())
        .with_details(json!({ "reason": "schema", "rule": rule }))
        .with_fix(
            "the analyzer answered a result the host refuses; re-run it, and report it if it repeats",
        )
}

/// `result_json` as an [`AnalyzeResult`] whose every artifact passed `check()`.
pub fn check_analyze_result(result_json: &str) -> Result<AnalyzeResult, CoreError> {
    let r: AnalyzeResult = serde_json::from_str(result_json)
        .map_err(|_| invalid("decode", "the analyzer's result is not an AnalyzeResult"))?;
    r.check().map_err(|_| {
        invalid(
            "output",
            "an artifact of the analyzer's result has a name that is not a plain output name, or a malformed contentBlake3",
        )
    })?;
    Ok(r)
}
