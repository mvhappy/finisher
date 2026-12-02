//! The staging file's Unix side (`staging.rs`): the root opened without following a link at it
//! and checked owner-only, every name below opened or made relative to its folder's descriptor,
//! never through a link, with its mode set on the handle whatever the umask.

use std::ffi::{CString, OsStr};
use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{FileExt, MetadataExt, PermissionsExt};
use std::path::Path;

use super::DATA;
use super::err::OpenErr;

/// Test hook: the next session folder made fails before its `data` is created.
#[cfg(test)]
pub(super) static FAIL_DATA_FOR_TEST: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Test hook: runs once in a create whose umask left the folder unopenable, after the folder was
/// pinned and checked, before its mode is set (Linux).
#[cfg(test)]
#[allow(clippy::type_complexity)]
pub(super) static BEFORE_CHMOD_FOR_TEST: std::sync::Mutex<Option<Box<dyn FnOnce() + Send>>> =
    std::sync::Mutex::new(None);

const DIR: libc::c_int = libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW;

fn c(name: &OsStr) -> io::Result<CString> {
    CString::new(name.as_bytes()).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))
}

fn fd(ret: libc::c_int) -> io::Result<File> {
    if ret < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `ret` is a descriptor the call just opened, owned by nobody else.
    Ok(unsafe { File::from_raw_fd(ret) })
}

fn open_at(dir: &File, name: &str, flags: libc::c_int, mode: libc::c_uint) -> io::Result<File> {
    let name = c(OsStr::new(name))?;
    // SAFETY: `dir` is an open descriptor and `name` a NUL-terminated string, both alive across
    // the call.
    fd(unsafe {
        libc::openat(
            dir.as_raw_fd(),
            name.as_ptr(),
            flags | libc::O_CLOEXEC,
            mode,
        )
    })
}

/// Unlinks `name` in `dir` (a folder with `AT_REMOVEDIR`), never following a link; a name that is
/// gone already counts as done.
fn unlink_at(dir: &File, name: &str, flags: libc::c_int) -> io::Result<()> {
    let name = c(OsStr::new(name))?;
    // SAFETY: `dir` is open and `name` NUL-terminated.
    if unsafe { libc::unlinkat(dir.as_raw_fd(), name.as_ptr(), flags) } == 0 {
        return Ok(());
    }
    let e = io::Error::last_os_error();
    if e.kind() == io::ErrorKind::NotFound {
        Ok(())
    } else {
        Err(e)
    }
}

/// What is at `name` in `dir` (not followed) when it is not a folder (`folder`) or regular
/// file: `"symlink"`, `"notAFolder"`, `"notAFile"`, `"unreadable"`; `None` when it is.
fn what_is(dir: &File, name: &str, folder: bool) -> Option<Vec<String>> {
    let cname = c(OsStr::new(name)).ok()?;
    // SAFETY: an all-zero `stat` is a valid value for `fstatat` to fill.
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: `dir` is open, `cname` NUL-terminated and `st` a valid out-pointer.
    let r = unsafe {
        libc::fstatat(
            dir.as_raw_fd(),
            cname.as_ptr(),
            &mut st,
            libc::AT_SYMLINK_NOFOLLOW,
        )
    };
    let problem = if r != 0 {
        "unreadable"
    } else {
        match st.st_mode & libc::S_IFMT {
            libc::S_IFLNK => "symlink",
            libc::S_IFDIR if folder => return None,
            libc::S_IFREG if !folder => return None,
            _ if folder => "notAFolder",
            _ => "notAFile",
        }
    };
    Some(vec![problem.into()])
}

fn unsafe_at(dir: &File, name: &str, folder: bool) -> OpenErr {
    OpenErr::Unsafe(what_is(dir, name, folder).unwrap_or_else(|| vec!["changed".into()]))
}

/// The open handle `f` is a folder (`folder`), or a regular file with one link.
fn checked(f: File, folder: bool) -> Result<File, OpenErr> {
    let m = f.metadata().map_err(|e| OpenErr::Io("inspect", e))?;
    let mut found = Vec::new();
    if (folder && !m.is_dir()) || (!folder && !m.is_file()) {
        found.push(if folder { "notAFolder" } else { "notAFile" }.to_string());
    }
    if !folder && m.nlink() != 1 {
        found.push(format!("links {}", m.nlink()));
    }
    if found.is_empty() {
        Ok(f)
    } else {
        Err(OpenErr::Unsafe(found))
    }
}

