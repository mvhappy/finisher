//! Classification of one file (see the module docs of `scan`).

use std::fs;
use std::io;
use std::path::Path;
use std::sync::Arc;

use super::{
    Cached, Entry, ForeignContent, Item, NotArrivedWhy, Place, SEGMENT_CAP, SNAPSHOT_CAP, Walk,
};
use crate::conflict_names::{Provider, classify, is_lease_name};
use crate::folder::{FolderKey, Meta, ReadHow, SegmentStore, What};
use crate::fsio;
use crate::names::{self, ManifestName, SegmentName, SnapName};
use crate::segment::{self, SegError};
use crate::snapfile;

enum Read {
    Gone,
    Transient,
    Failed(io::Error),
    Bytes(Vec<u8>),
}

fn read(folder: &dyn SegmentStore, key: &FolderKey, path: &Path) -> Read {
    super::note_read();
    if super::hooked_locked(path) {
        return Read::Transient;
    }
    match folder.read(key, ReadHow::Uncached) {
        Ok(b) => Read::Bytes(b),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Read::Gone,
        Err(e) if fsio::is_transient(&e) => Read::Transient,
        Err(e) => Read::Failed(e),
    }
}

/// OS and sync-client files that are never ours and never worth reporting.
fn is_litter(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        ".ds_store" | "desktop.ini" | "thumbs.db" | ".dropbox" | ".dropbox.attr"
    ) || name.starts_with("._")
        || name.starts_with(".nfs")
        || name.starts_with(".fuse_hidden")
        || name.starts_with(".smbdelete")
}

fn is_sync_temp(name: &str) -> bool {
    name.ends_with(".tmp") && (name.starts_with(".syncthing.") || name.starts_with("~syncthing~"))
}

/// Classifies `it` and pushes its entry (or none, for litter and vanished files). A file
/// whose name is not a key (not UTF-8, or holding a `\\`) is never read: foreign, its name
/// still classified.
pub(super) fn entry(w: &mut Walk, folder: &dyn SegmentStore, it: &Item, place: Place) {
    let (path, meta) = (it.path.as_path(), &it.meta);
    let foreign = |w: &mut Walk| {
        w.out.push(Entry::Foreign {
            path: path.to_path_buf(),
            conflict_copy: None,
            content: None,
        });
    };
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return foreign(w);
    };
    let not_arrived = |w: &mut Walk, why| {
        w.out.push(Entry::NotArrived {
            path: path.to_path_buf(),
            why,
        });
    };
    if names::is_temp(name) || is_sync_temp(name) {
        return not_arrived(w, NotArrivedWhy::Temp);
    }
    if is_litter(name) {
        return;
    }
    // A symlink, FIFO, socket or device is never opened: a link could leave the project, a
    // FIFO would block forever.
    if meta.what != What::File {
        return foreign(w);
    }
    // Legacy iCloud stub `.<name>.icloud`; then real placeholders, from the directory
    // entry's metadata (`Meta::placeholder`: on Windows `fs::metadata` would open the file).
    if (name.starts_with('.') && name.ends_with(".icloud")) || meta.placeholder {
        return not_arrived(w, NotArrivedWhy::Placeholder);
    }
    let f = File {
        folder,
        key: it.key.as_ref(),
        path,
        name,
        meta,
    };
    match place {
        Place::Root => {
            if !is_lease_name(name) {
                let decode = name.contains(".fseg") || name.contains(".fsnap");
                foreign_file(w, &f, decode, None);
            }
        }
        Place::Loose => foreign_file(w, &f, true, None),
        Place::Conflicted(p) => foreign_file(w, &f, true, Some(p)),
        Place::Seg(branch) if SegmentName::parse(name).is_some() => {
            canonical(w, &f, branch, true);
        }
        Place::Snap(branch) if SnapName::parse(name).is_some() => {
            canonical(w, &f, branch, false);
        }
        Place::Seg(_) | Place::Snap(_) => foreign_file(w, &f, true, None),
        Place::Compaction => match ManifestName::parse(name) {
            Some(name) => w.out.push(Entry::Manifest {
                path: path.to_path_buf(),
                name,
            }),
            None => foreign_file(w, &f, false, None),
        },
        Place::Leases => {
            if crate::lease::names::parse_leases_entry(name).is_none() {
                let copy = crate::conflict_names::classify_leases_file(name);
                foreign_file(w, &f, false, copy);
            }
        }
    }
}

/// A listed regular file being classified.
struct File<'a> {
    folder: &'a dyn SegmentStore,
    /// `None` for a name that is not a key: never read.
    key: Option<&'a FolderKey>,
    path: &'a Path,
    name: &'a str,
    meta: &'a Meta,
}

impl File<'_> {
    /// The file's identity for the cache: the listing's where it carries one, else asked
    /// ([`SegmentStore::identity`]; Windows opens the file, as `file_identity` does).
    fn identity(&self) -> Option<(u64, u128)> {
        self.meta.identity.or_else(|| {
            self.key
                .and_then(|k| self.folder.identity(k).ok().flatten())
        })
    }
}

