//! The unix opener: each directory segment by `openat(O_NOFOLLOW | O_DIRECTORY)` from the
//! previous one's descriptor (Linux `O_PATH`, macOS `O_SEARCH`: a segment needs only search
//! permission), so
//! no segment can be a link and no ancestor can be swapped under the walk; the file is
//! `fstatat(AT_SYMLINK_NOFOLLOW)`-checked before it is opened (a FIFO or device is never
//! opened), then opened `O_NOFOLLOW | O_NONBLOCK` and checked again on its descriptor.

use std::ffi::{CStr, CString, OsStr};
use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path};

use libc::c_int;

use super::{Mode, Opened, Plan, copy_exact, temp_name};
use crate::checks::{Facts, Fail, Kind, Reason, check_file};

/// Where a checked file is: its parent's descriptor (from the walk) and its name.
pub(crate) struct Anchor {
    parent: OwnedFd,
    name: CString,
}

#[cfg(any(target_os = "linux", target_os = "android"))]
const DIR_FLAGS: c_int = libc::O_PATH | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC;
// macOS: `O_SEARCH` (`O_EXEC | O_DIRECTORY`), the equivalent of `O_PATH` for a directory: it
// needs search permission only, so under the `worker` sandbox (Seatbelt, which grants a job's
// `in/` and `out/`, not their parents' listings) the walk reaches the job's files (plan 7C
// Task 8).
#[cfg(target_os = "macos")]
const DIR_FLAGS: c_int = libc::O_SEARCH | libc::O_NOFOLLOW | libc::O_CLOEXEC;
#[cfg(not(any(target_os = "linux", target_os = "android", target_os = "macos")))]
const DIR_FLAGS: c_int = libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC;

fn cname(s: &OsStr) -> Result<CString, Fail> {
    CString::new(s.as_bytes()).map_err(|_| Fail::new(Reason::BadName, "the path has a NUL byte"))
}

fn retry<T>(mut f: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    loop {
        match f() {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            r => return r,
        }
    }
}

fn openat(dir: RawFd, name: &CStr, flags: c_int, mode: libc::mode_t) -> io::Result<OwnedFd> {
    retry(|| {
        // SAFETY: a valid C string; `mode` is read only with `O_CREAT`.
        let fd = unsafe { libc::openat(dir, name.as_ptr(), flags, libc::c_uint::from(mode)) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `openat` returned a new descriptor that we own.
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    })
}

fn stat_nofollow(dir: RawFd, name: &CStr) -> io::Result<libc::stat> {
    // SAFETY: `stat` is plain data, filled by the call.
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: valid descriptor, C string and out pointer.
    let r = unsafe { libc::fstatat(dir, name.as_ptr(), &mut st, libc::AT_SYMLINK_NOFOLLOW) };
    if r < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(st)
    }
}

fn stat_fd(fd: RawFd) -> io::Result<libc::stat> {
    // SAFETY: as above.
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: valid descriptor and out pointer.
    let r = unsafe { libc::fstat(fd, &mut st) };
    if r < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(st)
    }
}

fn facts_of(st: &libc::stat) -> Facts {
    let kind = match st.st_mode & libc::S_IFMT {
        libc::S_IFREG => Kind::File,
        libc::S_IFDIR => Kind::Dir,
        libc::S_IFLNK => Kind::Link,
        _ => Kind::Other,
    };
    #[allow(clippy::unnecessary_cast, clippy::useless_conversion)]
    Facts {
        kind,
        nlink: st.st_nlink as u64,
        size: u64::try_from(st.st_size).unwrap_or(0),
        id: (st.st_dev as u64, st.st_ino as u64),
    }
}

fn unlinkat(dir: RawFd, name: &CStr) {
    // SAFETY: valid descriptor and C string. Best effort: the caller is already failing.
    unsafe { libc::unlinkat(dir, name.as_ptr(), 0) };
}

