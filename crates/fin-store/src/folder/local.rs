//! [`LocalFolder`]: the project folder on a filesystem, through the same `crate::fsio` and
//! `std::fs` calls the store's modules make today (plan Task 2: no logic changed).
//!
//! Links (`crate::reserved`): the reserved directories (`.finisher/{segments,snapshots,
//! compaction}` and everything below) are never reached through a link. `no_links` runs where
//! the call sites run it today: before and after [`SegmentStore::make_dir`] and a listing,
//! before a put, a remove, a read-through, a stat and the refresh probe, and over the
//! directories [`SegmentStore::validate`] is given. Outside them (the project file,
//! `devices/`, the folder itself, which may well be reached through a link) nothing is
//! checked, as today.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use fin_core::CoreError;

use super::{FolderKey, Listed, PublishError, ReadHow, SegmentStore, What};
use crate::fsio;
use crate::reserved::no_links;
use crate::storage_kind::StorageKind;

/// The project folder at `root` on a filesystem of `kind`.
#[derive(Debug, Clone)]
pub struct LocalFolder {
    root: PathBuf,
    kind: StorageKind,
}

/// Whether `dir` is a reserved directory or below one (module docs).
fn reserved(dir: &FolderKey) -> bool {
    let mut s = dir.segments_iter();
    s.next() == Some(".finisher")
        && matches!(s.next(), Some("segments" | "snapshots" | "compaction"))
}

impl LocalFolder {
    /// The folder at `root`, classified as `kind` by the caller (`storage_kind::detect`).
    pub fn new(root: PathBuf, kind: StorageKind) -> LocalFolder {
        LocalFolder { root, kind }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Where `key` is on disk.
    pub fn path(&self, key: &FolderKey) -> PathBuf {
        key.to_path(&self.root)
    }

    /// `no_links` of `dir` when it is reserved.
    fn guard(&self, dir: &FolderKey) -> io::Result<()> {
        if reserved(dir) {
            no_links(&self.path(dir))?;
        }
        Ok(())
    }

    /// `key`'s directory (link-checked) and its path, or `InvalidInput` for the root.
    fn parent_of(&self, key: &FolderKey) -> io::Result<(FolderKey, PathBuf)> {
        let dir = key
            .parent()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "the folder itself"))?;
        self.guard(&dir)?;
        let path = self.path(&dir);
        Ok((dir, path))
    }

    /// `meta` (not following a link) of `path` as a listed entry under `dir`.
    fn listed(dir: &FolderKey, name: &std::ffi::OsStr, path: &Path, meta: &fs::Metadata) -> Listed {
        let key = name.to_str().and_then(|n| dir.child(n).ok());
        let ft = meta.file_type();
        Listed {
            key,
            name: name.to_string_lossy().into_owned(),
            what: if ft.is_file() {
                What::File
            } else if ft.is_dir() {
                What::Dir
            } else {
                What::Other
            },
            len: meta.len(),
            modified: meta.modified().ok(),
            identity: crate::scan::file_identity(path, meta),
            placeholder: fsio::is_placeholder(path, meta),
        }
    }
}

impl SegmentStore for LocalFolder {
    fn kind(&self) -> StorageKind {
        self.kind
    }

    fn describe(&self, key: &FolderKey) -> String {
        self.path(key).display().to_string()
    }

    /// `export/step.rs`: `no_links` of the directory, then `fsio::write_once`.
    fn put_once(&self, key: &FolderKey, bytes: &[u8]) -> io::Result<()> {
        let (_, dir) = self.parent_of(key)?;
        let name = key.name().unwrap_or_default();
        fsio::write_once(&dir, name, bytes)
    }

    /// `collect.rs`'s rewrite of the project file: a temp file created, written and synced,
    /// the check, the rename over the target, the directory synced; the temp file removed on
    /// any failure.
    fn publish_replacing(
        &self,
        key: &FolderKey,
        bytes: &[u8],
        before_publish: &mut dyn FnMut() -> Result<(), CoreError>,
    ) -> Result<(), PublishError> {
        let (_, dir) = self.parent_of(key).map_err(PublishError::Io)?;
        let path = self.path(key);
        let tmp = dir.join(crate::names::temp_name());
        let written = (|| -> Result<(), PublishError> {
            let io = PublishError::Io;
            let mut file = File::create(&tmp).map_err(io)?;
            file.write_all(bytes).map_err(io)?;
            fsio::sync_file(&file).map_err(io)?;
            drop(file);
            before_publish().map_err(PublishError::Refused)?;
            fs::rename(&tmp, &path).map_err(io)?;
            fsio::sync_dir(&dir).map_err(io)
        })();
        if written.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        written
    }

    fn read(&self, key: &FolderKey, how: ReadHow) -> io::Result<Vec<u8>> {
        let path = self.path(key);
        match how {
            ReadHow::Uncached => fsio::read_uncached(&path),
            ReadHow::UncachedOnce => fsio::read_uncached_once(&path),
            ReadHow::Plain => fs::read(&path),
            ReadHow::Hydrating => fsio::hydrating(&path, || fs::read(&path)),
        }
    }

