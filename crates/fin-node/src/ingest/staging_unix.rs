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

/// The step a test hook runs just before (process-wide: `ingest_staging_serial`).
#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stage {
    /// A create whose umask left the folder unopenable: the folder pinned and checked, its
    /// mode not yet set (Linux).
    Chmod,
    /// A create: the folder made and opened, `data` not yet made.
    Data,
    /// A discard: `data` checked, not yet removed.
    RemoveData,
    /// A discard: `data` gone, the folder checked, not yet removed.
    RemoveFolder,
}

#[cfg(test)]
#[allow(clippy::type_complexity)]
pub(super) static HOOK_FOR_TEST: std::sync::Mutex<Option<(Stage, Box<dyn FnOnce() + Send>)>> =
    std::sync::Mutex::new(None);

/// Runs the test hook set for `at`, once.
#[cfg(test)]
fn stage(at: Stage) {
    let hook = {
        let mut set = HOOK_FOR_TEST.lock().unwrap_or_else(|p| p.into_inner());
        match set.take() {
            Some((s, f)) if s == at => Some(f),
            other => {
                *set = other;
                None
            }
        }
    };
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

/// A `stat`'s identity (`dev_t` and `ino_t` are not `u64` everywhere).
#[allow(clippy::unnecessary_cast)]
fn stat_id(st: &libc::stat) -> (u64, u64) {
    (st.st_dev as u64, st.st_ino as u64)
}

fn id_of(f: &File) -> Result<(u64, u64), OpenErr> {
    let m = f.metadata().map_err(|e| OpenErr::Io("inspect", e))?;
    Ok((m.dev(), m.ino()))
}

/// `name` in `dir` (not followed) is still the object `want`; else `changed`.
fn still_at(dir: &File, name: &str, want: (u64, u64)) -> Result<(), OpenErr> {
    match stat_at(dir, name) {
        Ok(st) if stat_id(&st) == want => Ok(()),
        _ => Err(OpenErr::Unsafe(vec!["changed".into()])),
    }
}

/// Linux: the folder is pinned by an `O_PATH` handle (no read right needed, a link at the name
/// refused), checked, made 0700 through that handle (`/proc/self/fd`), and reopened readable
/// through it too; the name must still hold that folder after, so a folder renamed away and
/// replaced meanwhile is refused.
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
    stage(Stage::Chmod);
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
    still_at(root, session, was)?;
    Ok(f)
}

/// Elsewhere there is no `O_PATH` to pin a folder this user cannot read, and a mode set by name
/// can land on a substitute: a umask that strips the owner's own bits fails closed.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn unopenable_folder(_root: &File, _session: &str) -> Result<File, OpenErr> {
    Err(OpenErr::Unsafe(vec!["umask".into()]))
}

