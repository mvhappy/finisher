//! [`PackageFiles`] over an unpacked package directory.

use std::ffi::OsStr;
use std::fs;
use std::path::Path;

use fin_plugin_api::PackageFiles;

use super::{Limits, check_path};

/// The files of a package unpacked (or laid out) under a directory. Paths outside the
/// reader's name rules are reported missing, and so are paths spelt otherwise than on disk.
pub struct DirFiles<'a>(pub &'a Path);

impl PackageFiles for DirFiles<'_> {
    fn exists(&self, path: &str) -> bool {
        check_path(path, &Limits::default()).is_ok() && is_exact_file(self.0, path)
    }

    fn read(&self, path: &str) -> Option<Vec<u8>> {
        if !self.exists(path) {
            return None;
        }
        fs::read(self.0.join(path)).ok()
    }
}

/// [`DirFiles`] that also refuses a symbolic link anywhere on a path below its root: an
/// installed package's folder read after install (a store folder, or a developer plugin's own),
/// where a listed file or a folder on its path swapped for a link would serve content from
/// outside the package under the package's identity. The root itself is the caller's (it may
/// lie under a linked folder such as `/var` on macOS). Residual: the checks and the read are by
/// path, so a folder swapped and swapped back between them is not seen; that needs write access
/// to the package folder, whose files are the user's own (fc §5.8, pl §24.4).
pub struct LinkFreeDirFiles<'a>(pub &'a Path);

impl PackageFiles for LinkFreeDirFiles<'_> {
    fn exists(&self, path: &str) -> bool {
        // No link first: the exact-spelling walk lists each folder on the way, and must never
        // list one reached through a link.
        check_path(path, &Limits::default()).is_ok()
            && link_free(self.0, path)
            && is_exact_file(self.0, path)
    }

    fn read(&self, path: &str) -> Option<Vec<u8>> {
        if !self.exists(path) {
            return None;
        }
        let bytes = fs::read(self.0.join(path)).ok()?;
        // Again after the read: a link put in place between the check and the read is refused too.
        link_free(self.0, path).then_some(bytes)
    }
}

/// Whether no component of `root/<path>` below `root` is a symbolic link (never followed).
fn link_free(root: &Path, path: &str) -> bool {
    let mut at = root.to_path_buf();
    path.split('/').all(|c| {
        at.push(c);
        fs::symlink_metadata(&at).is_ok_and(|m| !m.file_type().is_symlink())
    })
}

/// Whether `root/<path>` is a file whose every component is spelt exactly as in `path` (the
/// `/`-separated package path). `Path::is_file` alone answers through a case- or
/// normalisation-insensitive file system: on APFS and NTFS `Styles/Bold.json` finds
/// `styles/bold.json`, on Linux it does not, so a manifest naming it would be valid on one OS
/// and invalid on another (and an executable named that way would be unpacked 0644, as the
/// reader matches executables by exact name).
pub(crate) fn is_exact_file(root: &Path, path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    let mut at = root.to_path_buf();
    for (i, c) in parts.iter().enumerate() {
        let Ok(entries) = fs::read_dir(&at) else {
            return false;
        };
        if !entries.flatten().any(|e| e.file_name() == OsStr::new(c)) {
            return false;
        }
        at.push(c);
        if i + 1 == parts.len() {
            return at.is_file();
        } else if !at.is_dir() {
            return false;
        }
    }
    false
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn link_free_files_refuse_a_linked_file_or_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let (pkg, out) = (tmp.path().join("pkg"), tmp.path().join("out"));
        fs::create_dir_all(pkg.join("roles")).unwrap();
        fs::create_dir_all(out.join("roles")).unwrap();
        fs::write(pkg.join("roles/a.json"), b"{}").unwrap();
        fs::write(out.join("roles/b.json"), b"{}").unwrap();
        let files = LinkFreeDirFiles(&pkg);
        assert_eq!(files.read("roles/a.json").as_deref(), Some(&b"{}"[..]));
        // A linked file: `DirFiles` follows it, `LinkFreeDirFiles` does not.
        symlink(out.join("roles/b.json"), pkg.join("roles/b.json")).unwrap();
        assert!(DirFiles(&pkg).read("roles/b.json").is_some());
        assert!(files.read("roles/b.json").is_none());
        // A linked folder on the path.
        symlink(out.join("roles"), pkg.join("linked")).unwrap();
        assert!(DirFiles(&pkg).read("linked/b.json").is_some());
        assert!(!files.exists("linked/b.json"));
        // A root under a linked folder is the caller's: it still reads.
        let via = tmp.path().join("via");
        symlink(&pkg, &via).unwrap();
        assert!(LinkFreeDirFiles(&via).read("roles/a.json").is_some());
    }
}
