//! A plugin folder's manifest, read for `validateManifest` (8I Task 7): no file is a report
//! (`missing`), any other read error a rejection, so a transient error is never "missing".

use fin_plugin_api::MANIFEST_FILE;

/// The manifest's bytes in `root`, `None` when there is none. Any other read error is the
/// caller's to reject, never a report: a transient error (`EIO`) is not "no manifest", so a
/// caller that keeps reports (a person's packs, 8I Task 7) does not keep it.
#[allow(clippy::disallowed_methods)] // a plugin source directory, never a library path
pub(super) fn manifest_bytes(root: &std::path::Path) -> std::io::Result<Option<Vec<u8>>> {
    match std::fs::read(root.join(MANIFEST_FILE)) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_manifest_is_none_other_errors_are_errors() {
        let dir = tempfile::tempdir().expect("a temp dir");
        assert!(manifest_bytes(dir.path()).expect("absent reads").is_none());
        std::fs::write(dir.path().join(MANIFEST_FILE), b"{}").expect("write");
        assert_eq!(
            manifest_bytes(dir.path()).expect("reads").as_deref(),
            Some(&b"{}"[..])
        );
        // A manifest that is there but cannot be read as a file (a folder: EISDIR) is an error, not "missing".
        std::fs::remove_file(dir.path().join(MANIFEST_FILE)).expect("remove");
        std::fs::create_dir(dir.path().join(MANIFEST_FILE)).expect("mkdir");
        assert!(manifest_bytes(dir.path()).is_err());
    }
}