/// Makes `<root>/<session>/data` (module docs of `staging.rs`). The name must still hold the
/// folder once `data` is made in it (else `changed`). On a failure what was made goes: `data`
/// through the folder's handle, the folder only while the name still holds it.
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
    let folder = match made_folder(root, session) {
        Ok(f) => f,
        Err(e) => {
            // Not opened as ours: only a link, a file or an empty folder there goes.
            if let Err(open) = open_at(root, session, DIR, 0) {
                let _ = remove_unopened(root, session, open);
            }
            return Err(e);
        }
    };
    let dir_id = id_of(&folder)?;
    let mut data_id = None;
    let made = (|| {
        #[cfg(test)]
        stage(Stage::Data);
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
        data_id = Some(id_of(&file)?);
        file.set_permissions(std::fs::Permissions::from_mode(0o600))
            .map_err(|e| OpenErr::Io("create", e))?;
        let file = checked(file, false)?;
        still_at(root, session, dir_id)?;
        Ok(file)
    })();
    if made.is_err() {
        if let Some(id) = data_id {
            let _ = remove_if_same(&folder, DATA, id, false);
        }
        if still_at(root, session, dir_id).is_ok() {
            let _ = remove_if_same(root, session, dir_id, true);
        }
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

/// Tombstone names: unique per process, never a session id (those have no `.`).
static TOMBS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Removes `name` in `dir` only while it is still the object `want`: renamed to a unique
/// tombstone name in `dir` first, checked there (not followed), then unlinked. A mismatch is
/// left under the tombstone name and refused (`changed`).
fn remove_if_same(dir: &File, name: &str, want: (u64, u64), folder: bool) -> Result<(), OpenErr> {
    let io = |e| OpenErr::Io("remove", e);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let n = TOMBS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tomb = format!(".{name}.gone-{}-{n}-{nanos}", std::process::id());
    let (from, to) = (
        c(OsStr::new(name)).map_err(io)?,
        c(OsStr::new(&tomb)).map_err(io)?,
    );
    let at = dir.as_raw_fd();
    // SAFETY: `dir` is open and both names NUL-terminated.
    if unsafe { libc::renameat(at, from.as_ptr(), at, to.as_ptr()) } != 0 {
        let e = io::Error::last_os_error();
        return if e.kind() == io::ErrorKind::NotFound {
            Ok(())
        } else {
            Err(io(e))
        };
    }
    let st = stat_at(dir, &tomb).map_err(|e| OpenErr::Io("inspect", e))?;
    if stat_id(&st) != want {
        return Err(OpenErr::Unsafe(vec!["changed".into()]));
    }
    let flags = if folder { libc::AT_REMOVEDIR } else { 0 };
    // SAFETY: as above.
    if unsafe { libc::unlinkat(at, to.as_ptr(), flags) } != 0 {
        return Err(io(io::Error::last_os_error()));
    }
    Ok(())
}

/// What a discard does with a session name it could not open as a folder (`e`): a link or a
/// file there is removed itself, never followed; a folder made unopenable (mode 000) only when
/// it is empty (`data` could not be made in it).
fn remove_unopened(root: &File, session: &str, e: io::Error) -> Result<(), OpenErr> {
    let name = c(OsStr::new(session)).map_err(|e| OpenErr::Io("remove", e))?;
    let flags = match e.raw_os_error() {
        _ if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Some(libc::EACCES) => libc::AT_REMOVEDIR,
        Some(libc::ELOOP | libc::ENOTDIR) => 0,
        _ => return Err(OpenErr::Io("remove", e)),
    };
    // SAFETY: `root` is open and `name` NUL-terminated.
    if unsafe { libc::unlinkat(root.as_raw_fd(), name.as_ptr(), flags) } == 0 {
        return Ok(());
    }
    let e = io::Error::last_os_error();
    if e.kind() == io::ErrorKind::NotFound {
        Ok(())
    } else {
        Err(OpenErr::Io("remove", e))
    }
}

/// Removes `data` and the session folder after both were checked as an open checks them (a
/// second link, a folder at `data`, another owner, an open mode are refused). Each goes by
/// [`remove_if_same`] relative to its checked parent's handle, so one swapped in after its check
/// is refused and left, never deleted. A link or file at the session's name is removed itself.
pub(super) fn remove(root: &File, session: &str) -> Result<(), OpenErr> {
    let folder = match open_at(root, session, DIR, 0) {
        Ok(f) => checked(f, true)?,
        Err(e) => return remove_unopened(root, session, e),
    };
    let dir_id = id_of(&folder)?;
    // O_NONBLOCK: a FIFO planted at the name never holds the call.
    let flags = libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK;
    match open_at(&folder, DATA, flags, 0) {
        Ok(f) => {
            let data_id = id_of(&checked(f, false)?)?;
            #[cfg(test)]
            stage(Stage::RemoveData);
            remove_if_same(&folder, DATA, data_id, false)?;
        }
        Err(e) if e.raw_os_error() == Some(libc::ENOENT) => {}
        Err(e) if e.raw_os_error() == Some(libc::ELOOP) => {
            return Err(unsafe_at(&folder, DATA, false));
        }
        Err(e) => return Err(OpenErr::Io("remove", e)),
    }
    drop(folder);
    #[cfg(test)]
    stage(Stage::RemoveFolder);
    remove_if_same(root, session, dir_id, true)
}

pub(super) fn write_all_at(f: &File, buf: &[u8], at: u64) -> io::Result<()> {
    f.write_all_at(buf, at)
}

pub(super) fn read_exact_at(f: &File, buf: &mut [u8], at: u64) -> io::Result<()> {
    f.read_exact_at(buf, at)
}
