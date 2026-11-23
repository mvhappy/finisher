//! No absolute host path reaches a plugin (owner decision 2026-11-23, #439 leak 2, arch D46):
//! what a plugin reads of the model and what its transactions may write as an asset's path.
//!
//! - [`redact_for_plugin`]: the project a plugin reads (`project.snapshot`, `project.view`),
//!   with every host-absolute `Asset.path` (and caption `source.artifact` and `mask.matte`, free
//!   strings in older projects) replaced by its file name; a relative path (media inside the project) is kept. Media is
//!   reached by asset id, never by path. They are the only paths the model holds (a schema walk
//!   in `tests/plugin_paths.rs` keeps it so).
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
use crate::model::{ItemBody, Project};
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
    // One letter is a drive (`C://x`), never a scheme.
    let is_scheme = scheme.len() > 1
        && chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    is_scheme && (scheme.eq_ignore_ascii_case("file") || rest.starts_with("//"))
}

/// What a plugin reads for `path`: its file name (the last non-empty segment after `/` or `\`,
/// past a drive's `:`; of a URL, of its path only: no authority, query or fragment, so a URL
/// naming no path reads as empty) when it is [`host_absolute`], else `path`.
pub fn redacted_path(path: &str) -> Cow<'_, str> {
    if !host_absolute(path) {
        return Cow::Borrowed(path);
    }
    // A URL's path only: past its scheme and `//authority`, short of `?query` and `#fragment`.
    let path = match path.split_once(':') {
        Some((_, rest)) if url(path) => {
            let rest = rest.split(['?', '#']).next().unwrap_or("");
            match rest.strip_prefix("//") {
                Some(auth) => auth.find('/').map_or("", |i| &auth[i..]),
                None => rest,
            }
        }
        _ => path,
    };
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

/// `project` as a plugin reads it: each host-absolute `Asset.path`, caption `source.artifact`
/// (an `ar:` ref since 8C, a free string before it) and `mask.matte` (an asset id since schema
/// 7, a free string before it) is its file name.
pub fn redact_for_plugin(project: &Project) -> Project {
    let mut seen = project.clone();
    for asset in seen.assets.values_mut() {
        redact(&mut asset.path);
    }
    let items = seen
        .timelines
        .iter_mut()
        .flat_map(|t| &mut t.tracks)
        .flat_map(|t| &mut t.items);
    for item in items {
        // A matte is an asset id since schema 7; an older free string stays as written.
        if let Some(mask) = &mut item.common.mask {
            redact(&mut mask.matte);
        }
        if let ItemBody::Caption { block } = &mut item.body
            && let Some(source) = &mut block.source
        {
            redact(&mut source.artifact);
        }
    }
    seen
}

fn redact(path: &mut String) {
    if let Cow::Owned(name) = redacted_path(path) {
        *path = name;
    }
}

/// Checks (and for an unchanged `asset.update`, restores) the paths of a plugin's `ops` against
/// `project`, the snapshot the plugin read, before they are applied.
///
/// No op nests other ops today; the `Op` schema walk in `tests/plugin_paths.rs` fails when an
/// op gains a file path this prepass does not check.
///
/// An `asset.update` reads the snapshot until the tx changes that asset's path: after it, the
/// path is what the tx wrote, so a later update naming the old file name is a relative path.
/// `./<name>` names the project's own file, never the asset's real path.
pub fn check_plugin_ops(project: &Project, ops: &mut [Op]) -> Result<(), CoreError> {
    // Assets whose path this tx changed: their snapshot name no longer stands for their path.
    let mut moved = HashSet::new();
    for (i, op) in ops.iter_mut().enumerate() {
        match op {
            Op::AssetAdd(a) if host_absolute(&a.path) => return Err(absolute(i, "asset.add")),
            Op::AssetUpdate(u) => {
                // The name the plugin read for the asset's absolute path: unchanged.
                let before = project.assets.get(&u.id).map(|a| &a.path);
                let real = before
                    .filter(|_| !moved.contains(&u.id))
                    .filter(|p| host_absolute(p) && redacted_path(p) == u.path.as_str());
                if let Some(real) = real {
                    u.path = real.clone();
                } else if host_absolute(&u.path) {
                    return Err(absolute(i, "asset.update"));
                }
                if before != Some(&u.path) {
                    moved.insert(u.id.clone());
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
