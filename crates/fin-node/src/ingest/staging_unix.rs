//! The staging file's Unix side (`staging.rs`): the root opened without following a link at it,
//! every name below opened or made relative to its folder's descriptor, never through a link,
//! with its mode set on the handle whatever the umask.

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
/// checked and before its mode is set.
#[cfg(test)]
pub(super) static BEFORE_CHMOD_FOR_TEST: std::sync::Mutex<Option<Box<dyn FnOnce() + Send>>> =
    std::sync::Mutex::new(None);

#[cfg(test)]
fn before_chmod() {
    let hook = BEFORE_CHMOD_FOR_TEST.lock().unwrap().take();
    if let Some(f) = hook {
        f();
    }
}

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

/// The `stat` of `name` in `dir`, not followed.
fn stat_at(dir: &File, name: &str) -> io::Result<libc::stat> {
    let cname = c(OsStr::new(name))?;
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
    if r != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(st)
}

/// What is at `name` in `dir` (not followed) when it is not a folder (`folder`) or regular
/// file: `"symlink"`, `"notAFolder"`, `"notAFile"`, `"unreadable"`; `None` when it is.
fn what_is(dir: &File, name: &str, folder: bool) -> Option<Vec<String>> {
    let problem = match stat_at(dir, name) {
        Err(_) => "unreadable",
        Ok(st) => match st.st_mode & libc::S_IFMT {
            libc::S_IFLNK => "symlink",
            libc::S_IFDIR if folder => return None,
            libc::S_IFREG if !folder => return None,
            _ if folder => "notAFolder",
            _ => "notAFile",
        },
    };
    Some(vec![problem.into()])
}

fn unsafe_at(dir: &File, name: &str, folder: bool) -> OpenErr {
    OpenErr::Unsafe(what_is(dir, name, folder).unwrap_or_else(|| vec!["changed".into()]))
}

/// What is wrong with an open session folder or staging file: the wrong kind, a second link (a
/// file), another owner, a group or other bit.
fn problems(f: &File, folder: bool) -> io::Result<Vec<String>> {
    let m = f.metadata()?;
    let mut out = Vec::new();
    if (folder && !m.is_dir()) || (!folder && !m.is_file()) {
        out.push(if folder { "notAFolder" } else { "notAFile" }.to_string());
    }
    if !folder && m.nlink() != 1 {
        out.push(format!("links {}", m.nlink()));
    }
    // SAFETY: geteuid has no preconditions and cannot fail.
    let me = unsafe { libc::geteuid() };
    if m.uid() != me {
        out.push(format!("owner uid {}", m.uid()));
    }
    if m.mode() & 0o077 != 0 {
        out.push(format!("mode {:04o}", m.mode() & 0o7777));
    }
    Ok(out)
}

fn checked(f: File, folder: bool) -> Result<File, OpenErr> {
    let found = problems(&f, folder).map_err(|e| OpenErr::Io("inspect", e))?;
    if found.is_empty() {
        Ok(f)
    } else {
        Err(OpenErr::Unsafe(found))
    }
}

/// `name` in `dir` as a folder, never through a link.
fn folder_at(dir: &File, name: &str) -> Result<File, OpenErr> {
    match open_at(dir, name, DIR, 0) {
        Ok(f) => checked(f, true),
        Err(e) if e.raw_os_error() == Some(libc::ENOENT) => Err(OpenErr::Missing),
        Err(e) if matches!(e.raw_os_error(), Some(libc::ELOOP | libc::ENOTDIR)) => {
            Err(unsafe_at(dir, name, true))
        }
        Err(e) => Err(OpenErr::Io("open", e)),
    }
}

