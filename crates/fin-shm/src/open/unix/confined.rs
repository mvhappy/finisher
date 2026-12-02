//! A confined commit's destination folder (plan 6E Task 14 review: an agent's export), reached
//! from the confining root's handle one component at a time without following a link; the commit
//! then moves the file relative to the folder handle answered (`super::commit`).

use std::ffi::{CStr, CString, OsStr};
use std::io;
use std::os::fd::{AsRawFd, OwnedFd};
use std::path::{Component, Path};

use libc::c_int;

use super::{DIR_FLAGS, cname, facts_of, openat, stat_fd, stat_nofollow};
use crate::checks::{Fail, Kind, Reason};

fn escapes(message: impl Into<String>) -> Fail {
    Fail::new(Reason::Escapes, message)
}

/// A confined commit's destination folder (plan 6E Task 14 review): `root` opened once, then
/// each folder from it to `to`'s, opened `O_NOFOLLOW | O_DIRECTORY` relative to the one before
/// (made with `mkdirat` when missing), so the folder handle answered is inside `root` however
/// the names were swapped meanwhile; a link on the way (live or dangling) is `Escapes`, and so
/// is a destination that is not below `root` or names a `.`/`..` segment. `root` itself is
/// opened `O_NOFOLLOW`, and, with `root_id`, must be the folder of that `(dev, ino)`: the one
/// the caller's checks saw (`Escapes` otherwise).
pub(super) fn open_dest_dir<'p>(
    root: &Path,
    root_id: Option<(u64, u64)>,
    to: &'p Path,
) -> Result<(OwnedFd, CString, &'p OsStr), Fail> {
    let (Some(dir), Some(name)) = (to.parent(), to.file_name()) else {
        return Err(Fail::new(
            Reason::NotAbsolute,
            "the destination needs a directory and a name",
        ));
    };
    let cur = walk(root, root_id, dir, true)?
        .ok_or_else(|| Fail::io(io::Error::from_raw_os_error(libc::ENOENT)))?;
    Ok((cur, cname(name)?, name))
}

/// `dir` (below `root`) reached from `root`'s handle as [`open_dest_dir`] reaches it, making a
/// missing folder only with `make` (without: `None`).
fn walk(
    root: &Path,
    root_id: Option<(u64, u64)>,
    dir: &Path,
    make: bool,
) -> Result<Option<OwnedFd>, Fail> {
    let rel = dir.strip_prefix(root).map_err(|_| {
        escapes("the destination is not inside the folder the commit is confined to")
    })?;
    let croot = cname(root.as_os_str())?;
    // Search only (`O_PATH`, `O_SEARCH`): a folder that may be searched but not listed is passed,
    // as a path lookup passes it; the listing reopens the last folder for reading.
    let mut cur =
        openat(libc::AT_FDCWD, &croot, DIR_FLAGS, 0).map_err(|e| match e.raw_os_error() {
            Some(libc::ELOOP) => escapes("the folder the commit is confined to is a link"),
            // macOS answers a link opened `O_NOFOLLOW | O_DIRECTORY` with `ENOTDIR` too.
            Some(libc::ENOTDIR) => match std::fs::symlink_metadata(root) {
                Ok(m) if m.file_type().is_symlink() => {
                    escapes("the folder the commit is confined to is a link")
                }
                _ => Fail::new(
                    Reason::NotRegular,
                    "the folder the commit is confined to is not a folder",
                ),
            },
            _ => Fail::io(e),
        })?;
    if let Some(want) = root_id {
        let st = stat_fd(cur.as_raw_fd()).map_err(Fail::io)?;
        #[allow(clippy::unnecessary_cast, clippy::useless_conversion)]
        let got = (st.st_dev as u64, st.st_ino as u64);
        if got != want {
            return Err(escapes(
                "the folder the commit is confined to is not the one that was checked",
            ));
        }
    }
    for c in rel.components() {
        let Component::Normal(seg) = c else {
            return Err(escapes(
                "the destination's folder has a `.` or `..` segment",
            ));
        };
        match open_or_make_dir(&cur, &cname(seg)?, seg, make)? {
            Some(next) => cur = next,
            None => return Ok(None),
        }
    }
    Ok(Some(cur))
}

/// `commit::remove_confined`: `path`'s folder walked from `root` (nothing made), then the name
/// unlinked relative to that folder's handle if it is a file of identity `id`. A swap of the name
/// between the check and the unlink is a race inside the walked folder only.
pub(crate) fn remove(
    root: &Path,
    root_id: Option<(u64, u64)>,
    path: &Path,
    id: (u64, u64),
) -> Result<bool, Fail> {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(Fail::new(
            Reason::NotAbsolute,
            "the file needs a directory and a name",
        ));
    };
    let Some(dfd) = walk(root, root_id, dir, false)? else {
        return Ok(false);
    };
    let name = cname(name)?;
    match stat_nofollow(dfd.as_raw_fd(), &name) {
        Ok(st) if facts_of(&st).kind == Kind::File && facts_of(&st).id == id => {}
        Ok(_) => return Ok(false),
        Err(e) if e.raw_os_error() == Some(libc::ENOENT) => return Ok(false),
        Err(e) => return Err(Fail::io(e)),
    }
    // SAFETY: a valid descriptor and C string; `unlinkat` never follows a link at `name`.
    if unsafe { libc::unlinkat(dfd.as_raw_fd(), name.as_ptr(), 0) } < 0 {
        let e = io::Error::last_os_error();
        return if e.raw_os_error() == Some(libc::ENOENT) {
            Ok(false)
        } else {
            Err(Fail::io(e))
        };
    }
    Ok(true)
}

