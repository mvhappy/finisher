//! Classification of one file (see the module docs of `scan`).

use std::fs;
use std::io;
use std::path::Path;
use std::sync::Arc;

use super::{Cached, Entry, ForeignContent, NotArrivedWhy, Place, SEGMENT_CAP, SNAPSHOT_CAP, Walk};
use crate::conflict_names::{Provider, classify, is_lease_name};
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

fn read(path: &Path) -> Read {
    super::note_read();
    if super::hooked_locked(path) {
        return Read::Transient;
    }
    match fsio::read_uncached(path) {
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

/// Classifies `path` and pushes its entry (or none, for litter and vanished files).
pub(super) fn entry(w: &mut Walk, path: &Path, meta: &fs::Metadata, place: Place) {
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
    if !meta.is_file() {
        return foreign(w);
    }
    // Legacy iCloud stub `.<name>.icloud`; then real placeholders, from the directory
    // entry's metadata (on Windows `fs::metadata` would open the file).
    if (name.starts_with('.') && name.ends_with(".icloud"))
        || super::hooked_placeholder(path)
        || fsio::is_placeholder(path, meta)
    {
        return not_arrived(w, NotArrivedWhy::Placeholder);
    }
    match place {
        Place::Root => {
            if !is_lease_name(name) {
                let decode = name.contains(".fseg") || name.contains(".fsnap");
                foreign_file(w, path, name, meta, decode, None);
            }
        }
        Place::Loose => foreign_file(w, path, name, meta, true, None),
        Place::Conflicted(p) => foreign_file(w, path, name, meta, true, Some(p)),
        Place::Seg(branch) if SegmentName::parse(name).is_some() => {
            canonical(w, path, name, branch, true, meta);
        }
        Place::Snap(branch) if SnapName::parse(name).is_some() => {
            canonical(w, path, name, branch, false, meta);
        }
        Place::Seg(_) | Place::Snap(_) => foreign_file(w, path, name, meta, true, None),
        Place::Compaction => match ManifestName::parse(name) {
            Some(name) => w.out.push(Entry::Manifest {
                path: path.to_path_buf(),
                name,
            }),
            None => foreign_file(w, path, name, meta, false, None),
        },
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
fn foreign_file(
    w: &mut Walk,
    path: &Path,
    name: &str,
    meta: &fs::Metadata,
    decode: bool,
    copy_of: Option<Provider>,
) {
    let decode = decode && meta.len() <= SEGMENT_CAP;
    if decode
        && let Some(c) = w.old.remove(path)
        && c.hit(path, meta)
    {
        w.out.push(c.entry.clone());
        w.new.insert(path.to_path_buf(), c);
        return;
    }
    let content = if decode {
        match read(path) {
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
    if verified && let Ok(modified) = meta.modified() {
        w.new.insert(
            path.to_path_buf(),
            Cached {
                len: meta.len(),
                modified,
                id: file_identity(path, meta),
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
fn canonical(w: &mut Walk, path: &Path, name: &str, branch: &str, seg: bool, meta: &fs::Metadata) {
    let modified = meta.modified().ok();
    let damaged = |reason: String| Entry::Damaged {
        path: path.to_path_buf(),
        reason,
        len: meta.len(),
        modified,
    };
    if meta.len() > if seg { SEGMENT_CAP } else { SNAPSHOT_CAP } {
        return w.out.push(damaged("too large".into()));
    }
    if let Some(c) = w.old.remove(path)
        && c.hit(path, meta)
    {
        w.out.push(c.entry.clone());
        w.new.insert(path.to_path_buf(), c);
        return;
    }
    let bytes = match read(path) {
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
                len: meta.len(),
                modified,
                id: file_identity(path, meta),
                entry: e.clone(),
            },
        );
    }
    w.out.push(e);
}

impl Cached {
    /// The cached entry, if `meta` (this listing's) still describes the cached file at
    /// `path`.
    fn hit(&self, path: &Path, meta: &fs::Metadata) -> bool {
        self.len == meta.len()
            && meta.modified().is_ok_and(|m| m == self.modified)
            && self.id == file_identity(path, meta)
    }
}

/// The file's identity: device and inode on Unix (from the listing's metadata, no extra
/// call); on Windows the volume serial number and file id
/// (`crate::identity::file_identity`; the listing carries no file id, and a creation time
/// survives NTFS tunnelling and `ReplaceFile`). `None`: unknown, which matches only `None`.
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
pub(super) fn conflicted_dir(w: &mut Walk, dir: &Path, p: Provider) {
    let Ok(files) = super::list(dir) else {
        return;
    };
    let before = w.out.len();
    for (path, meta) in files {
        if !meta.is_dir() {
            entry(w, &path, &meta, Place::Conflicted(p));
        }
    }
    if crate::reserved::no_links(dir).is_err() {
        w.out.truncate(before);
        w.new.retain(|k, _| !k.starts_with(dir));
    }
}
