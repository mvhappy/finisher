//! The listing of [`super`] (`scan_beneath`), read relative to folder handles (#668): the root
//! opened once (its identity compared), the listed folder and each folder under it reached from
//! its parent's handle without following a link (`openat(O_DIRECTORY | O_NOFOLLOW)`; Windows
//! `NtCreateFile` with the parent as `RootDirectory` and `FILE_OPEN_REPARSE_POINT`), its names
//! read from its own handle (`fdopendir` of a duplicate; Windows
//! `GetFileInformationByHandleEx(FileIdBothDirectoryInfo)`), each name examined relative to it
//! (`fstatat(AT_SYMLINK_NOFOLLOW)`; Windows the name opened as itself) and a file hashed through
//! a handle opened relative to it (`O_NOFOLLOW`; Windows as itself), only while it is still the
//! file examined. No path is looked up again from the root, so a folder swapped for a link once
//! the scan reached it never shows a name, size or time from where the link leads. At most
//! [`MAX_DEPTH`] + 1 folder handles are open at once.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use fin_core::CoreError;

use super::{Hash, Identity, Listed, MAX_DEPTH, Scan, plain, slashed};
use crate::create::{FolderId, refusal, root_handle};
use crate::open::{self, Refused};

/// What a name in a folder is, examined relative to the folder's handle without following it.
enum Kind {
    Folder,
    File(Entry),
    /// A link, reparse point, FIFO, socket or device: neither listed nor entered.
    Other,
}

/// A regular file's identity as examined.
struct Entry {
    dev: u64,
    ino: u64,
    size: u64,
    mtime_ns: i128,
    ctime_ns: i128,
}

/// Lists the regular files under `dir` (relative to the canonical `root`, plain components;
/// empty: the root) as the module docs say; `dir` missing is an empty listing. `hash_sizes`:
/// the sizes whose files are hashed. With `expect`, `root` must still be that folder.
pub fn scan_beneath(
    root: &Path,
    expect: Option<FolderId>,
    dir: &Path,
    hash_sizes: &BTreeSet<u64>,
    max: usize,
) -> Result<Scan, CoreError> {
    scan_beneath_with(
        root,
        expect,
        dir,
        &Hash::Sizes(hash_sizes.clone()),
        max,
        MAX_DEPTH,
    )
}

/// A folder still to read: open already (the listed one), or a name in an open folder.
enum Next {
    Open(File),
    In(Rc<File>, OsString),
}

/// [`scan_beneath`], hashing what `hash` says and entering at most `depth` levels of folders
/// (`1`: `dir`'s own files only; at most [`MAX_DEPTH`]).
pub fn scan_beneath_with(
    root: &Path,
    expect: Option<FolderId>,
    dir: &Path,
    hash: &Hash,
    max: usize,
    depth: usize,
) -> Result<Scan, CoreError> {
    let max_depth = depth.clamp(1, MAX_DEPTH);
    let refuse = |r: Refused| refusal(r, root, &root.join(dir));
    if !plain(dir) {
        return Err(refuse(Refused::Outside("outsideRoot")));
    }
    // The root as recorded, and the folder reached through plain folders only.
    let handle = root_handle(root, expect).map_err(refuse)?;
    let top = match open::folder_beneath(handle, dir) {
        Ok(f) => f,
        Err(Refused::Io(e)) if e.kind() == io::ErrorKind::NotFound => return Ok(Scan::default()),
        Err(r) => return Err(refuse(r)),
    };
    let mut out = Scan::default();
    let mut stack: Vec<(Next, PathBuf, usize)> = vec![(Next::Open(top), dir.to_path_buf(), 0)];
    while let Some((next, rel, depth)) = stack.pop() {
        let folder = match next {
            Next::Open(f) => f,
            // A folder that became a link (or anything else) since it was examined: skipped.
            Next::In(parent, name) => {
                match parent
                    .try_clone()
                    .map_err(Refused::Io)
                    .and_then(|p| open::folder_beneath(p, Path::new(&name)))
                {
                    Ok(f) => f,
                    Err(_) => continue,
                }
            }
        };
        #[cfg(test)]
        super::tests::before_read(&rel);
        let Ok(mut names) = sys::names(&folder) else {
            continue;
        };
        names.sort();
        let folder = Rc::new(folder);
        // Files in name order, then each folder's (depth first, in name order).
        let mut folders = Vec::new();
        for name in names {
            let child = rel.join(&name);
            let e = match sys::kind(&folder, &name) {
                Ok(Kind::File(e)) => e,
                Ok(Kind::Folder) => {
                    if depth + 1 < max_depth {
                        folders.push((Next::In(Rc::clone(&folder), name), child, depth + 1));
                    }
                    continue;
                }
                Ok(Kind::Other) | Err(_) => continue,
            };
            let Some(path) = slashed(&child) else {
                continue;
            };
            if out.files.len() >= max {
                out.truncated = true;
                return Ok(out);
            }
            let blake3 = if hash.wants(&path, e.size) {
                sys::hash(&folder, &name, &e).ok().flatten()
            } else {
                None
            };
            out.files.push(Listed {
                id: Identity {
                    path,
                    dev: e.dev.to_string(),
                    ino: e.ino.to_string(),
                    size: e.size,
                    mtime_ns: e.mtime_ns.to_string(),
                    ctime_ns: e.ctime_ns.to_string(),
                },
                blake3,
            });
        }
        stack.extend(folders.into_iter().rev());
    }
    Ok(out)
}

