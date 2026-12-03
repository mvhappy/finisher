//! A plugin folder's manifest, read once for `validateManifest` (8I Task 7; the nightly audit,
//! 8K Task 7): no file, or a name spelt otherwise than `finisher-plugin.json` (a case alias on
//! APFS or NTFS), is `Missing` (a report, `missing`); a link is `Link` (a report, never
//! followed); any other read error is the caller's to reject, never a report, so a transient
//! error (`EIO`) is not "no manifest" and a caller that keeps reports (a person's packs) does
//! not keep it. The bytes read are the bytes validated.
//!
//! Residual: the check and the open are by path (the open follows no final link, and on Unix
//! never blocks); a folder on the way swapped and swapped back between them is not seen. That
//! needs write access to the package folder or a folder above it, the user's own (fc §5.8, pl
//! §24.4).

use std::io::ErrorKind;
use std::path::Path;

use fin_plugin_api::MANIFEST_FILE;

/// What `root`'s manifest is (module docs).
pub(crate) enum ManifestFile {
    Missing,
    Link,
    Bytes(Vec<u8>),
}

/// `root`'s manifest, read through no link (module docs).
#[allow(clippy::disallowed_methods)] // a plugin source directory, never a library path
pub(crate) fn manifest_file(root: &Path) -> std::io::Result<ManifestFile> {
    let path = root.join(MANIFEST_FILE);
    match std::fs::symlink_metadata(&path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(ManifestFile::Missing),
        Err(e) => return Err(e),
        Ok(m) if m.file_type().is_symlink() => return Ok(ManifestFile::Link),
        Ok(_) => {}
    }
    let mut spelt = false;
    for entry in std::fs::read_dir(root)? {
        if entry?.file_name() == MANIFEST_FILE {
            spelt = true;
            break;
        }
    }
    if !spelt {
        return Ok(ManifestFile::Missing);
    }
    read_no_follow(&path).map(ManifestFile::Bytes)
}

#[cfg(unix)]
#[allow(clippy::disallowed_methods)] // a plugin source directory, never a library path
fn read_no_follow(path: &Path) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    if !f.metadata()?.is_file() {
        return Err(std::io::Error::other("not a file"));
    }
    let mut out = Vec::new();
    f.read_to_end(&mut out)?;
    Ok(out)
}

/// Windows: opened as the reparse point itself, never followed (`FILE_FLAG_OPEN_REPARSE_POINT`),
/// and refused unless the handle is a plain file.
#[cfg(windows)]
#[allow(clippy::disallowed_methods)] // a plugin source directory, never a library path
fn read_no_follow(path: &Path) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
    let mut f = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let m = f.metadata()?;
    if m.file_type().is_symlink() || !m.is_file() {
        return Err(std::io::Error::other("not a file"));
    }
    let mut out = Vec::new();
    f.read_to_end(&mut out)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_manifest_is_missing_other_errors_are_errors() {
        let dir = tempfile::tempdir().expect("a temp dir");
        assert!(matches!(
            manifest_file(dir.path()),
            Ok(ManifestFile::Missing)
        ));
        std::fs::write(dir.path().join(MANIFEST_FILE), b"{}").expect("write");
        assert!(matches!(manifest_file(dir.path()), Ok(ManifestFile::Bytes(b)) if b == b"{}"));
        // A manifest that is there but cannot be read as a file (a folder) is an error, not "missing".
        std::fs::remove_file(dir.path().join(MANIFEST_FILE)).expect("remove");
        std::fs::create_dir(dir.path().join(MANIFEST_FILE)).expect("mkdir");
        assert!(manifest_file(dir.path()).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_fifo_or_aliased_manifest_is_not_read() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let outside = dir.path().join("outside.json");
        std::fs::write(&outside, b"{}").expect("write");
        let pkg = dir.path().join("pkg");
        std::fs::create_dir(&pkg).expect("mkdir");
        std::os::unix::fs::symlink(&outside, pkg.join(MANIFEST_FILE)).expect("link");
        assert!(matches!(manifest_file(&pkg), Ok(ManifestFile::Link)));
        // A FIFO is never opened blocking: it is not a file.
        std::fs::remove_file(pkg.join(MANIFEST_FILE)).expect("remove");
        let made = std::process::Command::new("mkfifo")
            .arg(pkg.join(MANIFEST_FILE))
            .status()
            .expect("mkfifo");
        assert!(made.success());
        assert!(manifest_file(&pkg).is_err());
        // Another spelling: on a case-insensitive volume it would resolve, and it is missing.
        std::fs::remove_file(pkg.join(MANIFEST_FILE)).expect("remove");
        std::fs::write(pkg.join("Finisher-Plugin.json"), b"{}").expect("write");
        assert!(matches!(manifest_file(&pkg), Ok(ManifestFile::Missing)));
    }
}
