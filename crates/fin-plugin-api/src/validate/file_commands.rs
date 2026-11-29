//! File commands (fc §3.11; plan 8L Decisions 1–2), checked only where the host consumes the
//! kind (`content::check`). Every problem is `PLUGIN_MANIFEST_INVALID {path, reason, …}`:
//! - names: the command grammar (`commandName`), once among file commands
//!   (`duplicateFileCommand`), and not a name or alias, live or retired, of the plugin's
//!   `commands`, whose namespace file commands share (`nameTaken {name, owner}`, Decision 1);
//! - directions: `import` and `publish` list a non-empty `accepts` (`acceptsRequired`) and no
//!   `produces` (`producesRefused`); `export` the reverse (`producesRequired`, `acceptsRefused`);
//! - media types: at most [`MAX_MEDIA_TYPES`] a list (`tooManyMediaTypes {count, max}`), each from
//!   the host's table (`mediaType {mediaType}`), each once (`duplicateMediaType {mediaType}`);
//! - `timeoutS` 1 to [`MAX_FILE_COMMAND_TIMEOUT_S`] (`fileCommandTimeout`); `args` in the subset
//!   (`argsSchema {at, problem}`, as a command's);
//! - permissions (`permissionMissing {needs}` at the direction, one per missing permission):
//!   `import` needs `project:read` and `project:write` (it reads the snapshot held for it,
//!   Decision 5), `export` `project:read` (which `project:write` does not imply: the snapshot is
//!   read with `project.snapshot`, a `project:read` method), `publish` `net`.

use std::collections::{BTreeMap, BTreeSet};

use super::Invalid;
use crate::content_ref::is_content_name;
use crate::manifest::{
    FileCommandContribution, FileDirection, MAX_FILE_COMMAND_TIMEOUT_S, MAX_MEDIA_TYPES, Manifest,
};
use crate::media_types::is_media_type;

pub(super) fn check(m: &Manifest, out: &mut Vec<Invalid>) {
    let taken = command_names(m);
    let held: BTreeSet<&str> = m.permissions.iter().map(|p| p.key()).collect();
    let mut names = BTreeSet::new();
    for (i, f) in m.contributes.file_commands.iter().flatten().enumerate() {
        let base = format!("/contributes/fileCommands/{i}");
        name(f, &base, &taken, &mut names, out);
        direction(f, &base, out);
        for (key, list) in [("accepts", &f.accepts), ("produces", &f.produces)] {
            if let Some(list) = list {
                media_types(list, &format!("{base}/{key}"), out);
            }
        }
        if let Some(t) = f.timeout_s
            && !(1..=MAX_FILE_COMMAND_TIMEOUT_S).contains(&t)
        {
            out.push(Invalid::manifest(
                &format!("{base}/timeoutS"),
                "fileCommandTimeout",
                format!("a file command's timeout is 1 to {MAX_FILE_COMMAND_TIMEOUT_S} s, not {t}"),
            ));
        }
        if let Err(e) = f.args.check() {
            out.push(
                Invalid::manifest(
                    &format!("{base}/args"),
                    "argsSchema",
                    format!(
                        "file command {}: arguments schema at {:?}: {}",
                        f.name, e.at, e.message
                    ),
                )
                .with("at", e.at)
                .with("problem", e.problem),
            );
        }
        // Import commits a transaction and reads the snapshot held for it (Decision 5,
        // `project.snapshot` needs `project:read`, `plugins/host/rights.ts`); export reads it;
        // publish sends. `project:write` does not imply `project:read`.
        let needs: &[&str] = match f.direction {
            FileDirection::Import => &["project:read", "project:write"],
            FileDirection::Export => &["project:read"],
            FileDirection::Publish => &["net"],
        };
        for &needs in needs.iter().filter(|n| !held.contains(**n)) {
            out.push(
                Invalid::manifest(
                    &format!("{base}/direction"),
                    "permissionMissing",
                    format!(
                        "file command {} ({:?}) needs the permission {needs}",
                        f.name, f.direction
                    ),
                )
                .with("needs", needs),
            );
        }
    }
}

