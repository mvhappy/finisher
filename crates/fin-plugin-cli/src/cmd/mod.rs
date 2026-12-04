pub mod checks;
pub mod new;
pub mod pack;
pub mod registry;
pub mod test;
pub mod validate;

use std::path::Path;

use fin_plugin_api::PackageFiles;
use fin_plugin_api::{FeatureId, Manifest, ValidateCtx, host_api};
use fin_registry::package::{LinkFreeDirFiles, named_link};
use serde_json::json;

use crate::CliError;

/// Validates the plugin folder `dir` as the host would at install, short of what only the
/// server knows (its platform and Node version, the other installed packs unless `plugins_dir` is
/// passed): the manifest and its bytes. Contributed caption styles and font catalogs get the
/// host's own checks ([`checks`]). The folder is read as the server reads a developer's or an
/// installed package (fin-node `validate_read`): through no link below it, so a folder that
/// passes here is not refused by `--plugin-dir` (a named file reached through a link is
/// `fileMissing` saying to build or copy it into the package; a linked manifest is refused).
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
    if std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
        let mut e = CliError::new(
            "PLUGIN_MANIFEST_INVALID",
            format!(
                "{} is a link; a package is read through no link, so copy it into the package",
                fin_plugin_api::MANIFEST_FILE
            ),
        );
        e.details.insert("reason".into(), json!("link"));
        return Err(e);
    }
    // Read as the server reads it (fin-node `manifest_file`): a file spelt exactly, never a FIFO;
    // a case alias that resolves on APFS or NTFS is missing there, so it is here too.
    let Some(bytes) = LinkFreeDirFiles(dir).read(fin_plugin_api::MANIFEST_FILE) else {
        match std::fs::symlink_metadata(&path) {
            Err(e) => return Err(CliError::io("read", &path, e)),
            // Spelt exactly and a file, yet not read (EACCES): the IO error, as the server's.
            Ok(m) if m.is_file() => {
                if let Err(e) = std::fs::read(&path) {
                    return Err(CliError::io("read", &path, e));
                }
            }
            Ok(_) => {}
        }
        let mut e = CliError::new(
            "PLUGIN_MANIFEST_INVALID",
            format!(
                "no file named exactly {} in the folder (another spelling, or not a file)",
                fin_plugin_api::MANIFEST_FILE
            ),
        );
        e.details.insert("reason".into(), json!("missing"));
        return Err(e);
    };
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
    let files = LinkFreeDirFiles(dir);
    let checked = fin_plugin_api::validate(&bytes, &files, &ctx).and_then(|m| {
        match checks::catalog_merge(&m, &files) {
            None => Ok(m),
            Some(problem) => Err(vec![problem]),
        }
    });
    match checked {
        Ok(m) => Ok((m, bytes)),
        Err(problems) => {
            let problems: Vec<_> = problems.into_iter().map(|p| named_link(dir, p)).collect();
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
