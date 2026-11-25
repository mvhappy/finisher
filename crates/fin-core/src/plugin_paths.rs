//! No absolute host path reaches a plugin (owner decision 2026-11-23, #439 leak 2, arch D46):
//! what a plugin reads of the model and what its transactions may write as an asset's path.
//!
//! - [`redact_for_plugin`]: the project a plugin reads (`project.snapshot`, `project.view`),
//!   with every asset location path outside the project (since schema 9, arch D40, only a
//!   `legacy` root's can be: every other root's path is relative by grammar, and a library or
//!   linked folder is named by id) and caption `source.artifact` and `mask.matte` (free strings
//!   in older projects) replaced by its file name; a path inside the project is kept. Media is
//!   reached by asset id, never by path. They are the only paths the model holds (a schema walk
//!   in `tests/plugin_paths.rs` keeps it so).
//! - [`check_plugin_ops`]: a plugin transaction's prepass before fin-core applies it.
//!   `asset.add` takes a location inside the project only (the `project` root, or a `legacy`
//!   path inside it); `asset.update` (whose `location` is required) naming the asset's current
//!   location (not a `legacy` one) is "unchanged", and one naming the redacted form of its
//!   current `legacy` path outside the project is too: the real path is put back, so the
//!   journal, diff and inverse hold it; any other location follows `asset.add`'s rule. A
//!   refusal is `PLUGIN_TX_INVALID {reason: absolutePath, op}` and never echoes the path.
//!
//! - [`redact_value`]: a plugin-bound hook payload (#511), every string value by the same rule;
//!   [`redact_value_in`] then also a path inside longer text ([`redact_text`], #545, best effort).
//!
//! [`outside_project`] (absolute on any host's rules, or escaping the project through `..`) is
//! the one rule for what is redacted and refused.

use std::borrow::Cow;
use std::collections::HashSet;

use serde_json::json;

use crate::error::CoreError;
use crate::model::{AssetLocation, AssetRoot, ItemBody, Project};
use crate::ops::Op;

mod model_text;
mod restore;
mod text;
pub use text::{FOLDER, Roots, redact_text};

/// Whether a plugin may not see or name `path` (owner decisions 2026-11-23, #439): it is
/// [`host_absolute`], or a relative path that [`escapes`] the project through `..`. The one rule
/// for what is redacted and refused.
pub fn outside_project(path: &str) -> bool {
    host_absolute(path) || escapes(path)
}

/// Whether `path` names a place outside the project on any host's rules, whichever OS this
/// host runs: a leading `/` or `\` (POSIX roots, UNC `\\srv\share`, `//srv`), a drive letter
/// (`C:\x`, `C:/x`, drive-relative `C:x`), or a URL (`file:`, any `scheme://`).
fn host_absolute(path: &str) -> bool {
    let b = path.as_bytes();
    let rooted = matches!(b.first(), Some(b'/' | b'\\'));
    let drive = b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':';
    rooted || drive || url(path)
}

/// Whether a relative `path` climbs out of the project: reading its segments (split on `/` and
/// `\`, empty and `.` skipped) left to right, a `..` takes the depth below zero (`../a`,
/// `a/../../b`, `..`); `a/../b` stays inside. Lexical: nothing is decoded, no link resolved.
fn escapes(path: &str) -> bool {
    let mut depth = 0i64;
    for seg in path.split(['/', '\\']) {
        match seg {
            "" | "." => {}
            ".." => {
                depth -= 1;
                if depth < 0 {
                    return true;
                }
            }
            _ => depth += 1,
        }
    }
    false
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

/// What a plugin reads for `path`: its file name when it is [`outside_project`], else `path`.
/// The name is the last segment (split on `/` and `\`; of a URL, of its path only: no
/// authority, query or fragment) that, past a drive's or scheme's `:`, is not empty, `.` or
/// `..`; none reads as empty. What a plugin reads is never outside the project itself.
pub fn redacted_path(path: &str) -> Cow<'_, str> {
    if !outside_project(path) {
        return Cow::Borrowed(path);
    }
    Cow::Owned(file_name(path).to_owned())
}