/// Every name and alias (live or retired) of the plugin's `commands`, with its pointer.
fn command_names(m: &Manifest) -> BTreeMap<&str, String> {
    let mut owners = BTreeMap::new();
    for (i, c) in m.contributes.commands.iter().enumerate() {
        let base = format!("/contributes/commands/{i}");
        owners
            .entry(c.name.as_str())
            .or_insert_with(|| format!("{base}/name"));
        for (j, a) in c.aliases.iter().enumerate() {
            owners
                .entry(a.name.as_str())
                .or_insert_with(|| format!("{base}/aliases/{j}/name"));
        }
    }
    owners
}

fn name<'a>(
    f: &'a FileCommandContribution,
    base: &str,
    taken: &BTreeMap<&str, String>,
    names: &mut BTreeSet<&'a str>,
    out: &mut Vec<Invalid>,
) {
    let path = format!("{base}/name");
    if !is_content_name(&f.name) {
        out.push(Invalid::manifest(
            &path,
            "commandName",
            format!(
                "{:?} is not a command name [a-z0-9][a-z0-9-]{{0,63}}",
                f.name
            ),
        ));
        return;
    }
    if !names.insert(f.name.as_str()) {
        out.push(Invalid::manifest(
            &path,
            "duplicateFileCommand",
            format!("file command {} is listed twice", f.name),
        ));
    }
    if let Some(owner) = taken.get(f.name.as_str()) {
        out.push(
            Invalid::manifest(
                &path,
                "nameTaken",
                format!(
                    "file command {} has the name of a command at {owner}",
                    f.name
                ),
            )
            .with("name", f.name.clone())
            .with("owner", owner.clone()),
        );
    }
}

fn direction(f: &FileCommandContribution, base: &str, out: &mut Vec<Invalid>) {
    let (need, refuse) = match f.direction {
        FileDirection::Import | FileDirection::Publish => {
            (("accepts", &f.accepts), ("produces", &f.produces))
        }
        FileDirection::Export => (("produces", &f.produces), ("accepts", &f.accepts)),
    };
    if need.1.as_ref().is_none_or(Vec::is_empty) {
        out.push(Invalid::manifest(
            &format!("{base}/{}", need.0),
            &format!("{}Required", need.0),
            format!(
                "file command {} ({:?}) lists at least one media type in {}",
                f.name, f.direction, need.0
            ),
        ));
    }
    if refuse.1.is_some() {
        out.push(Invalid::manifest(
            &format!("{base}/{}", refuse.0),
            &format!("{}Refused", refuse.0),
            format!(
                "file command {} ({:?}) has no {}",
                f.name, f.direction, refuse.0
            ),
        ));
    }
}

fn media_types(list: &[String], path: &str, out: &mut Vec<Invalid>) {
    if list.len() > MAX_MEDIA_TYPES {
        out.push(
            Invalid::manifest(
                path,
                "tooManyMediaTypes",
                format!(
                    "{} media types; a list has at most {MAX_MEDIA_TYPES}",
                    list.len()
                ),
            )
            .with("count", list.len())
            .with("max", MAX_MEDIA_TYPES),
        );
    }
    let mut seen = BTreeSet::new();
    for (j, t) in list.iter().enumerate() {
        let at = format!("{path}/{j}");
        if !is_media_type(t) {
            out.push(
                Invalid::manifest(&at, "mediaType", format!("{t:?} is not a host media type"))
                    .with("mediaType", t.clone()),
            );
        } else if !seen.insert(t.as_str()) {
            out.push(
                Invalid::manifest(&at, "duplicateMediaType", format!("{t} is listed twice"))
                    .with("mediaType", t.clone()),
            );
        }
    }
}
