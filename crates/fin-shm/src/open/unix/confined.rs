//! A confined export's folder walk on Unix (plan 6E Task 14 review; #1057):
//! - `root` itself is reached from `/` one component at a time with `DIR_FLAGS` (`O_PATH` on
//!   Linux/Android, `O_SEARCH` on macOS, `O_RDONLY | O_DIRECTORY` elsewhere; always `O_NOFOLLOW |
//!   O_CLOEXEC`), so neither a link at `root` nor a moved-and-linked ancestor of `root` is ever
//!   followed, and search-only (`0o111`) intermediate directories stay traversable.
//! - Each folder below `root` to the target's parent is opened with `DIR_FLAGS` (and created with
//!   `mkdirat` on commit when missing), so commits, idempotence reads, existence probes and
//!   restart temporary sweeps all operate strictly relative to the opened folder descriptor.
//! - A refused confined commit (its walk, say a link deeper down, or the move or copy after it)
//!   removes the folders its walk made, each relative to its parent's descriptor and only while
//!   it is still that folder (`dev`, `ino`); one it cannot remove is reported (`cleanup_failed`).

use std::ffi::{CStr, CString, OsStr, OsString};
use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, IntoRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};

use super::{DIR_FLAGS, cname, facts_of, openat, stat_fd, stat_nofollow};
use crate::checks::{Fail, Kind, Reason};
use crate::open::{Removal, is_temp_name_for};

fn escapes(message: impl Into<String>) -> Fail {
    Fail::new(Reason::Escapes, message)
}

fn step_error(pfd: RawFd, name: &CStr, shown: &OsStr, e: io::Error, missing_escapes: bool) -> Fail {
    if missing_escapes && e.raw_os_error() == Some(libc::ENOENT) {
        return escapes("the folder the commit is confined to is gone since its checks");
    }
    if e.raw_os_error() == Some(libc::ELOOP) {
        return escapes(format!(
            "the folder `{}` on the way to the destination is a link",
            shown.to_string_lossy()
        ));
    }
    let shown = shown.to_string_lossy();
    match stat_nofollow(pfd, name) {
        Ok(st) if st.st_mode & libc::S_IFMT == libc::S_IFLNK => escapes(format!(
            "the folder `{shown}` on the way to the destination is a link"
        )),
        Ok(st) if st.st_mode & libc::S_IFMT != libc::S_IFDIR => Fail::new(
            Reason::NotRegular,
            format!("`{shown}` on the way to the destination is not a folder"),
        ),
        _ => Fail::io(e),
    }
}

/// Walks from `/` to `root` without following any link at any component, using `DIR_FLAGS`
/// (search-only permission suffices on intermediate folders). With `root_id`, verifies `root`
/// still has that `(dev, ino)` (`Escapes` if missing or changed).
fn walk_root(root: &Path, root_id: Option<(u64, u64)>) -> Result<OwnedFd, Fail> {
    if !root.is_absolute() {
        return Err(Fail::new(
            Reason::NotAbsolute,
            "the confining folder must be an absolute path",
        ));
    }
    let mut cur = openat(libc::AT_FDCWD, c"/", DIR_FLAGS, 0).map_err(Fail::io)?;
    for c in root.components() {
        match c {
            Component::RootDir => {}
            Component::Normal(seg) => {
                let cn = cname(seg)?;
                cur = openat(cur.as_raw_fd(), &cn, DIR_FLAGS, 0)
                    .map_err(|e| step_error(cur.as_raw_fd(), &cn, seg, e, root_id.is_some()))?;
            }
            _ => {
                return Err(escapes("the confining folder has a `.` or `..` segment"));
            }
        }
    }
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
    Ok(cur)
}

/// A folder a confined walk made: its parent's descriptor, its name and its `(dev, ino)`.
type Made = (OwnedFd, CString, (u64, u64));

/// A confined commit (`plan.confine` is `root`): the walk to the destination's folder, then the
/// move or copy into it; a refused commit removes the folders its walk made (`unmake`).
pub(super) fn commit(
    src: &super::Opened,
    root: &Path,
    to: &Path,
    cap: u64,
    plan: &super::Plan,
) -> Result<super::Landed, Fail> {
    let (dir, name, os_name, made) = open_dest_dir(root, plan.confine_id, to)?;
    crate::hooks::run_after_confined_walk();
    super::commit_in(src, &dir, &name, os_name, cap, plan).map_err(|f| unmake(f, made))
}