fn unreadable(w: &mut Walk, path: &Path, e: &io::Error) {
    w.out.push(Entry::Unreadable {
        path: path.to_path_buf(),
        error: e.to_string(),
    });
}

/// A foreign file (`copy_of`: the provider whose copy of a branch directory holds it). One
/// that decodes as a verified Finisher file is cached like a segment (module docs).
fn foreign_file(w: &mut Walk, f: &File, decode: bool, copy_of: Option<Provider>) {
    let (path, name, meta) = (f.path, f.name, f.meta);
    let key = f.key.filter(|_| decode && meta.len <= SEGMENT_CAP);
    if key.is_some()
        && let Some(c) = w.old.get(path).cloned()
        && c.hit(f)
    {
        w.out.push(c.entry.clone());
        w.new.insert(path.to_path_buf(), c);
        return;
    }
    let content = if let Some(key) = key {
        match read(f.folder, key, path) {
            Read::Bytes(b) => decode_any(&b),
            Read::Gone => return,
            Read::Transient => None,
            Read::Failed(e) => return unreadable(w, path, &e),
        }
    } else {
        None
    };
    let conflict_copy = classify(name)
        .or(copy_of)
        .or(content.as_ref().map(|_| Provider::Unknown));
    let verified = matches!(
        content,
        Some(
            ForeignContent::Segment(_)
                | ForeignContent::Snapshot(_)
                | ForeignContent::Newer { .. }
                | ForeignContent::UnsupportedHash
        )
    );
    let e = Entry::Foreign {
        path: path.to_path_buf(),
        conflict_copy,
        content,
    };
    if verified && let Some(modified) = meta.modified {
        w.new.insert(
            path.to_path_buf(),
            Cached {
                len: meta.len,
                modified,
                id: f.identity(),
                entry: e.clone(),
            },
        );
    }
    w.out.push(e);
}

/// Decodes a foreign file as a segment or snapshot. Files without a Finisher magic are not
/// ours: `None`, not `Damaged`.
fn decode_any(bytes: &[u8]) -> Option<ForeignContent> {
    let e1 = match segment::decode(bytes) {
        Ok(s) => return Some(ForeignContent::Segment(Arc::new(s))),
        Err(e) => e,
    };
    let e2 = match snapfile::decode(bytes) {
        Ok(s) => return Some(ForeignContent::Snapshot(s.header)),
        Err(e) => e,
    };
    for e in [&e1, &e2] {
        match e {
            SegError::Newer { min_reader } => {
                return Some(ForeignContent::Newer {
                    min_reader: *min_reader,
                });
            }
            SegError::UnsupportedHash => return Some(ForeignContent::UnsupportedHash),
            _ => {}
        }
    }
    let head = &bytes[..bytes.len().min(512)];
    let has = |m: &[u8]| head.windows(m.len()).any(|w| w == m);
    if has(b"\"magic\":\"finisher-snapshot\"") {
        Some(ForeignContent::Damaged(e2.to_string()))
    } else if has(b"\"magic\":\"finisher-segment\"") {
        Some(ForeignContent::Damaged(e1.to_string()))
    } else {
        None
    }
}

/// A file with a canonical name in its branch directory.
fn canonical(w: &mut Walk, f: &File, branch: &str, seg: bool) {
    let (path, name, meta) = (f.path, f.name, f.meta);
    let modified = meta.modified;
    let damaged = |reason: String| Entry::Damaged {
        path: path.to_path_buf(),
        reason,
        len: meta.len,
        modified,
    };
    if meta.len > if seg { SEGMENT_CAP } else { SNAPSHOT_CAP } {
        return w.out.push(damaged("too large".into()));
    }
    if let Some(c) = w.old.get(path).cloned()
        && c.hit(f)
    {
        w.out.push(c.entry.clone());
        w.new.insert(path.to_path_buf(), c);
        return;
    }
    // A canonical name is always a key.
    let Some(key) = f.key else {
        return w
            .out
            .push(damaged("the name is not a project-folder key".into()));
    };
    let bytes = match read(f.folder, key, path) {
        Read::Bytes(b) => b,
        Read::Gone => return,
        Read::Transient => {
            return w.out.push(Entry::NotArrived {
                path: path.to_path_buf(),
                why: NotArrivedWhy::Locked,
            });
        }
        Read::Failed(e) => return unreadable(w, path, &e),
    };
    let wrong_name = |content| Entry::Foreign {
        path: path.to_path_buf(),
        conflict_copy: Some(Provider::Unknown),
        content,
    };
    let result = if seg {
        segment::decode(&bytes).map(|s| {
            let n = SegmentName::parse(name).unwrap();
            let h = &s.header;
            let ok = h.branch == branch
                && n.epoch() == h.epoch
                && n.first_seq() == h.first_seq
                && n.last_seq() == h.last_seq
                && names::hash12(&s.hash) == Some(n.hash12());
            if ok {
                Entry::Segment {
                    branch: branch.to_string(),
                    name: n,
                    seg: Arc::new(s),
                }
            } else {
                wrong_name(Some(ForeignContent::Segment(Arc::new(s))))
            }
        })
    } else {
        // The body (possibly large) is dropped right after the trailer check.
        snapfile::decode(&bytes).map(|s| {
            let n = SnapName::parse(name).unwrap();
            let ok = s.header.branch == branch
                && n.seq() == s.header.seq
                && names::hash12(&s.hash) == Some(n.hash12());
            if ok {
                Entry::Snapshot {
                    branch: branch.to_string(),
                    name: n,
                    header: s.header,
                    hash: s.hash,
                }
            } else {
                wrong_name(Some(ForeignContent::Snapshot(s.header)))
            }
        })
    };
    let e = match result {
        Ok(e) => e,
        Err(SegError::Incomplete) => Entry::NotArrived {
            path: path.to_path_buf(),
            why: NotArrivedWhy::Incomplete,
        },
        Err(SegError::Corrupt(reason)) => damaged(reason),
        Err(SegError::Newer { min_reader }) => Entry::Newer {
            path: path.to_path_buf(),
            min_reader,
        },
        Err(SegError::UnsupportedHash) => Entry::UnsupportedHash {
            path: path.to_path_buf(),
        },
    };
    if let (Some(modified), true) = (
        modified,
        matches!(e, Entry::Segment { .. } | Entry::Snapshot { .. }),
    ) {
        w.new.insert(
            path.to_path_buf(),
            Cached {
                len: meta.len,
                modified,
                id: f.identity(),
                entry: e.clone(),
            },
        );
    }
    w.out.push(e);
}