/// The staging root `dir`, a folder opened without following a link at it, this user's and
/// owner-only (no group or other bit). Trailing `/`s are dropped first (with one the kernel
/// resolves a link before `O_NOFOLLOW` applies), and a name ending in `.` or `..` is refused, as
/// that would follow one too.
pub(super) fn open_root(dir: &Path) -> Result<File, OpenErr> {
    let mut name = dir.as_os_str().as_bytes();
    while name.len() > 1 && name.ends_with(b"/") {
        name = &name[..name.len() - 1];
    }
    let last = name.rsplit(|&b| b == b'/').next().unwrap_or_default();
    if last == b"." || last == b".." {
        return Err(OpenErr::Unsafe(vec!["notCanonical".into()]));
    }
    let path = c(OsStr::from_bytes(name)).map_err(|e| OpenErr::Io("open", e))?;
    // SAFETY: `path` is a NUL-terminated string that outlives the call.
    let root = match fd(unsafe { libc::open(path.as_ptr(), DIR | libc::O_CLOEXEC) }) {
        Ok(f) => f,
        Err(e) if e.raw_os_error() == Some(libc::ENOENT) => return Err(OpenErr::Missing),
        Err(e) if matches!(e.raw_os_error(), Some(libc::ELOOP | libc::ENOTDIR)) => {
            return Err(OpenErr::Unsafe(vec!["symlink".into()]));
        }
        Err(e) => return Err(OpenErr::Io("open", e)),
    };
    let m = root.metadata().map_err(|e| OpenErr::Io("inspect", e))?;
    let mut found = Vec::new();
    // SAFETY: geteuid has no preconditions and cannot fail.
    if m.uid() != unsafe { libc::geteuid() } {
        found.push(format!("owner uid {}", m.uid()));
    }
    if m.mode() & 0o077 != 0 {
        found.push(format!("mode {:04o}", m.mode() & 0o7777));
    }
    if found.is_empty() {
        Ok(root)
    } else {
        Err(OpenErr::Unsafe(found))
    }
}

/// Opens the folder `session` just made in `root` and gives it mode 0700 on the handle. A umask
/// that took the owner's own bits leaves it unopenable for reading: then [`unopenable_folder`].
fn made_folder(root: &File, session: &str) -> Result<File, OpenErr> {
    let folder = match open_at(root, session, DIR, 0) {
        Ok(f) => f,
        Err(e) if e.raw_os_error() == Some(libc::EACCES) => unopenable_folder(root, session)?,
        Err(_) => return Err(unsafe_at(root, session, true)),
    };
    folder
        .set_permissions(std::fs::Permissions::from_mode(0o700))
        .map_err(|e| OpenErr::Io("create", e))?;
    checked(folder, true)
}

/// Linux: the folder is pinned by an `O_PATH` handle (no read right needed, a link at the name
/// refused), checked as this user's folder, made 0700 through that handle (`/proc/self/fd`), and
/// reopened readable through it too, so a link swapped in at the name is never followed.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn unopenable_folder(root: &File, session: &str) -> Result<File, OpenErr> {
    // SAFETY: geteuid has no preconditions and cannot fail.
    let me = unsafe { libc::geteuid() };
    let own = |f: &File| -> Result<(u64, u64), OpenErr> {
        let m = f.metadata().map_err(|e| OpenErr::Io("inspect", e))?;
        if !m.is_dir() || m.uid() != me {
            return Err(OpenErr::Unsafe(vec!["changed".into()]));
        }
        Ok((m.dev(), m.ino()))
    };
    let pinned = open_at(root, session, libc::O_PATH | DIR, 0)
        .map_err(|_| unsafe_at(root, session, true))?;
    let was = own(&pinned)?;
    #[cfg(test)]
    if let Some(f) = BEFORE_CHMOD_FOR_TEST.lock().unwrap().take() {
        f();
    }
    let at = c(OsStr::new(&format!("/proc/self/fd/{}", pinned.as_raw_fd())))
        .map_err(|e| OpenErr::Io("create", e))?;
    // SAFETY: `at` is NUL-terminated; it names the pinned handle's own folder.
    if unsafe { libc::chmod(at.as_ptr(), 0o700) } != 0 {
        return Err(OpenErr::Io("create", io::Error::last_os_error()));
    }
    let flags = libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC;
    // SAFETY: as above.
    let f = fd(unsafe { libc::open(at.as_ptr(), flags) }).map_err(|e| OpenErr::Io("open", e))?;
    if own(&f)? != was {
        return Err(OpenErr::Unsafe(vec!["changed".into()]));
    }
    Ok(f)
}

/// Elsewhere there is no `O_PATH` to pin a folder this user cannot read, and a mode set by name
/// could land on a substitute: a umask that strips the owner's own bits fails closed.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn unopenable_folder(_root: &File, _session: &str) -> Result<File, OpenErr> {
    Err(OpenErr::Unsafe(vec!["umask".into()]))
}