/// The name rule of [`redacted_path`], whether or not `path` is outside the project.
fn file_name(path: &str) -> &str {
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
    path.split(['/', '\\'])
        .rev()
        // `C:d.png`, `file:e.mov`: no separator before the name, only the prefix's colon.
        .map(|s| {
            if host_absolute(s) {
                s.rsplit(':').next().unwrap_or("")
            } else {
                s
            }
        })
        .find(|s| !matches!(*s, "" | "." | ".."))
        .unwrap_or("")
}

/// `project` as a plugin reads it: each asset location path outside the project (a `legacy`
/// root's, arch D40), caption `source.artifact`
/// (an `ar:` ref since 8C, a free string before it) and `mask.matte` (an asset id since schema
/// 7, a free string before it) is its file name; then each text position (names, labels,
/// caption words, text params: `model_text`) has the paths inside it as their file names
/// ([`redact_text`] with no known root: the shape scan only, #545). [`redact_for_plugin_in`]
/// with the host's folders is what a plugin reads.
pub fn redact_for_plugin(project: &Project) -> Project {
    redact_for_plugin_in(project, &Roots::default())
}

/// [`redact_for_plugin`] with `roots` (the host's folders) known in its text positions (#545 Q1,
/// owner decision 2026-11-24): exact in every spelling, a bare one reading [`FOLDER`].
pub fn redact_for_plugin_in(project: &Project, roots: &Roots) -> Project {
    let mut seen = project.clone();
    model_text::redact_model_text(&mut seen, roots);
    for asset in seen.assets.values_mut() {
        if asset.location.root == AssetRoot::Legacy {
            redact(&mut asset.location.path);
        }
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

/// A plugin-bound hook payload as the plugin reads it (owner decision 2026-11-23, #511): every
/// string value, at any depth and whatever its key, that is [`outside_project`] becomes its
/// [`redacted_path`]; object keys, numbers, booleans and null are unchanged. A field name does
/// not tell a path, so a string that is no path but reads as one (a web URL, a text starting
/// with `/`) is shortened too.
pub fn redact_value(v: &mut serde_json::Value) {
    redact_value_in(v, &Roots::default());
}

/// [`redact_value`], then each string's paths inside longer text ([`redact_text`] under `roots`,
/// #545): best effort, known roots exact, the shape scan conservative. An array of caption words
/// (objects with `text`, `start` and `end`) is read on its joined text first, as the model's. A
/// string naming one of `roots` itself ([`Roots::is_root`]: nothing below it names a file) reads
/// [`FOLDER`], never its last folder's name (owner decision 2026-11-24, #545 Q2).
pub fn redact_value_in(v: &mut serde_json::Value, roots: &Roots) {
    use serde_json::Value;
    match v {
        Value::String(s) if roots.is_root(s) => FOLDER.clone_into(s),
        // A bare root before sentence punctuation (`/Users/x.`), as the in-text rule reads it.
        Value::String(s) if bare_before_punctuation(s, roots) => {
            let tail = s.len() - s.trim_end_matches(['.', ':', '!', '?']).len();
            *s = format!("{FOLDER}{}", &s[s.len() - tail..]);
        }
        Value::String(s) => {
            redact(s);
            if let Cow::Owned(t) = redact_text(s, roots) {
                *s = t;
            }
        }
        Value::Array(items) => {
            // Caption words (`{text, start, end}`, as an `item.insert` sends them): on their
            // joined text first, as the model's (`model_text`), so a root whose space the words
            // split is still found.
            if let Some(texts) = word_texts(items) {
                let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
                let seen = model_text::redact_words(&texts, roots);
                for (item, t) in items.iter_mut().zip(seen) {
                    item["text"] = Value::String(t);
                }
            }
            items.iter_mut().for_each(|i| redact_value_in(i, roots));
        }
        Value::Object(fields) => fields.values_mut().for_each(|f| redact_value_in(f, roots)),
        _ => {}
    }
}

/// Whether `s` is a known root followed only by trailing sentence punctuation (`.:!?`), which
/// the in-text rule keeps outside a run.
fn bare_before_punctuation(s: &str, roots: &Roots) -> bool {
    let head = s.trim_end_matches(['.', ':', '!', '?']);
    head.len() < s.len() && !head.is_empty() && roots.is_root(head)
}

/// The texts of `items` when it reads as caption words: two or more objects, each with a string
/// `text` beside `start` and `end`.
fn word_texts(items: &[serde_json::Value]) -> Option<Vec<String>> {
    if items.len() < 2 {
        return None;
    }
    items
        .iter()
        .map(|i| {
            let o = i.as_object()?;
            let timed = o.contains_key("start") && o.contains_key("end");
            o.get("text")?.as_str().filter(|_| timed).map(str::to_owned)
        })
        .collect()
}

fn redact(path: &mut String) {
    if let Cow::Owned(name) = redacted_path(path) {
        *path = name;
    }
}

/// Checks (and for an unchanged `asset.update`, restores) the paths of a plugin's `ops` against
/// `project`, the snapshot the plugin read, before they are applied; restores the text a plugin
/// writes back unchanged (#545, below).
///
/// No op nests other ops today; the `Op` schema walk in `tests/plugin_paths.rs` fails when an
/// op gains a file path this prepass does not check.
///
/// An `asset.update` reads the snapshot until the tx changes that asset's location: after it,
/// the location is what the tx wrote, so a later update naming the old file name is a new
/// location. A `project` location of the name names the project's own file, never the asset's
/// real path.
///
/// The text positions are restored against [`redact_for_plugin`] of `project` (no known root);
/// a host that pinned what the plugin read passes it to [`check_plugin_ops_seen`].
pub fn check_plugin_ops(project: &Project, ops: &mut [Op]) -> Result<(), CoreError> {
    check_plugin_ops_seen(project, &redact_for_plugin(project), ops)
}

/// [`check_plugin_ops`], with `seen` the project as the plugin read it (the pinned redacted
/// form of `project`): where an op writes back exactly the redacted text the plugin read at a
/// text position, the real text is put back (#545 Q1, `restore`).
pub fn check_plugin_ops_seen(
    project: &Project,
    seen: &Project,
    ops: &mut [Op],
) -> Result<(), CoreError> {
    let mut texts = restore::Restore::new(project, seen);
    // Assets whose location this tx changed: their snapshot name no longer stands for it.
    let mut moved = HashSet::new();
    for (i, op) in ops.iter_mut().enumerate() {
        texts.op(op);
        match op {
            Op::AssetAdd(a) if outside_location(&a.location) => {
                return Err(absolute(i, "asset.add"));
            }
            Op::AssetUpdate(u) => {
                let before = project
                    .assets
                    .get(&u.id)
                    .map(|a| &a.location)
                    .filter(|_| !moved.contains(&u.id));
                // The location the plugin read for the asset: unchanged, its real path put back
                // when it read a `legacy` path outside the project as its file name.
                // A `legacy` path outside the project is never read as it is, so only its name
                // stands for it: the real path written back is refused as any other.
                let real = before.filter(|l| {
                    (**l == u.location && l.root != AssetRoot::Legacy)
                        || (l.root == AssetRoot::Legacy
                            && u.location.root == AssetRoot::Legacy
                            && outside_project(&l.path)
                            && redacted_path(&l.path) == u.location.path.as_str())
                });
                if let Some(real) = real {
                    u.location = real.clone();
                } else if outside_location(&u.location) {
                    return Err(absolute(i, "asset.update"));
                }
                if project.assets.get(&u.id).map(|a| &a.location) != Some(&u.location) {
                    moved.insert(u.id.clone());
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Whether a plugin may not name `location` for a file it adds: anything outside the project, a
/// library's or a linked folder's file (named by id, it is still outside the project) or a
/// `legacy` path [`outside_project`].
fn outside_location(location: &AssetLocation) -> bool {
    match &location.root {
        AssetRoot::Project => false,
        AssetRoot::Legacy => outside_project(&location.path),
        AssetRoot::Library { .. } | AssetRoot::Folder { .. } => true,
    }
}

/// `PLUGIN_TX_INVALID {reason: absolutePath, op}` for op `index` (`name`), without the path.
fn absolute(index: usize, name: &str) -> CoreError {
    CoreError::new(
        "PLUGIN_TX_INVALID",
        format!("op {index} ({name}) names a file outside the project; a plugin names media by a location inside the project"),
    )
    .with_details(json!({ "reason": "absolutePath", "op": index }))
    .with_fix("add media by a location below the project's own folder (the `project` root), or write back the asset's location as the snapshot shows it (a `project` location of that name is the project's own file)")
}