/// A confined commit's destination folder: walks from `/` to `root` without following any link,
/// checks `root_id`, then walks/makes each folder below `root` to `to`'s parent with `DIR_FLAGS`
/// and `mkdirat`. Answers the folders it made too.
fn open_dest_dir<'p>(
    root: &Path,
    root_id: Option<(u64, u64)>,
    to: &'p Path,
) -> Result<(OwnedFd, CString, &'p OsStr, Vec<Made>), Fail> {
    let (Some(dir), Some(name)) = (to.parent(), to.file_name()) else {
        return Err(Fail::new(
            Reason::NotAbsolute,
            "the destination needs a directory and a name",
        ));
    };
    let rel = dir.strip_prefix(root).map_err(|_| {
        escapes("the destination is not inside the folder the commit is confined to")
    })?;
    let mut cur = walk_root(root, root_id)?;
    // The folders this walk made, each with its parent's descriptor, to remove on a refusal.
    let mut made: Vec<Made> = Vec::new();
    for c in rel.components() {
        let step = match c {
            Component::Normal(seg) => {
                cname(seg).and_then(|cn| open_or_make_dir(&cur, &cn, seg).map(|r| (r, cn)))
            }
            _ => Err(escapes(
                "the destination's folder has a `.` or `..` segment",
            )),
        };
        match step {
            Ok(((fd, was_made), cn)) => {
                let id = stat_fd(fd.as_raw_fd()).map(|st| facts_of(&st).id);
                let parent = std::mem::replace(&mut cur, fd);
                match (was_made, id) {
                    (true, Ok(id)) => made.push((parent, cn, id)),
                    (true, Err(e)) => return Err(unmake(Fail::io(e), made)),
                    (false, _) => {}
                }
            }
            Err(f) => return Err(unmake(f, made)),
        }
    }
    match cname(name) {
        Ok(cn) => Ok((cur, cn, name, made)),
        Err(f) => Err(unmake(f, made)),
    }
}

/// `f` after removing the (empty) folders a refused walk or commit made, deepest first, each
/// relative to its parent's descriptor and only while it is still the folder made (no link, the
/// same `(dev, ino)`); one that cannot be removed is reported, never removed by path.
fn unmake(f: Fail, made: Vec<Made>) -> Fail {
    if made.is_empty() {
        return f;
    }
    let mut left: Vec<String> = Vec::new();
    for (parent, name, id) in made.into_iter().rev() {
        let pfd = parent.as_raw_fd();
        let gone = match stat_nofollow(pfd, &name) {
            Ok(st) if facts_of(&st).kind == Kind::Dir && facts_of(&st).id == id => {
                // SAFETY: a valid descriptor and C string; `AT_REMOVEDIR` removes only an empty
                // folder and never follows a link at `name`.
                if unsafe { libc::unlinkat(pfd, name.as_ptr(), libc::AT_REMOVEDIR) } < 0 {
                    Err(io::Error::last_os_error().to_string())
                } else {
                    Ok(())
                }
            }
            Ok(_) => Err("no longer the folder the commit made".to_owned()),
            Err(e) => Err(e.to_string()),
        };
        if let Err(e) = gone {
            left.push(format!("`{}` ({e})", name.to_string_lossy()));
        }
    }
    if left.is_empty() {
        Fail {
            message: format!("{}; the folders made there were removed", f.message),
            ..f
        }
    } else {
        f.with_cleanup_failed(format!(
            "; folders made there could not be removed and may remain: {}",
            left.join(", ")
        ))
    }
}

/// The folder `name` of `parent`, never through a link: opened with `DIR_FLAGS`, made with
/// `mkdirat` (`0777 & !umask`) when missing. Answers `(folder, whether this call made it)`.
fn open_or_make_dir(parent: &OwnedFd, name: &CStr, shown: &OsStr) -> Result<(OwnedFd, bool), Fail> {
    let pfd = parent.as_raw_fd();
    let mut made = false;
    for _ in 0..3 {
        let e = match openat(pfd, name, DIR_FLAGS, 0) {
            Ok(fd) => return Ok((fd, made)),
            Err(e) => e,
        };
        if e.raw_os_error() == Some(libc::ENOENT) {
            // SAFETY: a valid descriptor and C string; `mkdirat` never follows a link at `name`
            // (an existing one, dangling or not, is `EEXIST`, and the open above refuses it).
            if unsafe { libc::mkdirat(pfd, name.as_ptr(), 0o777) } < 0 {
                let m = io::Error::last_os_error();
                if m.raw_os_error() != Some(libc::EEXIST) {
                    return Err(Fail::io(m));
                }
            } else {
                made = true;
            }
            continue;
        }
        return Err(step_error(pfd, name, shown, e, false));
    }
    Err(Fail::io(io::Error::from_raw_os_error(libc::ENOENT)))
}

