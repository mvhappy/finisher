//! No absolute host path reaches a plugin (owner decision 2026-11-23, #439 leak 2, arch D46):
//! what a plugin reads of the model and what its transactions may write as an asset's path.
//!
//! - [`redact_for_plugin`]: the project a plugin reads (`project.snapshot`, `project.view`),
//!   with every host-absolute `Asset.path` replaced by its file name; a relative path (media
//!   inside the project) is kept. Media is reached by asset id, never by path. `Asset.path` is
//!   the only path the model holds (a schema walk in `tests/plugin_paths.rs` keeps it so).
//! - [`check_plugin_ops`]: a plugin transaction's prepass before fin-core applies it.
//!   `asset.add` takes a project-relative path only; `asset.update` (whose `path` is
//!   required) whose path is the redacted form of the asset's current absolute path means
//!   "unchanged", and the real path is put back, so the journal, diff and inverse hold it;
//!   any other path follows `asset.add`'s rule. A refusal is `PLUGIN_TX_INVALID {reason:
//!   absolutePath, op}` and never echoes the path.
//!
//! [`host_absolute`] is the one rule for what is redacted and refused.

use std::borrow::Cow;
use std::collections::HashSet;

use serde_json::json;

use crate::error::CoreError;
use crate::model::Project;
use crate::ops::Op;

/// Whether `path` names a place outside the project on any host's rules, whichever OS this
/// host runs: a leading `/` or `\` (POSIX roots, UNC `\\srv\share`, `//srv`), a drive letter
/// (`C:\x`, `C:/x`, drive-relative `C:x`), or a URL (`file:`, any `scheme://`).
///
/// A relative path with `..` segments that climbs out of the project is kept for now: an open
/// owner question on #439. Tightening it changes only this function.
pub fn host_absolute(path: &str) -> bool {
    let b = path.as_bytes();
    let rooted = matches!(b.first(), Some(b'/' | b'\\'));
    let drive = b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':';
    rooted || drive || url(path)
}

/// `file:…`, or `scheme://…` (RFC 3986 scheme: a letter, then letters, digits, `+`, `-`, `.`).
fn url(path: &str) -> bool {
    let Some((scheme, rest)) = path.split_once(':') else {
        return false;
    };
    let mut chars = scheme.chars();
    let is_scheme = chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    is_scheme && (scheme.eq_ignore_ascii_case("file") || rest.starts_with("//"))
}

/// What a plugin reads for `path`: its file name (the last non-empty segment after `/` or `\`,
/// past a drive's or URL scheme's `:`) when it is [`host_absolute`], else `path`.
pub fn redacted_path(path: &str) -> Cow<'_, str> {
    if !host_absolute(path) {
        return Cow::Borrowed(path);
    }
    let name = path
        .split(['/', '\\'])
        .rev()
        .find(|s| !s.is_empty())
        .unwrap_or("");
    // `C:d.png`, `file:e.mov`: no separator before the name, only the prefix's colon.
    let name = if host_absolute(name) {
        name.rsplit(':').next().unwrap_or("")
    } else {
        name
    };
    Cow::Owned(name.to_owned())
}

/// `project` as a plugin reads it: each host-absolute `Asset.path` is its file name.
pub fn redact_for_plugin(project: &Project) -> Project {
    let mut seen = project.clone();
    for asset in seen.assets.values_mut() {
        if let Cow::Owned(name) = redacted_path(&asset.path) {
            asset.path = name;
        }
    }
    seen
}

/// Checks (and for an unchanged `asset.update`, restores) the paths of a plugin's `ops` against
/// `project`, the snapshot the plugin read, before they are applied.
///
/// No op nests other ops today; the `Op` schema walk in `tests/plugin_paths.rs` fails when an
/// op gains a file path this prepass does not check.
///
/// Only an asset's first `asset.update` in the tx reads the snapshot: after it, the asset's
/// path is what the tx wrote, so a later update naming the old file name is a relative path.
/// `./<name>` names the project's own file, never the asset's real path.
pub fn check_plugin_ops(project: &Project, ops: &mut [Op]) -> Result<(), CoreError> {
    let mut updated = HashSet::new();
    for (i, op) in ops.iter_mut().enumerate() {
        match op {
            Op::AssetAdd(a) if host_absolute(&a.path) => return Err(absolute(i, "asset.add")),
            Op::AssetUpdate(u) => {
                // The name the plugin read for the asset's absolute path: unchanged.
                let first = updated.insert(u.id.clone());
                let real = project
                    .assets
                    .get(&u.id)
                    .filter(|_| first)
                    .map(|a| &a.path)
                    .filter(|p| host_absolute(p) && redacted_path(p) == u.path.as_str());
                if let Some(real) = real {
                    u.path = real.clone();
                } else if host_absolute(&u.path) {
                    return Err(absolute(i, "asset.update"));
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// `PLUGIN_TX_INVALID {reason: absolutePath, op}` for op `index` (`name`), without the path.
fn absolute(index: usize, name: &str) -> CoreError {
    CoreError::new(
        "PLUGIN_TX_INVALID",
        format!("op {index} ({name}) names an absolute host path; a plugin names media by a path relative to the project"),
    )
    .with_details(json!({ "reason": "absolutePath", "op": index }))
    .with_fix("add media by a project-relative path, or write back the asset's path as the snapshot shows it (`./<name>` names the project's own file)")
}