fn renameat(from_dir: RawFd, from: &CStr, to_dir: RawFd, to: &CStr) -> io::Result<()> {
    retry(|| {
        // SAFETY: valid descriptors and C strings.
        let r = unsafe { libc::renameat(from_dir, from.as_ptr(), to_dir, to.as_ptr()) };
        if r < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    })
}

/// Why a segment or the file could not be opened: a link (`ELOOP`; `ENOTDIR` for a link
/// opened with `O_DIRECTORY`; `EMLINK` on the BSDs) is `Link`, a non-directory segment
/// `NotRegular`, a missing one `Missing`.
fn open_error(dir: RawFd, name: &CStr, e: io::Error) -> Fail {
    let errno = e.raw_os_error();
    if matches!(
        errno,
        Some(libc::ELOOP) | Some(libc::ENOTDIR) | Some(libc::EMLINK)
    ) {
        let shown = name.to_string_lossy();
        return match stat_nofollow(dir, name).map(|st| facts_of(&st).kind) {
            Ok(Kind::Link) => Fail::new(
                Reason::Link,
                format!("the path segment `{shown}` is a link"),
            ),
            Ok(Kind::Dir) | Err(_) => Fail::io(e),
            Ok(_) => Fail::new(
                Reason::NotRegular,
                format!("the path segment `{shown}` is not a directory"),
            ),
        };
    }
    Fail::io(e)
}

/// Opens every directory of `path` without following a link; answers the parent's
/// descriptor and the file's name. `path` is absolute without `.`/`..` (`check_path`).
fn walk(path: &Path) -> Result<(OwnedFd, CString), Fail> {
    let mut segments: Vec<&OsStr> = path
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s),
            _ => None,
        })
        .collect();
    let name = segments
        .pop()
        .ok_or_else(|| Fail::new(Reason::NotRegular, "the path is a root"))?;
    let mut cur = openat(libc::AT_FDCWD, c"/", DIR_FLAGS, 0).map_err(Fail::io)?;
    for s in segments {
        let cn = cname(s)?;
        cur = openat(cur.as_raw_fd(), &cn, DIR_FLAGS, 0)
            .map_err(|e| open_error(cur.as_raw_fd(), &cn, e))?;
    }
    Ok((cur, cname(name)?))
}

pub(crate) fn open(path: &Path, mode: Mode) -> Result<Opened, Fail> {
    let (parent, name) = walk(path)?;
    let pfd = parent.as_raw_fd();
    // Before opening: a link, FIFO, socket or device is refused without an `open` (which
    // could block on a FIFO or have a device's side effects).
    let before = facts_of(&stat_nofollow(pfd, &name).map_err(Fail::io)?);
    if before.kind != Kind::File {
        check_file(&before, u64::MAX)?;
    }
    let access = match mode {
        Mode::Read | Mode::Commit => libc::O_RDONLY,
        Mode::ReadWrite => libc::O_RDWR,
    };
    let flags = access | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_NOCTTY | libc::O_CLOEXEC;
    let fd = openat(pfd, &name, flags, 0).map_err(|e| open_error(pfd, &name, e))?;
    let facts = facts_of(&stat_fd(fd.as_raw_fd()).map_err(Fail::io)?);
    if facts.kind != Kind::File {
        check_file(&facts, u64::MAX)?;
    }
    if facts.id != before.id {
        return Err(Fail::new(
            Reason::Changed,
            "the file was replaced while it was opened",
        ));
    }
    // SAFETY: plain `fcntl` calls on our own descriptor.
    unsafe {
        let fl = libc::fcntl(fd.as_raw_fd(), libc::F_GETFL);
        if fl >= 0 {
            libc::fcntl(fd.as_raw_fd(), libc::F_SETFL, fl & !libc::O_NONBLOCK);
        }
    }
    Ok(Opened {
        file: File::from(fd),
        facts,
        anchor: Anchor { parent, name },
    })
}

pub(crate) fn create(path: &Path) -> Result<Opened, Fail> {
    let (parent, name) = walk(path)?;
    let flags = libc::O_RDWR | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC;
    let fd = openat(parent.as_raw_fd(), &name, flags, 0o600).map_err(Fail::io)?;
    let facts = facts_of(&stat_fd(fd.as_raw_fd()).map_err(Fail::io)?);
    Ok(Opened {
        file: File::from(fd),
        facts,
        anchor: Anchor { parent, name },
    })
}

