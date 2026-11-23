//! Where an asset's location leads on this server (arch D40, plan arch-schema9 Task 7 point 4):
//! a record names a root by kind and id and a path below it; `finisherd` builds [`Roots`] from
//! its registries (the project folder, `libraries`, `linked_folders` in `control.db`;
//! `media/roots.ts`) and hands it over with each request that needs files.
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

// The consumers of the path (plan arch-schema9 Task 9) are the first callers outside
// `tests/media_roots.rs`.
#![cfg_attr(not(test), allow(dead_code))]

use std::collections::BTreeMap;
use std::path::PathBuf;

use fin_core::{AssetLocation, AssetRoot, CoreError};
use serde::Deserialize;
use serde_json::json;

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