/// The staging root `dir`, a folder opened without following a link at it. Trailing `/`s are
/// dropped first (with one the kernel resolves a link before `O_NOFOLLOW` applies), and a name
/// ending in `.` or `..` is refused, as that would follow one too.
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
    match fd(unsafe { libc::open(path.as_ptr(), DIR | libc::O_CLOEXEC) }) {
        Ok(f) => Ok(f),
        Err(e) if e.raw_os_error() == Some(libc::ENOENT) => Err(OpenErr::Missing),
        Err(e) if matches!(e.raw_os_error(), Some(libc::ELOOP | libc::ENOTDIR)) => {
            Err(OpenErr::Unsafe(vec!["symlink".into()]))
        }
        Err(e) => Err(OpenErr::Io("open", e)),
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

/// A folder of this user's (`m`) and its identity, else what is wrong with it.
fn own_folder(m: &std::fs::Metadata) -> Result<(u64, u64), OpenErr> {
    // SAFETY: geteuid has no preconditions and cannot fail.
    if !m.is_dir() || m.uid() != unsafe { libc::geteuid() } {
        return Err(OpenErr::Unsafe(vec!["changed".into()]));
    }
    Ok((m.dev(), m.ino()))
}

/// Linux: the folder is pinned by an `O_PATH` handle (no read right needed, a link at the name
/// refused), checked, made 0700 through that handle (`/proc/self/fd`), and reopened readable
/// through it too, so a name swapped meanwhile is never touched.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn unopenable_folder(root: &File, session: &str) -> Result<File, OpenErr> {
    let pinned = open_at(root, session, libc::O_PATH | DIR, 0)
        .map_err(|_| unsafe_at(root, session, true))?;
    let was = own_folder(&pinned.metadata().map_err(|e| OpenErr::Io("inspect", e))?)?;
    #[cfg(test)]
    before_chmod();
    let at = c(OsStr::new(&format!("/proc/self/fd/{}", pinned.as_raw_fd())))
        .map_err(|e| OpenErr::Io("create", e))?;
    // SAFETY: `at` is NUL-terminated; it names the pinned handle's own folder.
    if unsafe { libc::chmod(at.as_ptr(), 0o700) } != 0 {
        return Err(OpenErr::Io("create", io::Error::last_os_error()));
    }
    let flags = libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC;
    // SAFETY: as above.
    let f = fd(unsafe { libc::open(at.as_ptr(), flags) }).map_err(|e| OpenErr::Io("open", e))?;
    if own_folder(&f.metadata().map_err(|e| OpenErr::Io("inspect", e))?)? != was {
        return Err(OpenErr::Unsafe(vec!["changed".into()]));
    }
    Ok(f)
}

/// Elsewhere (no `O_PATH`): made 0700 by name with `AT_SYMLINK_NOFOLLOW`, after `fstatat` showed
/// a folder of this user there, so a link swapped in is never followed (at worst the link itself
/// changes mode); the handle opened after (`O_NOFOLLOW`) must be that same folder.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn unopenable_folder(root: &File, session: &str) -> Result<File, OpenErr> {
    let before = stat_at(root, session).map_err(|e| OpenErr::Io("inspect", e))?;
    // SAFETY: geteuid has no preconditions and cannot fail.
    if before.st_mode & libc::S_IFMT != libc::S_IFDIR || before.st_uid != unsafe { libc::geteuid() }
    {
        return Err(unsafe_at(root, session, true));
    }
    #[cfg(test)]
    before_chmod();
    let name = c(OsStr::new(session)).map_err(|e| OpenErr::Io("create", e))?;
    let nofollow = libc::AT_SYMLINK_NOFOLLOW;
    // SAFETY: `root` is open and `name` NUL-terminated.
    if unsafe { libc::fchmodat(root.as_raw_fd(), name.as_ptr(), 0o700, nofollow) } != 0 {
        return Err(OpenErr::Io("create", io::Error::last_os_error()));
    }
    let f = open_at(root, session, DIR, 0).map_err(|_| unsafe_at(root, session, true))?;
    // `dev_t` and `ino_t` are not `u64` everywhere.
    #[allow(clippy::unnecessary_cast)]
    let was = (before.st_dev as u64, before.st_ino as u64);
    if own_folder(&f.metadata().map_err(|e| OpenErr::Io("inspect", e))?)? != was {
        return Err(OpenErr::Unsafe(vec!["changed".into()]));
    }
    Ok(f)
}

