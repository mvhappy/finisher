//! Test hooks: paths a scan leaves out of its listing, as a directory cache that has not seen a
//! new file yet does.

use std::path::{Path, PathBuf};

fn hidden_set() -> &'static std::sync::Mutex<std::collections::HashSet<PathBuf>> {
    static HIDDEN: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<PathBuf>>> =
        std::sync::OnceLock::new();
    HIDDEN.get_or_init(Default::default)
}

pub(super) fn is_hidden(path: &Path) -> bool {
    hidden_set()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .contains(path)
}

/// Test hook: scans (on any thread) leave `path` out of their listing until
/// [`unhide_for_test`], as a directory cache that has not seen a new file yet does (the
/// Windows SMB client: up to 10 s).
#[doc(hidden)]
pub fn hide_for_test(path: &Path) {
    hidden_set()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(path.to_path_buf());
}

/// Test hook: undoes [`hide_for_test`].
#[doc(hidden)]
pub fn unhide_for_test(path: &Path) {
    hidden_set()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .remove(path);
}
