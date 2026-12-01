use std::path::Path;

use serde_json::{Value, json};

use crate::{Args, CliError};

/// `validate <dir>`.
pub fn run(raw: &[String]) -> Result<Value, CliError> {
    let a = Args::parse(raw, &[], &[])?;
    let dir = &a.positionals(1, "validate <dir>")?[0];
    let (m, _) = super::load_valid(Path::new(dir))?;
    let warnings: Vec<Value> = fin_plugin_api::validate::ui_only_sole_warnings(&m)
        .into_iter()
        .map(|w| json!({ "code": w.code, "details": w.details }))
        .collect();
    let mut out = json!({
        "ok": true,
        "id": m.id.to_string(),
        "version": m.version.to_string(),
        "kind": m.kind,
    });
    if !warnings.is_empty() {
        out["warnings"] = Value::Array(warnings);
    }
    Ok(out)
}