/// Makes `<root>/<session>/data` (module docs of `staging.rs`). A failure removes only what this
/// call made, relative to the handles: its `data`, then its (then empty) folder.
pub(super) fn create(root: &File, session: &str) -> Result<File, OpenErr> {
    let name = c(OsStr::new(session)).map_err(|e| OpenErr::Io("create", e))?;
    // SAFETY: `root` is open and `name` NUL-terminated.
    if unsafe { libc::mkdirat(root.as_raw_fd(), name.as_ptr(), 0o700) } != 0 {
        let e = io::Error::last_os_error();
        if e.raw_os_error() != Some(libc::EEXIST) {
            return Err(OpenErr::Io("create", e));
        }
        return Err(match what_is(root, session, true) {
            Some(problems) => OpenErr::Unsafe(problems),
            None => OpenErr::Exists,
        });
    }
    let mut made_data = None;
    let made = made_folder(root, session).and_then(|folder| {
        #[cfg(test)]
        if FAIL_DATA_FOR_TEST.swap(false, std::sync::atomic::Ordering::SeqCst) {
            return Err(OpenErr::Io(
                "create",
                io::Error::other("injected create failure"),
            ));
        }
        let flags = libc::O_RDWR | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW;
        let file = open_at(&folder, DATA, flags, 0o600).map_err(|e| match e.raw_os_error() {
            Some(libc::EEXIST) => unsafe_at(&folder, DATA, false),
            _ => OpenErr::Io("create", e),
        })?;
        made_data = Some(folder);
        file.set_permissions(std::fs::Permissions::from_mode(0o600))
            .map_err(|e| OpenErr::Io("create", e))?;
        checked(file, false)
    });
    if made.is_err() {
        if let Some(folder) = made_data {
            let _ = unlink_at(&folder, DATA, 0);
        }
        let _ = unlink_at(root, session, libc::AT_REMOVEDIR);
    }
    made
}

/// The session folder of `session`, opened no-follow relative to the root (a finish moves
/// `data` out of it relative to this handle).
pub(super) fn folder(root: &File, session: &str) -> Result<File, OpenErr> {
    match open_at(root, session, DIR, 0) {
        Ok(f) => checked(f, true),
        Err(e) if e.raw_os_error() == Some(libc::ENOENT) => Err(OpenErr::Missing),
        Err(e) if matches!(e.raw_os_error(), Some(libc::ELOOP | libc::ENOTDIR)) => {
            Err(unsafe_at(root, session, true))
        }
        Err(e) => Err(OpenErr::Io("open", e)),
    }
}

/// The staging file of `session`: the folder and `data` opened no-follow relative to their
/// parents, `data` a regular file with one link.
pub(super) fn reopen(root: &File, session: &str) -> Result<File, OpenErr> {
    let folder = folder(root, session)?;
    // O_NONBLOCK: a FIFO planted at the name never holds the call.
    let flags = libc::O_RDWR | libc::O_NOFOLLOW | libc::O_NONBLOCK;
    let file = match open_at(&folder, DATA, flags, 0) {
        Ok(f) => f,
        Err(e) if e.raw_os_error() == Some(libc::ENOENT) => return Err(OpenErr::Missing),
        // A link (ELOOP) or a folder (EISDIR) at `data`: unsafe, not an I/O failure.
        Err(e) if matches!(e.raw_os_error(), Some(libc::ELOOP | libc::EISDIR)) => {
            return Err(unsafe_at(&folder, DATA, false));
        }
        Err(e) => return Err(OpenErr::Io("open", e)),
    };
    checked(file, false)
}

/// Unlinks `data` relative to the session folder, then the folder relative to the root, each by
/// name and never followed; gone already counts as done for both. A link or file at the session's
/// name is unlinked itself; a folder still holding something is an error (`ENOTEMPTY`), and a
/// retry repeats both.
pub(super) fn remove(root: &File, session: &str) -> Result<(), OpenErr> {
    let io = |e| OpenErr::Io("remove", e);
    match open_at(root, session, DIR, 0) {
        Ok(folder) => unlink_at(&folder, DATA, 0).map_err(io)?,
        Err(e) if e.raw_os_error() == Some(libc::ENOENT) => return Ok(()),
        Err(e) if matches!(e.raw_os_error(), Some(libc::ELOOP | libc::ENOTDIR)) => {
            return unlink_at(root, session, 0).map_err(io);
        }
        // A folder the umask left unopenable (mode 000) is empty: `data` was never made in it.
        Err(e) if e.raw_os_error() == Some(libc::EACCES) => {}
        Err(e) => return Err(io(e)),
    }
    unlink_at(root, session, libc::AT_REMOVEDIR).map_err(io)
}

pub(super) fn write_all_at(f: &File, buf: &[u8], at: u64) -> io::Result<()> {
    f.write_all_at(buf, at)
}

pub(super) fn read_exact_at(f: &File, buf: &mut [u8], at: u64) -> io::Result<()> {
    f.read_exact_at(buf, at)
}
