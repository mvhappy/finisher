//! Placing a verified tree at its store directory.

use std::fs;
use std::path::Path;

use super::tree::{remove_tree, tree_hash_of};
use super::{Store, rand_suffix};
use crate::error::RegistryError;

impl Store {
    /// Puts the verified tree `moving` at `dest`. A directory already at `dest` stays when its
    /// tree hash is `tree_hash`; otherwise (a file deleted or changed after install) it is
    /// moved aside and replaced.
    pub(super) fn place(
        &self,
        moving: &Path,
        dest: &Path,
        tree_hash: &str,
    ) -> Result<(), RegistryError> {
        if dest.exists() {
            if tree_hash_of(dest).as_deref() == Some(tree_hash) {
                remove_tree(moving);
                return Ok(());
            }
            let root = dest.parent().unwrap_or(dest);
            let aside = root.join(format!(".tmp-old-{}", rand_suffix()));
            fs::rename(dest, &aside).map_err(|e| RegistryError::io("rename", dest, e))?;
            if let Err(e) = fs::rename(moving, dest) {
                let _ = fs::rename(&aside, dest);
                return Err(RegistryError::io("rename", moving, e));
            }
            remove_tree(&aside);
            return Ok(());
        }
        fs::rename(moving, dest).map_err(|e| RegistryError::io("rename", moving, e))
    }
}