/// Walks from `/` through `root` (verifying `root_id`) to `target`'s parent without creating any
/// directory. Returns `Ok(None)` if a subfolder below `root` does not exist yet; refuses links
/// (`Escapes`).
fn walk_existing_dir(
    root: &Path,
    root_id: Option<(u64, u64)>,
    target: &Path,
) -> Result<Option<(OwnedFd, CString)>, Fail> {
    let (Some(dir), Some(name)) = (target.parent(), target.file_name()) else {
        return Err(Fail::new(
            Reason::NotAbsolute,
            "the destination needs a directory and a name",
        ));
    };
    let rel = dir.strip_prefix(root).map_err(|_| {
        escapes("the destination is not inside the folder the commit is confined to")
    })?;
    let mut cur = walk_root(root, root_id)?;
    for c in rel.components() {
        let Component::Normal(seg) = c else {
            return Err(escapes(
                "the destination's folder has a `.` or `..` segment",
            ));
        };
        let cn = cname(seg)?;
        match openat(cur.as_raw_fd(), &cn, DIR_FLAGS, 0) {
            Ok(fd) => cur = fd,
            Err(e) if e.raw_os_error() == Some(libc::ENOENT) => return Ok(None),
            Err(e) => return Err(step_error(cur.as_raw_fd(), &cn, seg, e, false)),
        }
    }
    Ok(Some((cur, cname(name)?)))
}

/// Opens a regular file at `target` below the pinned `root` for reading without following any
/// link (`Ok(None)` when missing, or when the final entry is a link, directory or special file;
/// `Err(Escapes)` when `root` or any parent folder is a link or changed).
pub(crate) fn open_for_read(
    root: &Path,
    root_id: Option<(u64, u64)>,
    target: &Path,
) -> Result<Option<File>, Fail> {
    let Some((dir, name)) = walk_existing_dir(root, root_id, target)? else {
        return Ok(None);
    };
    let dfd = dir.as_raw_fd();
    match stat_nofollow(dfd, &name) {
        Ok(st) if facts_of(&st).kind == Kind::File => {}
        Ok(_) => return Ok(None),
        Err(e) if e.raw_os_error() == Some(libc::ENOENT) => return Ok(None),
        Err(e) => return Err(Fail::io(e)),
    }
    let flags =
        libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_NOCTTY | libc::O_CLOEXEC;
    let fd = match openat(dfd, &name, flags, 0) {
        Ok(fd) => fd,
        Err(e)
            if matches!(
                e.raw_os_error(),
                Some(libc::ENOENT) | Some(libc::ELOOP) | Some(libc::EMLINK)
            ) =>
        {
            return Ok(None);
        }
        Err(e) => return Err(Fail::io(e)),
    };
    if facts_of(&stat_fd(fd.as_raw_fd()).map_err(Fail::io)?).kind != Kind::File {
        return Ok(None);
    }
    // SAFETY: plain `fcntl` calls on our own descriptor.
    unsafe {
        let fl = libc::fcntl(fd.as_raw_fd(), libc::F_GETFL);
        if fl >= 0 {
            libc::fcntl(fd.as_raw_fd(), libc::F_SETFL, fl & !libc::O_NONBLOCK);
        }
    }
    Ok(Some(File::from(fd)))
}

/// Whether any entry exists at `target` below the pinned `root` (refuses swapped parents as
/// `Escapes`; never follows a link at the leaf).
pub(crate) fn entry_exists(
    root: &Path,
    root_id: Option<(u64, u64)>,
    target: &Path,
) -> Result<bool, Fail> {
    let Some((dir, name)) = walk_existing_dir(root, root_id, target)? else {
        return Ok(false);
    };
    match stat_nofollow(dir.as_raw_fd(), &name) {
        Ok(_) => Ok(true),
        Err(e) if e.raw_os_error() == Some(libc::ENOENT) => Ok(false),
        Err(e) => Err(Fail::io(e)),
    }
}

