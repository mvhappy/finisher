use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::{Args, CliError};

/// `validate <dir> [--plugins <server-data>/plugins] [--features <id>…]`: `--features` validates as
/// a host that also announces those feature ids (8H's shader kinds before a host draws them). A
/// shader problem names its file, line and column as `naga` reports them
/// (`shaders/glow.wgsl:3:12: …`, details `file`, `line`, `column`). Refusals (U7's `UI_AGENT_PARITY` and the
/// accessibility lint's `UI_LABEL_MISSING` among them) fail with every problem; a valid pack
/// prints the install lints' warnings beside `ok` when there are any (`overlayUnlabelled`,
/// fc §5.16; `lowContrast`, fc §5.6; `uiOnlySole`, fc §5.15).
pub fn run(raw: &[String]) -> Result<Value, CliError> {
    let a = Args::parse(raw, &["--plugins"], &["--features"])?;
    let dir = &a.positionals(
        1,
        "validate <dir> [--plugins <server-data>/plugins] [--features <id>…]",
    )?[0];
    let extra = a
        .all("--features")
        .unwrap_or_default()
        .iter()
        .map(|f| {
            fin_plugin_api::FeatureId::parse(f)
                .map_err(|e| CliError::usage(format!("--features {f}: {e}")))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let plugins = a
        .opt("--plugins")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("FIN_SERVER_DATA").map(|d| PathBuf::from(d).join("plugins")));
    let (m, _) = super::load_valid_with(Path::new(dir), plugins.as_deref(), &extra)?;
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
