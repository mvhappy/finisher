pub mod checks;
pub mod new;
pub mod pack;
pub mod registry;
pub mod test;
pub mod validate;

use std::path::Path;

use fin_plugin_api::{FeatureId, Manifest, ValidateCtx, host_api};
use fin_registry::package::DirFiles;
use serde_json::json;

use crate::CliError;

/// Validates the plugin folder `dir` as the host would at install, short of what only the
/// server knows (its platform and Node version, the other installed packs unless `plugins_dir` is
/// passed): the manifest and its bytes. Contributed caption styles and font catalogs get the
/// host's own checks ([`checks`]).
pub fn load_valid(dir: &Path) -> Result<(Manifest, Vec<u8>), CliError> {
    load_valid_with_plugins(dir, None)
}

pub fn load_valid_with_plugins(
    dir: &Path,
    plugins_dir: Option<&Path>,
) -> Result<(Manifest, Vec<u8>), CliError> {
    load_valid_with(dir, plugins_dir, &[])
}

/// [`load_valid_with_plugins`] as a host that also announces `extra` feature ids (`fin-plugin
/// validate --features`): a publisher checks a kind a newer host serves, such as 8H's shader
/// kinds before a host draws them, against the same rules.
pub fn load_valid_with(
    dir: &Path,
    plugins_dir: Option<&Path>,
    extra: &[FeatureId],
) -> Result<(Manifest, Vec<u8>), CliError> {
    let path = dir.join(fin_plugin_api::MANIFEST_FILE);
    let bytes = std::fs::read(&path).map_err(|e| CliError::io("read", &path, e))?;
    let host_checks = match plugins_dir {
        Some(p) => checks::HostChecks::from_plugins_dir(p),
        None => checks::HostChecks::builtin(),
    };
    let mut features = fin_plugin_api::host_features();
    features.extend(extra.iter().cloned());
    let ctx = ValidateCtx {
        host_api: host_api(),
        features,
        platform: None,
        source: fin_plugin_api::provenance::publishable(),
        node: None,
        content_checks: &host_checks,
    };
    let files = DirFiles(dir);
    let checked = fin_plugin_api::validate(&bytes, &files, &ctx).and_then(|m| {
        match checks::catalog_merge(&m, &files) {
            None => Ok(m),
            Some(problem) => Err(vec![problem]),
        }
    });
    match checked {
        Ok(m) => Ok((m, bytes)),
        Err(problems) => {
            let first = problems
                .first()
                .map(|p| p.message.clone())
                .unwrap_or_default();
            // Every code, so a refusal such as U7's is not hidden behind the first problem.
            let mut codes: Vec<&str> = Vec::new();
            for p in &problems {
                if !codes.contains(&p.code.as_str()) {
                    codes.push(&p.code);
                }
            }
            let mut e = CliError::new(
                "PLUGIN_MANIFEST_INVALID",
                format!(
                    "{} problem(s) ({}); first: {first}",
                    problems.len(),
                    codes.join(", ")
                ),
            );
            e.details.insert("problems".into(), json!(problems));
            Err(e)
        }
    }
}
