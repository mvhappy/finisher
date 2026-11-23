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

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use fin_core::CoreError;

use super::{FolderKey, Listed, Listing, Meta, PublishError, ReadHow, SegmentStore, What};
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

    /// [`Self::guard`], and for `.finisher` itself too: the scan checks it before and after
    /// listing it.
    fn guard_listing(&self, dir: &FolderKey) -> io::Result<()> {
        if *dir == FolderKey::dot() {
            return no_links(&self.path(dir));
        }
        self.guard(dir)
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

    /// `meta` (not following a link) of `path`.
    fn meta(path: &Path, meta: &fs::Metadata) -> Meta {
        let ft = meta.file_type();
        Meta {
            what: if ft.is_file() {
                What::File
            } else if ft.is_dir() {
                What::Dir
            } else {
                What::Other
            },
            len: meta.len(),
            modified: meta.modified().ok(),
            placeholder: fsio::is_placeholder(path, meta) || crate::scan::hooked_placeholder(path),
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
    fn stat(&self, key: &FolderKey) -> io::Result<Option<Meta>> {
        if let Some(dir) = key.parent() {
            self.guard(&dir)?;
        }
        let path = self.path(key);
        match fs::symlink_metadata(&path) {
            Ok(meta) => Ok(Some(Self::meta(&path, &meta))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// The scan's `file_identity` of the file's own metadata (links not followed).
    fn identity(&self, key: &FolderKey) -> io::Result<Option<(u64, u128)>> {
        let path = self.path(key);
        match fs::symlink_metadata(&path) {
            Ok(meta) => Ok(crate::scan::file_identity(&path, &meta)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// The scan's listing (`scan/mod.rs` `list`): `no_links` before and after (also of
    /// `.finisher` itself), a missing directory (or a file) empty, each entry's own metadata
    /// (links not followed), sorted by the OS name as the scan sorts by path. Where the scan
    /// skips an entry gone before its metadata is read, or fails on one it cannot read, the
    /// entry is listed with that error ([`Listed::meta`]); a failure of the directory's
    /// iterator ends the listing ([`Listing::cut_short`]).
    fn list(&self, dir: &FolderKey) -> io::Result<Listing> {
        self.guard_listing(dir)?;
        let path = self.path(dir);
        let rd = match fs::read_dir(&path) {
            Ok(rd) => rd,
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                ) =>
            {
                return Ok(Listing::default());
            }
            Err(e) => return Err(e),
        };
        let mut out = Listing::default();
        let mut v: Vec<(OsString, Listed)> = Vec::new();
        for e in rd {
            let e = match e {
                Ok(e) => e,
                Err(e) => {
                    out.cut_short = Some(e);
                    break;
                }
            };
            let name = e.file_name();
            let entry = e.path();
            let listed = Listed {
                key: name.to_str().and_then(|n| dir.child(n).ok()),
                name: name.to_string_lossy().into_owned(),
                meta: e.metadata().map(|m| Self::meta(&entry, &m)),
            };
            v.push((name, listed));
        }
        self.guard_listing(dir)?;
        v.sort_by(|a, b| a.0.cmp(&b.0));
        out.entries = v.into_iter().map(|(_, l)| l).collect();
        Ok(out)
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
    use crate::folder::{
        FolderKey, Listing, Meta, ReadHow, SegmentStore, What, conformance::conformance,
    };

    fn temp_folder() -> (tempfile::TempDir, LocalFolder) {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("project");
        std::fs::create_dir(&root).unwrap();
        (tmp, LocalFolder::new(root, StorageKind::Local))
    }

    /// A readable entry.
    #[derive(Debug)]
    struct Row {
        key: Option<FolderKey>,
        name: String,
        m: Meta,
    }

    /// Every entry, which must be readable, the listing complete.
    fn ok(got: Listing) -> Vec<Row> {
        assert!(got.cut_short.is_none(), "{got:?}");
        got.entries
            .into_iter()
            .map(|l| Row {
                m: l.meta.unwrap(),
                key: l.key,
                name: l.name,
            })
            .collect()
    }

    /// Identity is asked for, not listed (on Windows it opens the file, which would download
    /// a placeholder): the scan asks for the files it caches, also those right in
    /// `.finisher/`. A placeholder (here marked by the scan's hook) is listed as one.
    #[test]
    fn identity_is_asked_for_and_placeholders_are_listed() {
        let (_tmp, f) = temp_folder();
        let dir = FolderKey::segments("main").unwrap();
        f.make_dir(&dir).unwrap();
        for n in ["kept.fseg", "remote.fseg"] {
            f.put_once(&dir.child(n).unwrap(), b"x").unwrap();
        }
        let remote = f.path(&dir.child("remote.fseg").unwrap());
        crate::scan::mark_placeholder(&remote);
        let got = ok(f.list(&dir).unwrap());
        let stat = f.stat(&dir.child("remote.fseg").unwrap()).unwrap().unwrap();
        crate::scan::clear_placeholders();
        let rows: Vec<_> = got
            .iter()
            .map(|l| (l.name.as_str(), l.m.placeholder))
            .collect();
        assert_eq!(rows, [("kept.fseg", false), ("remote.fseg", true)]);
        assert!(stat.placeholder, "{stat:?}");
        let in_dot = FolderKey::dot().child("lease.json").unwrap();
        f.put_once(&in_dot, b"{}").unwrap();
        for key in [dir.child("kept.fseg").unwrap(), in_dot] {
            let path = f.path(&key);
            let want =
                crate::scan::file_identity(&path, &std::fs::symlink_metadata(&path).unwrap());
            assert_eq!(f.identity(&key).unwrap(), want, "{key}");
            assert_eq!(want.is_some(), cfg!(any(unix, windows)), "{key}");
        }
        assert_eq!(f.identity(&dir.child("gone").unwrap()).unwrap(), None);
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
        assert_eq!(ok(f.list(&dir).unwrap()).len(), 1);
        f.remove(&probe).unwrap();
        assert!(f.list(&dir).unwrap().entries.is_empty());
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
            let listed = ok(f.list(&FolderKey::segments_root()).unwrap());
            assert_eq!(listed.len(), 1);
            assert_eq!(listed[0].m.what, What::Other);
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

        /// `.finisher` itself is link-checked before and after it is listed, as the scan does;
        /// making it is not checked (`open.rs`).
        #[test]
        fn a_linked_dot_is_refused_when_listed() {
            let (tmp, f) = temp_folder();
            let outside = tmp.path().join("outside");
            std::fs::create_dir(&outside).unwrap();
            symlink(&outside, f.path(&FolderKey::dot())).unwrap();
            f.make_dir(&FolderKey::dot()).unwrap();
            let e = f.list(&FolderKey::dot()).unwrap_err();
            assert!(crate::reserved::is_linked(&e), "{e}");
        }

        /// An entry whose metadata cannot be read is still listed under its name, with the
        /// error as its metadata; the listing itself does not fail. (A directory without search permission: `lstat`
        /// of its entries is refused.)
        #[test]
        fn an_unreadable_entry_is_an_err_entry() {
            use std::os::unix::fs::PermissionsExt;
            // SAFETY: no arguments, no side effects.
            if unsafe { libc::geteuid() } == 0 {
                return; // root reads anyway
            }
            let (_tmp, f) = temp_folder();
            let dir = FolderKey::compaction();
            f.make_dir(&dir).unwrap();
            f.put_once(&dir.child("m.json").unwrap(), b"{}").unwrap();
            let path = f.path(&dir);
            let set = |mode| std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode));
            set(0o444).unwrap();
            let got = f.list(&dir);
            set(0o755).unwrap();
            let got = got.unwrap();
            assert!(got.cut_short.is_none(), "{got:?}");
            assert_eq!(got.entries.len(), 1);
            let l = got.entries.into_iter().next().unwrap();
            assert_eq!(l.name, "m.json", "named, as manifest::list sees it today");
            assert_eq!(l.key, Some(dir.child("m.json").unwrap()));
            let e = l.meta.unwrap_err();
            assert_eq!(e.kind(), std::io::ErrorKind::PermissionDenied, "{e}");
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
            assert_eq!(ok(g.list(&FolderKey::root()).unwrap()).len(), 1);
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
            let got = ok(f.list(&dir).unwrap());
            assert_eq!((got[0].key.as_ref(), got[0].name.as_str()), (None, "a\\b"));
        }

        /// Sorted by the name as the OS spells it, not by its lossy form: `\u{fffe}` (bytes
        /// EF BF BE) before the byte FF, although U+FFFD sorts before U+FFFE.
        #[cfg(not(target_vendor = "apple"))]
        #[test]
        fn sorted_by_the_os_name() {
            use std::os::unix::ffi::OsStrExt;
            let (_tmp, f) = temp_folder();
            let dir = FolderKey::compaction();
            f.make_dir(&dir).unwrap();
            for n in [&b"\xff"[..], "\u{fffe}".as_bytes()] {
                std::fs::write(f.path(&dir).join(std::ffi::OsStr::from_bytes(n)), b"").unwrap();
            }
            let names: Vec<_> = ok(f.list(&dir).unwrap())
                .into_iter()
                .map(|l| l.name)
                .collect();
            assert_eq!(names, ["\u{fffe}", "\u{fffd}"]);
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
            let got = ok(f.list(&dir).unwrap());
            assert_eq!(got.len(), 1);
            assert_eq!(got[0].key, None);
            assert_eq!(got[0].name, "bad\u{fffd}.json");
            assert_eq!((got[0].m.what, got[0].m.len), (What::File, 1));
        }
    }
}