/// The BLAKE3 of what `file` holds.
fn blake3_of(file: File) -> io::Result<String> {
    let mut h = blake3::Hasher::new();
    h.update_reader(file)?;
    Ok(h.finalize().to_hex().to_string())
}

#[cfg(unix)]
mod sys {
    use std::ffi::{CStr, CString, OsStr, OsString};
    use std::fs::File;
    use std::io;
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::unix::ffi::{OsStrExt, OsStringExt};

    use super::{Entry, Kind, blake3_of};

    fn c_name(name: &OsStr) -> io::Result<CString> {
        CString::new(name.as_bytes()).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))
    }

    /// The names in the folder `dir` holds (`.` and `..` left out), read from a duplicate of its
    /// descriptor (`fdopendir` takes the one it is given).
    pub(super) fn names(dir: &File) -> io::Result<Vec<OsString>> {
        // SAFETY: a live fd; F_DUPFD_CLOEXEC answers a new descriptor or -1.
        let fd = unsafe { libc::fcntl(dir.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 0) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `fd` is ours; on success the stream owns it and `closedir` closes it.
        let d = unsafe { libc::fdopendir(fd) };
        if d.is_null() {
            let e = io::Error::last_os_error();
            // SAFETY: `fd` is still ours when fdopendir fails.
            unsafe { libc::close(fd) };
            return Err(e);
        }
        let mut out = Vec::new();
        // SAFETY: `d` is a live stream until `closedir`; each entry's name is NUL-terminated
        // and copied before the next `readdir`.
        unsafe {
            libc::rewinddir(d);
            loop {
                let ent = libc::readdir(d);
                if ent.is_null() {
                    break;
                }
                let name = CStr::from_ptr((*ent).d_name.as_ptr()).to_bytes();
                if name != b"." && name != b".." {
                    out.push(OsString::from_vec(name.to_vec()));
                }
            }
            libc::closedir(d);
        }
        Ok(out)
    }

    fn stat_at(dir: &File, c: &CStr) -> io::Result<libc::stat> {
        // SAFETY: an all-zero `stat` is valid; it is only written by the call.
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        // SAFETY: valid fd, NUL-terminated name and a `stat` to fill.
        if unsafe {
            libc::fstatat(
                dir.as_raw_fd(),
                c.as_ptr(),
                &mut st,
                libc::AT_SYMLINK_NOFOLLOW,
            )
        } < 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(st)
    }

    #[allow(clippy::unnecessary_cast)] // `dev_t`/`ino_t`/`off_t` widths differ between platforms
    fn entry(st: &libc::stat) -> Entry {
        Entry {
            dev: st.st_dev as u64,
            ino: st.st_ino as u64,
            size: st.st_size as u64,
            mtime_ns: i128::from(st.st_mtime) * 1_000_000_000 + i128::from(st.st_mtime_nsec),
            ctime_ns: i128::from(st.st_ctime) * 1_000_000_000 + i128::from(st.st_ctime_nsec),
        }
    }

    /// `fstatat(AT_SYMLINK_NOFOLLOW)` of `name` relative to `dir`.
    pub(super) fn kind(dir: &File, name: &OsStr) -> io::Result<Kind> {
        let st = stat_at(dir, &c_name(name)?)?;
        Ok(match st.st_mode & libc::S_IFMT {
            libc::S_IFDIR => Kind::Folder,
            libc::S_IFREG => Kind::File(entry(&st)),
            _ => Kind::Other,
        })
    }

    /// `name` opened relative to `dir` without following a link (never blocking on a FIFO
    /// swapped in), hashed only while it is the regular file `want` examined.
    pub(super) fn hash(dir: &File, name: &OsStr, want: &Entry) -> io::Result<Option<String>> {
        let c = c_name(name)?;
        let flags =
            libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_NOCTTY | libc::O_CLOEXEC;
        // SAFETY: valid fd and NUL-terminated name.
        let fd = unsafe { libc::openat(dir.as_raw_fd(), c.as_ptr(), flags) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: openat returned a new descriptor that nothing else owns.
        let file = unsafe { File::from_raw_fd(fd) };
        // SAFETY: an all-zero `stat` is valid; it is only written by the call.
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        // SAFETY: a live fd and a `stat` to fill.
        if unsafe { libc::fstat(file.as_raw_fd(), &mut st) } < 0 {
            return Err(io::Error::last_os_error());
        }
        let got = entry(&st);
        if st.st_mode & libc::S_IFMT != libc::S_IFREG || got.dev != want.dev || got.ino != want.ino
        {
            return Ok(None);
        }
        // A regular file reads the same with `O_NONBLOCK` set.
        blake3_of(file).map(Some)
    }
}

#[cfg(windows)]
mod sys {
    use std::ffi::{OsStr, OsString};
    use std::fs::File;
    use std::io;
    use std::os::windows::ffi::OsStringExt;
    use std::os::windows::fs::MetadataExt;
    use std::os::windows::io::AsRawHandle;

    use windows_sys::Wdk::Storage::FileSystem::{
        FILE_NON_DIRECTORY_FILE, FILE_OPEN_FOR_BACKUP_INTENT,
    };
    use windows_sys::Win32::Foundation::ERROR_NO_MORE_FILES;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_GENERIC_READ,
        FILE_ID_BOTH_DIR_INFO, FILE_READ_ATTRIBUTES, FileIdBothDirectoryInfo,
        FileIdBothDirectoryRestartInfo, GetFileInformationByHandleEx, SYNCHRONIZE,
    };

    use super::{Entry, Kind, blake3_of};
    use crate::create::folder_id;

    /// 100 ns ticks from 1601 to 1970.
    const EPOCH_TICKS: i128 = 116_444_736_000_000_000;

    /// The names in the folder `dir` holds (`.` and `..` left out), read from its handle.
    pub(super) fn names(dir: &File) -> io::Result<Vec<OsString>> {
        let mut buf = vec![0u64; 8 * 1024];
        let mut class = FileIdBothDirectoryRestartInfo;
        let mut out = Vec::new();
        loop {
            // SAFETY: a live folder handle and a buffer of the size given.
            let ok = unsafe {
                GetFileInformationByHandleEx(
                    dir.as_raw_handle(),
                    class,
                    buf.as_mut_ptr().cast(),
                    (buf.len() * 8) as u32,
                )
            };
            if ok == 0 {
                let e = io::Error::last_os_error();
                if e.raw_os_error() == Some(ERROR_NO_MORE_FILES as i32) {
                    return Ok(out);
                }
                return Err(e);
            }
            class = FileIdBothDirectoryInfo;
            let base = buf.as_ptr().cast::<u8>();
            let mut at = 0usize;
            loop {
                // SAFETY: `at` is an entry's offset inside the filled buffer (the system's
                // `NextEntryOffset` chain); each entry is 8-byte aligned and its name is
                // `FileNameLength` bytes from `FileName`, inside the buffer too.
                let (next, name) = unsafe {
                    let info = base.add(at).cast::<FILE_ID_BOTH_DIR_INFO>();
                    let len = (*info).FileNameLength as usize / 2;
                    let ptr = base
                        .add(at + std::mem::offset_of!(FILE_ID_BOTH_DIR_INFO, FileName))
                        .cast::<u16>();
                    (
                        (*info).NextEntryOffset as usize,
                        std::slice::from_raw_parts(ptr, len).to_vec(),
                    )
                };
                if name != [0x2E] && name != [0x2E, 0x2E] {
                    out.push(OsString::from_wide(&name));
                }
                if next == 0 {
                    break;
                }
                at += next;
            }
        }
    }

    /// `name` opened as itself relative to `dir` (`open::entry_in`, a folder too), examined on
    /// the handle.
    pub(super) fn kind(dir: &File, name: &OsStr) -> io::Result<Kind> {
        let f = crate::open::entry_in(
            dir,
            name,
            FILE_READ_ATTRIBUTES | SYNCHRONIZE,
            FILE_OPEN_FOR_BACKUP_INTENT,
        )?;
        let m = f.metadata()?;
        let attrs = m.file_attributes();
        if attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Ok(Kind::Other);
        }
        if attrs & FILE_ATTRIBUTE_DIRECTORY != 0 {
            return Ok(Kind::Folder);
        }
        let id = folder_id(&f)?;
        Ok(Kind::File(Entry {
            dev: id.dev,
            ino: id.ino,
            size: m.file_size(),
            mtime_ns: (i128::from(m.last_write_time()) - EPOCH_TICKS) * 100,
            ctime_ns: super::super::sys::change_time(&f)?,
        }))
    }

    /// `name` opened as itself relative to `dir` for reading, hashed only while it is the file
    /// `want` examined.
    pub(super) fn hash(dir: &File, name: &OsStr, want: &Entry) -> io::Result<Option<String>> {
        let f = crate::open::entry_in(dir, name, FILE_GENERIC_READ, FILE_NON_DIRECTORY_FILE)?;
        let attrs = f.metadata()?.file_attributes();
        let id = folder_id(&f)?;
        if attrs & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY) != 0
            || id.dev & 0xFFFF_FFFF != want.dev & 0xFFFF_FFFF
            || id.ino != want.ino
        {
            return Ok(None);
        }
        blake3_of(f).map(Some)
    }
}