/// Makes the directory `path` names (mode 0700) below a no-follow walk; one already there is
/// kept when it is a real directory (a retried attempt's), refused when it is a link or not a
/// directory.
pub(crate) fn create_dir(path: &Path) -> Result<(), Fail> {
    let (parent, name) = walk(path)?;
    // SAFETY: a valid directory descriptor and C string.
    let r = unsafe { libc::mkdirat(parent.as_raw_fd(), name.as_ptr(), 0o700) };
    if r < 0 {
        let e = io::Error::last_os_error();
        if e.raw_os_error() != Some(libc::EEXIST) {
            return Err(Fail::io(e));
        }
    }
    match facts_of(&stat_nofollow(parent.as_raw_fd(), &name).map_err(Fail::io)?).kind {
        Kind::Dir => Ok(()),
        Kind::Link => Err(Fail::new(Reason::Link, "the directory is a link")),
        _ => Err(Fail::new(Reason::NotRegular, "the path is not a directory")),
    }
}

/// Unlinks the entry `path` names (a file or a link, never followed), below a no-follow walk.
pub(crate) fn remove(path: &Path) -> Result<(), Fail> {
    let (parent, name) = walk(path)?;
    // SAFETY: valid descriptor and C string.
    let r = unsafe { libc::unlinkat(parent.as_raw_fd(), name.as_ptr(), 0) };
    if r < 0 {
        return Err(Fail::io(io::Error::last_os_error()));
    }
    Ok(())
}

/// Renames the entry `from` names to `to_name` in the same directory, both below one
/// no-follow walk (`renameat` on the directory's descriptor).
pub(crate) fn rename_within(from: &Path, to_name: &OsStr) -> Result<(), Fail> {
    let (parent, name) = walk(from)?;
    let to = cname(to_name)?;
    renameat(parent.as_raw_fd(), &name, parent.as_raw_fd(), &to).map_err(Fail::io)?;
    sync_dir(&parent);
    Ok(())
}

pub(crate) fn facts(file: &File) -> Result<Facts, Fail> {
    stat_fd(file.as_raw_fd())
        .map(|st| facts_of(&st))
        .map_err(Fail::io)
}

/// The destination's directory, opened following links: it is the host's own (the cache, a
/// project folder), not a job's.
fn open_dest_dir(to: &Path) -> Result<(OwnedFd, CString, &OsStr), Fail> {
    let (Some(dir), Some(name)) = (to.parent(), to.file_name()) else {
        return Err(Fail::new(
            Reason::NotAbsolute,
            "the destination needs a directory and a name",
        ));
    };
    let cdir = cname(dir.as_os_str())?;
    let fd = openat(
        libc::AT_FDCWD,
        &cdir,
        libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
        0,
    )
    .map_err(Fail::io)?;
    Ok((fd, cname(name)?, name))
}

fn sync_dir(dir: &OwnedFd) {
    // SAFETY: our own descriptors. Best effort: not every filesystem syncs directories. A walk's
    // descriptor (`O_PATH`, `O_SEARCH`) cannot be synced (`EBADF`): the directory is reopened
    // for reading through it, which a process allowed to list it can do.
    unsafe {
        if libc::fsync(dir.as_raw_fd()) == 0 {
            return;
        }
        let fd = libc::openat(
            dir.as_raw_fd(),
            c".".as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
        );
        if fd >= 0 {
            libc::fsync(fd);
            libc::close(fd);
        }
    }
}