/// Makes `<root>/<session>/data` (module docs of `staging.rs`); a session folder whose `data`
/// could not be made is removed again.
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
        file.set_permissions(std::fs::Permissions::from_mode(0o600))
            .map_err(|e| OpenErr::Io("create", e))?;
        checked(file, false)
    });
    if made.is_err() {
        let _ = remove(root, session);
    }
    made
}

pub(super) fn reopen(root: &File, session: &str) -> Result<File, OpenErr> {
    let folder = folder_at(root, session)?;
    // O_NONBLOCK: a FIFO planted at the name never holds the call.
    let flags = libc::O_RDWR | libc::O_NOFOLLOW | libc::O_NONBLOCK;
    let file = match open_at(&folder, DATA, flags, 0) {
        Ok(f) => f,
        Err(e) if e.raw_os_error() == Some(libc::ENOENT) => return Err(OpenErr::Missing),
        Err(e) if e.raw_os_error() == Some(libc::ELOOP) => {
            return Err(unsafe_at(&folder, DATA, false));
        }
        Err(e) => return Err(OpenErr::Io("open", e)),
    };
    checked(file, false)
}

/// Removes `data` and the session folder, each through its folder's descriptor, after both were
/// checked as an open checks them (a second link, a folder at `data`, another owner, an open
/// mode are refused); a link or file at the session's name is removed itself, never followed.
pub(super) fn remove(root: &File, session: &str) -> Result<(), OpenErr> {
    let io = |e| OpenErr::Io("remove", e);
    let name = c(OsStr::new(session)).map_err(io)?;
    let unlink = |at: &File, name: &CString, flags: libc::c_int| {
        // SAFETY: `at` is open and `name` NUL-terminated.
        if unsafe { libc::unlinkat(at.as_raw_fd(), name.as_ptr(), flags) } == 0 {
            return Ok(());
        }
        let e = io::Error::last_os_error();
        if e.kind() == io::ErrorKind::NotFound {
            Ok(())
        } else {
            Err(OpenErr::Io("remove", e))
        }
    };
    match open_at(root, session, DIR, 0) {
        Ok(folder) => {
            let folder = checked(folder, true)?;
            // O_NONBLOCK: a FIFO planted at the name never holds the call.
            let flags = libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK;
            match open_at(&folder, DATA, flags, 0) {
                Ok(f) => drop(checked(f, false)?),
                Err(e) if e.raw_os_error() == Some(libc::ENOENT) => {}
                Err(e) if e.raw_os_error() == Some(libc::ELOOP) => {
                    return Err(unsafe_at(&folder, DATA, false));
                }
                Err(e) => return Err(io(e)),
            }
            unlink(&folder, &c(OsStr::new(DATA)).map_err(io)?, 0)?;
            drop(folder);
            unlink(root, &name, libc::AT_REMOVEDIR)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        // A folder made unopenable (mode 000) is empty when `data` could not be made in it.
        Err(e) if e.raw_os_error() == Some(libc::EACCES) => unlink(root, &name, libc::AT_REMOVEDIR),
        // A link or a file at the name: it goes, what a link leads to stays.
        Err(e) if matches!(e.raw_os_error(), Some(libc::ELOOP | libc::ENOTDIR)) => {
            unlink(root, &name, 0)
        }
        Err(e) => Err(io(e)),
    }
}

pub(super) fn write_all_at(f: &File, buf: &[u8], at: u64) -> io::Result<()> {
    f.write_all_at(buf, at)
}

pub(super) fn read_exact_at(f: &File, buf: &mut [u8], at: u64) -> io::Result<()> {
    f.read_exact_at(buf, at)
}
