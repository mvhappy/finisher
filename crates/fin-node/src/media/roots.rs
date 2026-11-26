//! Where an asset's location leads on this server (arch D40, plan arch-schema9 Task 7 point 4):
//! a record names a root by kind and id and a path below it; `finisherd` builds [`Roots`] from
//! its registries (the project folder, `libraries`, `linked_folders` in `control.db`;
//! `media/roots.ts`) and hands it over with each request that needs files. Where a store is
//! held, the project folder is the store's own ([`Roots::in_store`], #641): the request's
//! `project` counts only for the store-free materialiser (`materialise.rs`), whose caller
//! hands over the project it prepared.
//!
//! [`resolve`] turns `(Roots, AssetLocation)` into the folder and the stored string
//! [`super::locate::locate`] walks from it:
//!
//! - `project`, `library`, `folder`: the location's structural check first (`INVALID_OP`, so a
//!   path the grammar refuses is never walked), then the root's folder and the relative path;
//!   an id this server has no folder for is [`UNMAPPED`] naming the root.
//! - `legacy`: schema 8's `path` string verbatim from the project folder, as schema 8 resolved
//!   it (absolute, or relative with `..` taken lexically).
//!
//! A library file is still read only through its catalogued row (5D Decision 47): this names
//! the folder; it grants nothing.

//! [`find`] is the lookup every consumer of an original or a font file goes through (plan
//! arch-schema9 Task 9 point 1): `project` and `legacy` locations are found as
//! [`super::locate::locate`] finds a stored path (a walk with no link followed; content
//! checked when the walk meets a link or the path is absolute), `library` and `folder` ones
//! are walked from their folder and always checked by content, and an unmapped root is
//! [`super::locate::UNMAPPED`].

use std::collections::BTreeMap;
use std::path::PathBuf;

use fin_core::{AssetLocation, AssetRoot, CoreError};
use serde::Deserialize;
use serde_json::json;

use super::locate::{self, ESCAPES, Located};

/// A root id this server has no folder for: "offline: root not mapped".
pub const UNMAPPED: &str = "ASSET_ROOT_UNMAPPED";

/// The folders this server maps roots to (absolute, canonical as the registries hold them):
/// the JSON `finisherd` hands over, `{project, libraries: {id: dir}, folders: {id: dir}}`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Roots {
    pub project: PathBuf,
    pub libraries: BTreeMap<String, PathBuf>,
    pub folders: BTreeMap<String, PathBuf>,
}

impl Roots {
    /// The project folder alone: what a background read uses before `finisherd` hands over
    /// its registries (`Engine.setRoots`).
    pub fn project_only(project: &std::path::Path) -> Roots {
        Roots {
            project: project.to_path_buf(),
            libraries: BTreeMap::new(),
            folders: BTreeMap::new(),
        }
    }

    /// These roots with `project` (the folder the store opened, `Store::project_dir`) as the
    /// project's (#641): the store's folder is authoritative, so the `project` a request hands
    /// over never redirects a `project` or `legacy` location. Every caller that holds a store
    /// resolves through this.
    pub fn in_store(self, project: &std::path::Path) -> Roots {
        Roots {
            project: project.to_path_buf(),
            ..self
        }
    }
}

/// A location on this server: the folder `locate` walks from and the stored string below it
/// (for `legacy`, schema 8's string, absolute or relative).
#[derive(Debug, PartialEq, Eq)]
pub struct Rooted<'a> {
    pub dir: PathBuf,
    pub stored: &'a str,
}

/// Where `loc` leads under `roots` (module docs). `INVALID_OP` for a location the structural
/// check refuses, [`UNMAPPED`] `{root}` for a library or folder id without a folder here.
pub fn resolve<'a>(roots: &Roots, loc: &'a AssetLocation) -> Result<Rooted<'a>, CoreError> {
    loc.check()?;
    let dir = match &loc.root {
        AssetRoot::Project | AssetRoot::Legacy => Some(&roots.project),
        AssetRoot::Library { id } => roots.libraries.get(id),
        AssetRoot::Folder { id } => roots.folders.get(id),
    };
    let dir = dir.ok_or_else(|| unmapped(&loc.root))?;
    Ok(Rooted {
        dir: dir.clone(),
        stored: &loc.path,
    })
}

/// The `Roots` JSON a request hands over (`apps/finisherd/src/media/roots.ts` `rootsOf`);
/// `INVALID_REQUEST {field: "roots"}` when it is not one.
pub fn parse(json: &str) -> Result<Roots, CoreError> {
    serde_json::from_str(json).map_err(|e| {
        CoreError::new("INVALID_REQUEST", format!("roots: {e}"))
            .with_details(json!({ "field": "roots", "reason": e.to_string() }))
            .with_fix("send the roots finisherd's rootsOf builds: {project, libraries, folders}")
    })
}

/// Where `loc` leads under `roots` (module docs): `Err(Some(reason))` refused (`unmapped` for a
/// root without a folder here; a location the grammar refuses, which no applied op holds, is
/// `escapes`), `Err(None)` no regular file there.
pub fn find(roots: &Roots, loc: &AssetLocation) -> Result<Located, Option<&'static str>> {
    let rooted = resolve(roots, loc).map_err(|e| {
        Some(if e.code == UNMAPPED {
            locate::UNMAPPED
        } else {
            ESCAPES
        })
    })?;
    let mut found = locate::locate(&rooted.dir, rooted.stored)?;
    // A library or linked folder is the user's folder wherever it is, not the project's: what
    // is read from it is the file the record names only when its content says so.
    if matches!(
        loc.root,
        AssetRoot::Library { .. } | AssetRoot::Folder { .. }
    ) {
        found.verify = true;
    }
    Ok(found)
}

fn unmapped(root: &AssetRoot) -> CoreError {
    CoreError::new(UNMAPPED, "the asset's folder is not mapped on this server")
        .with_details(json!({ "root": root }))
        .with_fix(
            "map the library or linked folder on this server under the same id, or relink the \
             file by its fingerprint",
        )
}

#[cfg(test)]
#[path = "roots_tests.rs"]
mod tests;
