//! The staging file's Unix side (`staging.rs`): every name opened or made relative to its
//! folder's descriptor, never through a link.

use std::ffi::{CString, OsStr};
use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{FileExt, MetadataExt, PermissionsExt};
use std::path::Path;

use super::{DATA, OpenErr};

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

fn open_dir(dir: &Path) -> io::Result<File> {
    let path = c(dir.as_os_str())?;
    // SAFETY: `path` is a NUL-terminated string that outlives the call.
    fd(unsafe {
        libc::open(
            path.as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
        )
    })
}

fn open_at(dir: &File, name: &str, flags: libc::c_int, mode: libc::c_uint) -> io::Result<File> {
    let name = c(OsStr::new(name))?;
    // SAFETY: `dir` is an open descriptor and `name` a NUL-terminated string, both alive
    // across the call.
    fd(unsafe {
        libc::openat(
            dir.as_raw_fd(),
            name.as_ptr(),
            flags | libc::O_CLOEXEC,
            mode,
        )
    })
}

/// What is at `name` in `dir` (not followed) when it is not a folder (`folder`) or regular
/// file: `"symlink"`, `"notAFolder"`, `"notAFile"`, `"unreadable"`; `None` when it is.
fn what_is(dir: &File, name: &str, folder: bool) -> Option<Vec<String>> {
    let Ok(cname) = c(OsStr::new(name)) else {
        return Some(vec!["name".into()]);
    };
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
    let kind = st.st_mode & libc::S_IFMT;
    let problem = if r != 0 {
        "unreadable"
    } else if kind == libc::S_IFLNK {
        "symlink"
    } else if folder && kind != libc::S_IFDIR {
        "notAFolder"
    } else if !folder && kind != libc::S_IFREG {
        "notAFile"
    } else {
        return None;
    };
    Some(vec![problem.into()])
}

fn unsafe_at(dir: &File, name: &str, folder: bool) -> OpenErr {
    OpenErr::Unsafe(what_is(dir, name, folder).unwrap_or_else(|| vec!["changed".into()]))
}

/// What is wrong with the open session folder or staging file: another owner, a group or
/// other bit, more than one link (a file), the wrong kind.
fn problems(f: &File, folder: bool) -> io::Result<Vec<String>> {
    let m = f.metadata()?;
    let mut out = Vec::new();
    if folder != m.is_dir() || (!folder && !m.is_file()) {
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
    let flags = libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW;
    match open_at(dir, name, flags, 0) {
        Ok(f) => checked(f, true),
        Err(e) if e.raw_os_error() == Some(libc::ENOENT) => Err(OpenErr::Missing),
        Err(e) if matches!(e.raw_os_error(), Some(libc::ELOOP | libc::ENOTDIR)) => {
            Err(unsafe_at(dir, name, true))
        }
        Err(e) => Err(OpenErr::Io("open", e)),
    }
}

pub(super) fn create(dir: &Path, session: &str) -> Result<File, OpenErr> {
    let root = open_dir(dir).map_err(|e| OpenErr::Io("open", e))?;
    let name = c(OsStr::new(session)).map_err(|e| OpenErr::Io("create", e))?;
    // SAFETY: `root` is open and `name` NUL-terminated.
    if unsafe { libc::mkdirat(root.as_raw_fd(), name.as_ptr(), 0o700) } != 0 {
        let e = io::Error::last_os_error();
        if e.raw_os_error() != Some(libc::EEXIST) {
            return Err(OpenErr::Io("create", e));
        }
        return Err(match what_is(&root, session, true) {
            Some(problems) => OpenErr::Unsafe(problems),
            None => OpenErr::Exists,
        });
    }
    let folder = open_at(
        &root,
        session,
        libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW,
        0,
    )
    .map_err(|_| unsafe_at(&root, session, true))?;
    // The umask can only take bits away; set the modes exactly.
    folder
        .set_permissions(std::fs::Permissions::from_mode(0o700))
        .map_err(|e| OpenErr::Io("create", e))?;
    let folder = checked(folder, true)?;
    let flags = libc::O_RDWR | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW;
    let file = open_at(&folder, DATA, flags, 0o600).map_err(|e| match e.raw_os_error() {
        Some(libc::EEXIST) => unsafe_at(&folder, DATA, false),
        _ => OpenErr::Io("create", e),
    })?;
    file.set_permissions(std::fs::Permissions::from_mode(0o600))
        .map_err(|e| OpenErr::Io("create", e))?;
    checked(file, false)
}

pub(super) fn reopen(dir: &Path, session: &str) -> Result<File, OpenErr> {
    let root = open_dir(dir).map_err(|e| OpenErr::Io("open", e))?;
    let folder = folder_at(&root, session)?;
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

pub(super) fn remove(dir: &Path, session: &str) -> io::Result<()> {
    let root = match open_dir(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        r => r?,
    };
    let name = c(OsStr::new(session))?;
    let unlink = |at: &File, name: &CString, flags: libc::c_int| {
        // SAFETY: `at` is open and `name` NUL-terminated.
        if unsafe { libc::unlinkat(at.as_raw_fd(), name.as_ptr(), flags) } == 0 {
            return Ok(());
        }
        let e = io::Error::last_os_error();
        if e.kind() == io::ErrorKind::NotFound {
            Ok(())
        } else {
            Err(e)
        }
    };
    match open_at(
        &root,
        session,
        libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW,
        0,
    ) {
        Ok(folder) => {
            unlink(&folder, &c(OsStr::new(DATA))?, 0)?;
            drop(folder);
            unlink(&root, &name, libc::AT_REMOVEDIR)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        // A link or a file at the name: it goes, what a link leads to stays.
        Err(e) if matches!(e.raw_os_error(), Some(libc::ELOOP | libc::ENOTDIR)) => {
            unlink(&root, &name, 0)
        }
        Err(e) => Err(e),
    }
}

pub(super) fn write_all_at(f: &File, buf: &[u8], at: u64) -> io::Result<()> {
    f.write_all_at(buf, at)
}

pub(super) fn read_exact_at(f: &File, buf: &mut [u8], at: u64) -> io::Result<()> {
    f.read_exact_at(buf, at)
}