struct DirStream(*mut libc::DIR);
impl Drop for DirStream {
    fn drop(&mut self) {
        // SAFETY: owned DIR* returned by `fdopendir`.
        unsafe {
            libc::closedir(self.0);
        }
    }
}

/// Lists and unlinks regular commit-temporary files (`is_temp_name_for`) in `target`'s folder
/// strictly relative to a no-follow walk from `/` (and verifying `root_id` at `root` when given).
pub(crate) fn sweep_temps(
    target: &Path,
    pid: u32,
    root: Option<&Path>,
    root_id: Option<(u64, u64)>,
) -> Result<Vec<PathBuf>, Fail> {
    let (Some(dir), Some(file_name)) = (target.parent(), target.file_name()) else {
        return Ok(Vec::new());
    };
    let dir_fd = match root {
        Some(r) => match walk_existing_dir(r, root_id, target)? {
            Some((fd, _)) => fd,
            None => return Ok(Vec::new()),
        },
        None => match walk_root(dir, None) {
            Ok(fd) => fd,
            Err(f) if f.reason == Reason::Missing => return Ok(Vec::new()),
            Err(f) => return Err(f),
        },
    };
    let removed = unlink_matching(&dir_fd, &|n| is_temp_name_for(n, file_name, pid))?;
    Ok(removed.into_iter().map(|n| dir.join(n)).collect())
}

/// `commit::remove_matching_confined`: `dir` (absolute, canonical) reached from `/` one component
/// at a time without following a link or making anything (a link on the way is `Escapes`, a
/// missing folder holds nothing), then its matching regular files unlinked relative to the
/// folder's handle (`unlink_matching`). Answers the names removed.
pub(crate) fn remove_matching(
    dir: &Path,
    matches: &dyn Fn(&OsStr) -> bool,
) -> Result<Vec<OsString>, Fail> {
    let dir_fd = match walk_root(dir, None) {
        Ok(fd) => fd,
        Err(f) if f.reason == Reason::Missing => return Ok(Vec::new()),
        Err(f) => return Err(f),
    };
    crate::hooks::run_after_confined_walk();
    unlink_matching(&dir_fd, matches)
}

/// Lists the walked folder `dir_fd` (reopened by its own handle, never by path) and unlinks the
/// regular files whose names `matches`, each relative to that handle, in name order.
fn unlink_matching(
    dir_fd: &OwnedFd,
    matches: &dyn Fn(&OsStr) -> bool,
) -> Result<Vec<OsString>, Fail> {
    let rfd = openat(
        dir_fd.as_raw_fd(),
        c".",
        libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
        0,
    )
    .map_err(Fail::io)?;
    let raw = rfd.into_raw_fd();
    // SAFETY: `raw` is a valid owned directory fd; on error we close it ourselves.
    let stream = unsafe { libc::fdopendir(raw) };
    if stream.is_null() {
        let e = io::Error::last_os_error();
        // SAFETY: `fdopendir` failed so `raw` is still ours to close.
        unsafe { libc::close(raw) };
        return Err(Fail::io(e));
    }
    let stream = DirStream(stream);
    let mut found: Vec<CString> = Vec::new();
    loop {
        // SAFETY: valid owned `DIR*`; `readdir` returns null on EOF.
        let ent = unsafe { libc::readdir(stream.0) };
        if ent.is_null() {
            break;
        }
        // SAFETY: `d_name` is a NUL-terminated C string inside the returned `dirent`.
        let cname = unsafe { CStr::from_ptr((*ent).d_name.as_ptr()) };
        if matches(OsStr::from_bytes(cname.to_bytes())) {
            found.push(cname.to_owned());
        }
    }
    found.sort();
    let dfd = dir_fd.as_raw_fd();
    let mut removed = Vec::new();
    for cname in found {
        if stat_nofollow(dfd, &cname).is_ok_and(|st| facts_of(&st).kind == Kind::File) {
            // SAFETY: valid descriptor and C string; `unlinkat` never follows a link at `cname`.
            if unsafe { libc::unlinkat(dfd, cname.as_ptr(), 0) } == 0 {
                removed.push(OsStr::from_bytes(cname.to_bytes()).to_os_string());
            }
        }
    }
    Ok(removed)
}