    /// `import/hydrate.rs`: `no_links` of the directory, then a copy into a sink.
    fn read_through(&self, key: &FolderKey) -> io::Result<u64> {
        self.parent_of(key)?;
        io::copy(&mut File::open(self.path(key))?, &mut io::sink())
    }

    /// `copies.rs`: `no_links` of the directory, then `symlink_metadata`.
    fn stat(&self, key: &FolderKey) -> io::Result<Option<Listed>> {
        let dir = match key.parent() {
            Some(dir) => {
                self.guard(&dir)?;
                dir
            }
            None => FolderKey::root(),
        };
        let path = self.path(key);
        match fs::symlink_metadata(&path) {
            Ok(meta) => {
                let name = path.file_name().unwrap_or_default();
                let mut got = Self::listed(&dir, name, &path, &meta);
                got.key = Some(key.clone());
                Ok(Some(got))
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// The scan's listing (`scan/mod.rs` `list`): `no_links` before and after, a missing
    /// directory (or a file) empty, an entry gone before its metadata is read left out, each
    /// entry's own metadata (links not followed), sorted by name.
    fn list(&self, dir: &FolderKey) -> io::Result<Vec<Listed>> {
        self.guard(dir)?;
        let path = self.path(dir);
        let rd = match fs::read_dir(&path) {
            Ok(rd) => rd,
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                ) =>
            {
                return Ok(vec![]);
            }
            Err(e) => return Err(e),
        };
        let mut v = Vec::new();
        for e in rd {
            let e = e?;
            match e.metadata() {
                Ok(m) => v.push(Self::listed(dir, &e.file_name(), &e.path(), &m)),
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
        }
        self.guard(dir)?;
        v.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(v)
    }

    /// `compact/finish.rs`: `no_links` of the directory, then `remove_file`.
    fn remove(&self, key: &FolderKey) -> io::Result<()> {
        self.parent_of(key)?;
        fs::remove_file(self.path(key))
    }

    /// `create.rs`'s undo: `remove_dir`, which only removes an empty directory.
    fn remove_empty_root(&self) -> io::Result<()> {
        fs::remove_dir(&self.root)
    }

    /// `export/step.rs`: `no_links`, `create_dir_all` (which would follow a link), `no_links`.
    fn make_dir(&self, dir: &FolderKey) -> io::Result<()> {
        self.guard(dir)?;
        fs::create_dir_all(self.path(dir))?;
        self.guard(dir)
    }

    fn sync_dir(&self, dir: &FolderKey) -> io::Result<()> {
        fsio::sync_dir(&self.path(dir))
    }

    /// The scan's refresh: never through a link (no probe then), then
    /// `scan::refresh_listing`.
    fn refresh_listing(&self, dir: &FolderKey) -> Option<FolderKey> {
        self.guard(dir).ok()?;
        let probe = crate::scan::refresh_listing(&self.path(dir))?;
        dir.child(probe.file_name()?.to_str()?).ok()
    }

    /// The scan's final checks: `no_links` of each directory.
    fn validate(&self, dirs: &[FolderKey]) -> io::Result<()> {
        for d in dirs {
            no_links(&self.path(d))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folder::{FolderKey, ReadHow, SegmentStore, What, conformance::conformance};

    fn temp_folder() -> (tempfile::TempDir, LocalFolder) {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("project");
        std::fs::create_dir(&root).unwrap();
        (tmp, LocalFolder::new(root, StorageKind::Local))
    }

    #[test]
    fn local_folder_passes_the_conformance_suite() {
        let dirs = std::sync::Mutex::new(Vec::new());
        conformance(|| {
            let (tmp, folder) = temp_folder();
            dirs.lock().unwrap().push(tmp);
            Box::new(folder)
        });
    }

    #[test]
    fn keys_resolve_under_the_root() {
        let (_tmp, f) = temp_folder();
        let key = FolderKey::segments("main")
            .unwrap()
            .child("a.fseg")
            .unwrap();
        assert_eq!(
            f.path(&key),
            f.root()
                .join(".finisher")
                .join("segments")
                .join("main")
                .join("a.fseg")
        );
        assert_eq!(f.describe(&key), f.path(&key).display().to_string());
        assert_eq!(f.kind(), StorageKind::Local);
    }

    /// The probe `refresh_listing` could not remove is handed back as a key, to be removed.
    #[test]
    fn refresh_listing_returns_a_probe_it_could_not_remove() {
        let (_tmp, f) = temp_folder();
        let dir = FolderKey::segments("main").unwrap();
        f.make_dir(&dir).unwrap();
        crate::scan::keep_refresh_probes_for_test(true);
        let left = f.refresh_listing(&dir);
        crate::scan::keep_refresh_probes_for_test(false);
        let probe = left.unwrap();
        assert_eq!(probe.parent(), Some(dir.clone()));
        assert!(crate::names::is_temp(probe.name().unwrap()));
        assert_eq!(f.list(&dir).unwrap().len(), 1);
        f.remove(&probe).unwrap();
        assert!(f.list(&dir).unwrap().is_empty());
    }

    #[cfg(unix)]
    mod links {
        use super::*;
        use std::os::unix::fs::symlink;

        /// `segments/main` is a link to a directory outside the project.
        fn linked() -> (tempfile::TempDir, LocalFolder, std::path::PathBuf) {
            let (tmp, f) = temp_folder();
            let outside = tmp.path().join("outside");
            std::fs::create_dir(&outside).unwrap();
            std::fs::write(outside.join("a.fseg"), b"theirs").unwrap();
            f.make_dir(&FolderKey::segments_root()).unwrap();
            symlink(&outside, f.path(&FolderKey::segments("main").unwrap())).unwrap();
            (tmp, f, outside)
        }

        fn main_key(name: &str) -> FolderKey {
            FolderKey::segments("main").unwrap().child(name).unwrap()
        }

        #[test]
        fn stat_does_not_follow_a_link() {
            let (_tmp, f, _) = linked();
            let got = f
                .stat(&FolderKey::segments("main").unwrap())
                .unwrap()
                .unwrap();
            assert_eq!(got.what, What::Other);
            let listed = f.list(&FolderKey::segments_root()).unwrap();
            assert_eq!(listed.len(), 1);
            assert_eq!(listed[0].what, What::Other);
        }

        /// Each operation refuses a reserved directory reached through a link, where the
        /// store's call sites check today, and touches nothing behind it.
        #[test]
        fn operations_under_a_linked_reserved_dir_are_refused() {
            let (_tmp, f, outside) = linked();
            let dir = FolderKey::segments("main").unwrap();
            let linked = |e: std::io::Error| assert!(crate::reserved::is_linked(&e), "{e}");
            linked(f.put_once(&main_key("b.fseg"), b"x").unwrap_err());
            linked(f.make_dir(&dir).unwrap_err());
            linked(f.remove(&main_key("a.fseg")).unwrap_err());
            linked(f.read_through(&main_key("a.fseg")).unwrap_err());
            linked(f.stat(&main_key("a.fseg")).unwrap_err());
            linked(f.list(&dir).unwrap_err());
            linked(
                f.validate(&[FolderKey::segments_root(), dir.clone()])
                    .unwrap_err(),
            );
            assert_eq!(f.refresh_listing(&dir), None);
            let left: Vec<_> = std::fs::read_dir(&outside).unwrap().collect();
            assert_eq!(left.len(), 1, "only a.fseg, untouched");
            assert_eq!(std::fs::read(outside.join("a.fseg")).unwrap(), b"theirs");
        }

        /// Outside the reserved directories nothing is link-checked, as today: the project
        /// folder itself may be reached through a link.
        #[test]
        fn a_linked_project_folder_is_used() {
            let (tmp, f) = temp_folder();
            let via = tmp.path().join("via");
            symlink(f.root(), &via).unwrap();
            let g = LocalFolder::new(via, StorageKind::Local);
            g.publish_replacing(&FolderKey::project_file(), b"{}", &mut || Ok(()))
                .unwrap();
            assert_eq!(g.list(&FolderKey::root()).unwrap().len(), 1);
            g.make_dir(&FolderKey::devices()).unwrap();
            g.put_once(&FolderKey::devices().child("c.json").unwrap(), b"{}")
                .unwrap();
            assert_eq!(
                f.read(
                    &FolderKey::devices().child("c.json").unwrap(),
                    ReadHow::Plain
                )
                .unwrap(),
                b"{}"
            );
        }

        /// A name that is not a key (here a `\`, valid in a Unix name) is listed without one.
        #[test]
        fn a_name_that_is_not_a_key_is_listed_without_one() {
            let (_tmp, f) = temp_folder();
            let dir = FolderKey::compaction();
            f.make_dir(&dir).unwrap();
            std::fs::write(f.path(&dir).join("a\\b"), b"x").unwrap();
            let got = f.list(&dir).unwrap();
            assert_eq!((got[0].key.as_ref(), got[0].name.as_str()), (None, "a\\b"));
        }

        /// A name that is not UTF-8 is listed without a key, under its lossy name (APFS
        /// refuses such names).
        #[cfg(not(target_vendor = "apple"))]
        #[test]
        fn a_name_that_is_not_utf8_is_listed_without_a_key() {
            use std::os::unix::ffi::OsStrExt;
            let (_tmp, f) = temp_folder();
            let dir = FolderKey::compaction();
            f.make_dir(&dir).unwrap();
            let name = std::ffi::OsStr::from_bytes(b"bad\xff.json");
            std::fs::write(f.path(&dir).join(name), b"x").unwrap();
            let got = f.list(&dir).unwrap();
            assert_eq!(got.len(), 1);
            assert_eq!(got[0].key, None);
            assert_eq!(got[0].name, "bad\u{fffd}.json");
            assert_eq!((got[0].what, got[0].len), (What::File, 1));
        }
    }
}
