//! Placing a verified tree in the store (8H Task 8): a tree already under its full-hash name is
//! reused, never copied beside itself (one under an old-style name gets a full-hash copy); a new one goes to its full-hash directory, so placement never replaces
//! a different tree. Only a damaged copy of the same tree (a file deleted or changed after
//! install, under the tree's own full-hash name) is replaced.

use std::fs;
use std::path::Path;

use super::tree::{Named, remove_tree, tree_dir_name, verified_hash, version_dirs};
use super::{Store, rand_suffix};
use crate::error::RegistryError;

/// Where [`Store::place`] put a tree.
pub(super) struct Placed {
    /// The directory's name under the plugin's root.
    pub(super) name: String,
    /// `false` when a verified copy was already there: a rollback must leave it.
    pub(super) created: bool,
}

impl Store {
    /// Puts the verified tree `moving` (`tree_hash`, of `version`) under the plugin's `root`.
    /// A full-hash directory whose files already hash to `tree_hash` is kept and `moving`
    /// dropped; otherwise `moving` becomes `<version>-<tree_hash>`, a damaged copy at that name
    /// moved aside and deleted. A directory named before 8H is never reused nor replaced: the
    /// tree is published under its full-hash name beside it (it answers a rest lookup there,
    /// an old-style folder never does), and the old folder stays for its row and the reconcile.
    pub(super) fn place(
        &self,
        root: &Path,
        version: &semver::Version,
        moving: &Path,
        tree_hash: &str,
    ) -> Result<Placed, RegistryError> {
        for (dir, named) in version_dirs(root, version) {
            let may_hold = matches!(&named, Named::Full(h) if h == tree_hash);
            if may_hold && verified_hash(&dir, &named).as_deref() == Some(tree_hash) {
                remove_tree(moving);
                let name = dir.file_name().map(|f| f.to_string_lossy().into_owned());
                return Ok(Placed {
                    name: name.unwrap_or_default(),
                    created: false,
                });
            }
        }
        let name = tree_dir_name(version, tree_hash);
        let dest = root.join(&name);
        if dest.exists() {
            let aside = root.join(format!(".tmp-old-{}", rand_suffix()));
            fs::rename(&dest, &aside).map_err(|e| RegistryError::io("rename", &dest, e))?;
            if let Err(e) = fs::rename(moving, &dest) {
                let _ = fs::rename(&aside, &dest);
                return Err(RegistryError::io("rename", moving, e));
            }
            remove_tree(&aside);
        } else {
            fs::rename(moving, &dest).map_err(|e| RegistryError::io("rename", moving, e))?;
        }
        Ok(Placed {
            name,
            created: true,
        })
    }
}