pub(crate) fn commit(src: &Opened, to: &Path, cap: u64, plan: &Plan) -> Result<(), Fail> {
    let (dir, name, os_name) = open_dest_dir(to)?;
    if !plan.copy {
        if let Some(mode) = plan.mode {
            fchmod(&src.file, mode)?;
        }
        src.file.sync_all().map_err(Fail::io)?;
        let pfd = src.anchor.parent.as_raw_fd();
        let moved = if plan.replace {
            renameat(pfd, &src.anchor.name, dir.as_raw_fd(), &name)
        } else {
            rename_no_replace(pfd, &src.anchor.name, dir.as_raw_fd(), &name)
        };
        match moved {
            Ok(()) => return arrived(src, &dir, &name, cap),
            Err(e) if e.raw_os_error() == Some(libc::EXDEV) => {}
            Err(e) => return Err(rename_fail(e)),
        }
    }
    copy_across(src, &dir, &name, os_name, plan)
}

/// A failed final rename: `Exists` for a destination a no-replace rename found, else the OS's.
fn rename_fail(e: io::Error) -> Fail {
    if e.raw_os_error() == Some(libc::EEXIST) {
        return Fail::new(
            Reason::Exists,
            "the destination exists and the commit does not replace it",
        );
    }
    Fail::io(e)
}

/// `0644 & !umask`: the mode a public file lands with (Decision 16). Linux reads the umask from
/// `/proc/self/status`; elsewhere (or without `/proc`) it is read by setting and restoring it
/// under a lock, which a file created on another thread in between could see.
pub(crate) fn public_mode() -> Option<u32> {
    Some(0o644 & !umask())
}

fn umask() -> u32 {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    if let Some(m) = std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find_map(|l| l.strip_prefix("Umask:"))
                .and_then(|v| u32::from_str_radix(v.trim(), 8).ok())
        })
    {
        return m;
    }
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _held = LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // SAFETY: `umask` cannot fail; the old mask is put back at once.
    let old = unsafe { libc::umask(0o077) };
    // SAFETY: as above.
    unsafe { libc::umask(old) };
    #[allow(clippy::unnecessary_cast, clippy::useless_conversion)]
    u32::from(old as u16)
}

fn fchmod(file: &File, mode: u32) -> Result<(), Fail> {
    #[allow(clippy::unnecessary_cast)]
    let m = mode as libc::mode_t;
    // SAFETY: our own descriptor.
    if unsafe { libc::fchmod(file.as_raw_fd(), m) } < 0 {
        return Err(Fail::io(io::Error::last_os_error()));
    }
    Ok(())
}

/// Renames `from` to `to` unless `to` exists (`EEXIST`), atomically: `renameat2
/// (RENAME_NOREPLACE)` on Linux, `renameatx_np(RENAME_EXCL)` on macOS; where the file system or
/// the OS refuses those (`EINVAL`, `ENOSYS`, `ENOTSUP`), or under the test hook, `link` then
/// `unlink` of the source (the link fails `EEXIST` atomically). `EXDEV` across volumes, as a
/// rename's.
fn rename_no_replace(from_dir: RawFd, from: &CStr, to_dir: RawFd, to: &CStr) -> io::Result<()> {
    if !crate::hooks::link_fallback_forced() {
        match native_no_replace(from_dir, from, to_dir, to) {
            Err(e) if unsupported(&e) => {}
            other => return other,
        }
    }
    link_then_unlink(from_dir, from, to_dir, to)
}