/// `commit::remove_confined_verified`: `path`'s folder walked from `/` through `root`
/// (verifying `root_id`, nothing made), the name opened relative to that folder's handle without
/// following a link (nor blocking on a FIFO), held to a regular file of identity `id` that
/// `verify` accepts, then unlinked relative to the folder's handle while the name still holds
/// that identity. A swap of the name between the check and the unlink is a race inside the
/// walked folder only.
pub(crate) fn remove(
    root: &Path,
    root_id: Option<(u64, u64)>,
    path: &Path,
    id: (u64, u64),
    verify: &dyn Fn(&File) -> io::Result<bool>,
) -> Result<Removal, Fail> {
    let Some((dfd, name)) = walk_existing_dir(root, root_id, path)? else {
        return Ok(Removal::Gone);
    };
    let flags = libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC;
    let file = match openat(dfd.as_raw_fd(), &name, flags, 0) {
        Ok(fd) => File::from(fd),
        Err(e) if e.raw_os_error() == Some(libc::ENOENT) => return Ok(Removal::Gone),
        // A link (`ELOOP`), or what cannot be opened for reading, is not the file recorded.
        Err(e) if matches!(e.raw_os_error(), Some(libc::ELOOP) | Some(libc::ENXIO)) => {
            return Ok(Removal::Other);
        }
        Err(e) => return Err(Fail::io(e)),
    };
    let held = facts_of(&stat_fd(file.as_raw_fd()).map_err(Fail::io)?);
    if held.kind != Kind::File || held.id != id || !verify(&file).map_err(Fail::io)? {
        return Ok(Removal::Other);
    }
    match stat_nofollow(dfd.as_raw_fd(), &name) {
        Ok(st) if facts_of(&st).kind == Kind::File && facts_of(&st).id == id => {}
        Ok(_) => return Ok(Removal::Other),
        Err(e) if e.raw_os_error() == Some(libc::ENOENT) => return Ok(Removal::Gone),
        Err(e) => return Err(Fail::io(e)),
    }
    // SAFETY: a valid descriptor and C string; `unlinkat` never follows a link at `name`.
    if unsafe { libc::unlinkat(dfd.as_raw_fd(), name.as_ptr(), 0) } < 0 {
        let e = io::Error::last_os_error();
        return if e.raw_os_error() == Some(libc::ENOENT) {
            Ok(Removal::Gone)
        } else {
            Err(Fail::io(e))
        };
    }
    // The removal durable before its caller drops the record of it (#942 review round 4): a
    // failed sync is the removal's error, so the record is kept and the retry finds it gone.
    sync_folder(&dfd).map_err(Fail::io)?;
    Ok(Removal::Removed)
}

/// `fsync` of a walked folder. Its descriptor (`O_PATH`, `O_SEARCH`) cannot be synced (`EBADF`):
/// the folder is reopened for reading through it. A file system that syncs no folder (`EINVAL`,
/// `ENOTSUP`) has nothing to make durable that way, nor has a folder that cannot be opened for
/// reading (`EACCES`); any other error is returned.
fn sync_folder(dir: &OwnedFd) -> io::Result<()> {
    let sync = |fd: libc::c_int| {
        // SAFETY: a valid descriptor.
        if unsafe { libc::fsync(fd) } == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    };
    let unsupported =
        |e: &io::Error| matches!(e.raw_os_error(), Some(libc::EINVAL | libc::ENOTSUP));
    match sync(dir.as_raw_fd()) {
        Ok(()) => return Ok(()),
        Err(e) if unsupported(&e) => return Ok(()),
        Err(e) if e.raw_os_error() != Some(libc::EBADF) => return Err(e),
        Err(_) => {}
    }
    let flags = libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC;
    let reopened = match openat(dir.as_raw_fd(), c".", flags, 0) {
        Ok(fd) => fd,
        // A folder this process may write and search but not list (`0300`, #942 review round 5)
        // cannot be opened for reading, so not synced this way either: as on a file system that
        // syncs no folder, its entries' durability is the file system's own.
        Err(e) if e.raw_os_error() == Some(libc::EACCES) => return Ok(()),
        Err(e) => return Err(e),
    };
    match sync(reopened.as_raw_fd()) {
        Err(e) if unsupported(&e) => Ok(()),
        r => r,
    }
}