/// The folder `name` of `parent`, never through a link: opened `O_NOFOLLOW | O_DIRECTORY`, made
/// with `mkdirat` (`0777 & !umask`) when missing and `make` (else `None`).
fn open_or_make_dir(
    parent: &OwnedFd,
    name: &CStr,
    shown: &OsStr,
    make: bool,
) -> Result<Option<OwnedFd>, Fail> {
    const FLAGS: c_int = DIR_FLAGS;
    let pfd = parent.as_raw_fd();
    for _ in 0..3 {
        let e = match openat(pfd, name, FLAGS, 0) {
            Ok(fd) => return Ok(Some(fd)),
            Err(e) => e,
        };
        if e.raw_os_error() == Some(libc::ENOENT) && !make {
            return Ok(None);
        }
        if e.raw_os_error() == Some(libc::ENOENT) {
            // SAFETY: a valid descriptor and C string; `mkdirat` never follows a link at `name`
            // (an existing one, dangling or not, is `EEXIST`, and the open above refuses it).
            if unsafe { libc::mkdirat(pfd, name.as_ptr(), 0o777) } < 0 {
                let m = io::Error::last_os_error();
                if m.raw_os_error() != Some(libc::EEXIST) {
                    return Err(Fail::io(m));
                }
            }
            continue;
        }
        let shown = shown.to_string_lossy();
        return Err(match stat_nofollow(pfd, name) {
            Ok(st) if st.st_mode & libc::S_IFMT == libc::S_IFLNK => escapes(format!(
                "the folder `{shown}` on the way to the destination is a link"
            )),
            Ok(st) if st.st_mode & libc::S_IFMT != libc::S_IFDIR => Fail::new(
                Reason::NotRegular,
                format!("`{shown}` on the way to the destination is not a folder"),
            ),
            _ => Fail::io(e),
        });
    }
    Err(Fail::io(io::Error::from_raw_os_error(libc::ENOENT)))
}

/// `commit::remove_matching_confined`: `dir` (absolute, canonical) reached from `/` one component
/// at a time without following a link or making anything (a link on the way is `Escapes`, a
/// missing folder holds nothing), then listed and its matching regular files unlinked, all
/// relative to the folder's handle. Answers the names removed.
pub(crate) fn remove_matching(
    dir: &Path,
    matches: &dyn Fn(&OsStr) -> bool,
) -> Result<Vec<std::ffi::OsString>, Fail> {
    use std::os::unix::ffi::OsStrExt;
    let Some(dfd) = walk(Path::new("/"), None, dir, false)? else {
        return Ok(Vec::new());
    };
    crate::hooks::run_after_confined_walk();
    // A descriptor of the walked folder itself to list (`fdopendir` takes it).
    let list = openat(
        dfd.as_raw_fd(),
        c".",
        libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
        0,
    )
    .map_err(Fail::io)?;
    let raw = std::os::fd::IntoRawFd::into_raw_fd(list);
    // SAFETY: a valid directory descriptor, owned from here by the stream.
    let stream = unsafe { libc::fdopendir(raw) };
    if stream.is_null() {
        let e = io::Error::last_os_error();
        // SAFETY: the descriptor `fdopendir` did not take.
        unsafe { libc::close(raw) };
        return Err(Fail::io(e));
    }
    let mut names = Vec::new();
    loop {
        // SAFETY: a valid stream; the entry is read before the next call.
        let entry = unsafe { libc::readdir(stream) };
        if entry.is_null() {
            break;
        }
        // SAFETY: `d_name` is NUL-terminated.
        let name = unsafe { CStr::from_ptr((*entry).d_name.as_ptr()) };
        if matches(OsStr::from_bytes(name.to_bytes())) {
            names.push(name.to_owned());
        }
    }
    // SAFETY: the stream opened above, closed once.
    unsafe { libc::closedir(stream) };
    let mut removed = Vec::new();
    for name in names {
        let regular =
            stat_nofollow(dfd.as_raw_fd(), &name).is_ok_and(|st| facts_of(&st).kind == Kind::File);
        // SAFETY: a valid descriptor and C string; `unlinkat` never follows a link at `name`.
        if regular && unsafe { libc::unlinkat(dfd.as_raw_fd(), name.as_ptr(), 0) } == 0 {
            removed.push(OsStr::from_bytes(name.to_bytes()).to_os_string());
        }
    }
    Ok(removed)
}