impl Cached {
    /// The cached entry, if `f`'s metadata (this listing's) still describes the cached file.
    fn hit(&self, f: &File) -> bool {
        self.len == f.meta.len
            && f.meta.modified.is_some_and(|m| m == self.modified)
            && self.id == f.identity()
    }
}

/// The file's identity: device and inode on Unix (from the listing's metadata, no extra
/// call); on Windows the volume serial number and file id
/// (`crate::identity::file_identity`; the listing carries no file id, and a creation time
/// survives NTFS tunnelling and `ReplaceFile`). `None`: unknown, which matches only `None`.
#[cfg_attr(
    all(windows, not(test)),
    expect(dead_code, reason = "used on Windows by tests only")
)]
pub(crate) fn file_identity(path: &Path, meta: &fs::Metadata) -> Option<(u64, u128)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let _ = path;
        (meta.ino() != 0).then(|| (meta.dev(), u128::from(meta.ino())))
    }
    #[cfg(windows)]
    {
        let _ = meta;
        crate::identity::file_identity(path)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (path, meta);
        None
    }
}

/// The files of `dir`, a sync client's copy of a branch directory under `segments/`, each a
/// conflict copy of provider `p` (`Place::Conflicted`). Its subdirectories are not entered.
/// A copy that cannot be listed, or is a link before or after its files are read, adds
/// nothing beyond its own entry: nothing is read through a link, and an odd copy never fails
/// the scan (the project is read-only `CONFLICT_COPY` either way).
pub(super) fn conflicted_dir(
    w: &mut Walk,
    folder: &dyn SegmentStore,
    dir: &FolderKey,
    dir_path: &Path,
    p: Provider,
) {
    let Ok(files) = super::list(folder, dir) else {
        return;
    };
    let before = w.out.len();
    for it in files {
        if it.meta.what != What::Dir {
            entry(w, folder, &it, Place::Conflicted(p));
        }
    }
    if folder.validate(std::slice::from_ref(dir)).is_err() {
        w.out.truncate(before);
        w.new.retain(|k, _| !k.starts_with(dir_path));
    }
}

/// The conflict copies in `devices/`, listed only (module docs).
pub(super) fn device_copies(w: &mut Walk, folder: &dyn SegmentStore) -> io::Result<()> {
    for it in super::list(folder, &FolderKey::devices())? {
        let name = it.key.as_ref().and_then(FolderKey::name);
        if let Some(p) = name.and_then(crate::conflict_names::classify_device_file)
            && it.meta.what != What::Dir
        {
            w.out.push(Entry::Foreign {
                path: it.path,
                conflict_copy: Some(p),
                content: None,
            });
        }
    }
    Ok(())
}

/// `leases/`: every file but the lease's own (module docs); a directory there is foreign.
pub(super) fn lease_files(w: &mut Walk, folder: &dyn SegmentStore) -> io::Result<()> {
    for it in super::list(folder, &FolderKey::leases())? {
        if it.meta.what == What::Dir {
            w.out.push(Entry::Foreign {
                path: it.path,
                conflict_copy: None,
                content: None,
            });
        } else {
            entry(w, folder, &it, Place::Leases);
        }
    }
    Ok(())
}

impl super::Scanner {
    /// `Interrupted` once [`super::Scanner::cancel`] is raised (checked before each segment or
    /// snapshot file).
    pub(super) fn check_cancel(&self) -> std::io::Result<()> {
        if self
            .cancel
            .as_ref()
            .is_some_and(|c| c.load(std::sync::atomic::Ordering::SeqCst))
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Interrupted,
                "the scan was cancelled",
            ));
        }
        Ok(())
    }
}
