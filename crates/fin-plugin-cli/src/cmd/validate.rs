use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::{Args, CliError};

/// `validate <dir> [--plugins <server-data>/plugins]`: refusals (U7's `UI_AGENT_PARITY` and the
/// accessibility lint's `UI_LABEL_MISSING` among them) fail with every problem; a valid pack
/// prints the install lints' warnings beside `ok` when there are any (`overlayUnlabelled`,
/// fc §5.16; `lowContrast`, fc §5.6; `uiOnlySole`, fc §5.15).
pub fn run(raw: &[String]) -> Result<Value, CliError> {
    let a = Args::parse(raw, &["--plugins"], &[])?;
    let dir = &a.positionals(1, "validate <dir> [--plugins <server-data>/plugins]")?[0];
    let plugins = a
        .opt("--plugins")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("FIN_SERVER_DATA").map(|d| PathBuf::from(d).join("plugins")));
    let (m, _) = super::load_valid_with_plugins(Path::new(dir), plugins.as_deref())?;
    let mut warnings: Vec<Value> = fin_plugin_api::validate::ui::labels::warnings(&m)
        .into_iter()
        .map(|w| json!({ "code": w.code, "details": w.details }))
        .collect();
    warnings.extend(
        fin_plugin_api::validate::ui_only_sole_warnings(&m)
            .into_iter()
            .map(|w| json!({ "code": w.code, "details": w.details })),
    );
    warnings.extend(
        fin_plugin_api::validate::ui::contrast::theme_warnings(&m)
            .into_iter()
            .map(|w| {
                json!({
                    "code": w.code,
                    "details": { "theme": w.theme, "roles": w.roles, "pairs": w.pairs },
                })
            }),
    );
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