fn unsupported(e: &io::Error) -> bool {
    matches!(
        e.raw_os_error(),
        Some(libc::EINVAL) | Some(libc::ENOSYS) | Some(libc::ENOTSUP)
    ) || e.raw_os_error() == Some(libc::EOPNOTSUPP)
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn native_no_replace(from_dir: RawFd, from: &CStr, to_dir: RawFd, to: &CStr) -> io::Result<()> {
    const RENAME_NOREPLACE: libc::c_uint = 1;
    retry(|| {
        // SAFETY: valid descriptors and C strings; the raw syscall avoids a libc wrapper that
        // an old C library may lack.
        let r = unsafe {
            libc::syscall(
                libc::SYS_renameat2,
                from_dir,
                from.as_ptr(),
                to_dir,
                to.as_ptr(),
                RENAME_NOREPLACE,
            )
        };
        if r < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    })
}

#[cfg(target_os = "macos")]
fn native_no_replace(from_dir: RawFd, from: &CStr, to_dir: RawFd, to: &CStr) -> io::Result<()> {
    retry(|| {
        // SAFETY: valid descriptors and C strings.
        let r = unsafe {
            libc::renameatx_np(
                from_dir,
                from.as_ptr(),
                to_dir,
                to.as_ptr(),
                libc::RENAME_EXCL,
            )
        };
        if r < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    })
}

#[cfg(not(any(target_os = "linux", target_os = "android", target_os = "macos")))]
fn native_no_replace(_: RawFd, _: &CStr, _: RawFd, _: &CStr) -> io::Result<()> {
    Err(io::Error::from_raw_os_error(libc::ENOSYS))
}

/// The fallback: a hard link at `to` (refused `EEXIST` if anything is there), then the source's
/// name removed. If that removal fails the new link is removed too, so the file is never left
/// with two names.
fn link_then_unlink(from_dir: RawFd, from: &CStr, to_dir: RawFd, to: &CStr) -> io::Result<()> {
    retry(|| {
        // SAFETY: valid descriptors and C strings; no flag: a link is linked, never followed.
        let r = unsafe { libc::linkat(from_dir, from.as_ptr(), to_dir, to.as_ptr(), 0) };
        if r < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    })?;
    // SAFETY: valid descriptor and C string.
    if unsafe { libc::unlinkat(from_dir, from.as_ptr(), 0) } < 0 {
        let e = io::Error::last_os_error();
        unlinkat(to_dir, to);
        return Err(e);
    }
    Ok(())
}

/// After a rename: what is at `name` must be the checked file, still one link and under the
/// cap; else it is removed and the move refused.
fn arrived(src: &Opened, dir: &OwnedFd, name: &CStr, cap: u64) -> Result<(), Fail> {
    let at = stat_nofollow(dir.as_raw_fd(), name).map(|st| facts_of(&st));
    let verdict = match at {
        Ok(f) if f.kind == Kind::File && f.id == src.facts.id => {
            facts(&src.file).and_then(|now| check_file(&now, cap))
        }
        Ok(_) => Err(Fail::new(
            Reason::Changed,
            "the file was replaced between its checks and its move",
        )),
        Err(e) => Err(Fail::io(e)),
    };
    if verdict.is_err() {
        unlinkat(dir.as_raw_fd(), name);
    }
    sync_dir(dir);
    verdict
}

/// Across volumes: a private copy (`O_EXCL` beside the destination, 0600), given the plan's mode
/// and renamed into place (over the destination, or never over one); then the source is removed
/// if it is still the checked file. A cancel, a full disk or a refused rename removes the copy.
fn copy_across(
    src: &Opened,
    dir: &OwnedFd,
    name: &CStr,
    os_name: &OsStr,
    plan: &Plan,
) -> Result<(), Fail> {
    plan.check_cancel()?;
    let tmp = cname(&temp_name(os_name))?;
    let flags = libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC;
    let fd = openat(dir.as_raw_fd(), &tmp, flags, 0o600).map_err(Fail::io)?;
    let mut out = File::from(fd);
    let dfd = dir.as_raw_fd();
    let done = copy_exact(&src.file, src.facts.size, &mut out, plan)
        .and_then(|()| plan.mode.map_or(Ok(()), |m| fchmod(&out, m)))
        .and_then(|()| {
            let moved = if plan.replace {
                renameat(dfd, &tmp, dfd, name)
            } else {
                rename_no_replace(dfd, &tmp, dfd, name)
            };
            moved.map_err(rename_fail)
        });
    if let Err(f) = done {
        unlinkat(dfd, &tmp);
        return Err(f);
    }
    sync_dir(dir);
    let pfd = src.anchor.parent.as_raw_fd();
    if stat_nofollow(pfd, &src.anchor.name).is_ok_and(|st| facts_of(&st).id == src.facts.id) {
        unlinkat(pfd, &src.anchor.name);
    }
    Ok(())
}
