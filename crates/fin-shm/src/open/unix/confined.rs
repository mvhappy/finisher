//! A confined commit's destination folder (plan 6E Task 14 review: an agent's export), reached
//! from the confining root's handle one component at a time without following a link; the commit
//! then moves the file relative to the folder handle answered (`super::commit`).

use std::ffi::{CStr, CString, OsStr};
use std::io;
use std::os::fd::{AsRawFd, OwnedFd};
use std::path::{Component, Path};

use libc::c_int;

use super::{cname, openat, stat_fd, stat_nofollow};
use crate::checks::{Fail, Reason};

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
    let rel = dir.strip_prefix(root).map_err(|_| {
        escapes("the destination is not inside the folder the commit is confined to")
    })?;
    let croot = cname(root.as_os_str())?;
    let mut cur = openat(
        libc::AT_FDCWD,
        &croot,
        libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        0,
    )
    .map_err(|e| match e.raw_os_error() {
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
        // When `root_id` was recorded at check time, `root` existed then: if it is gone now
        // (removed, or an ancestor was swapped for a link to another folder), treat it as escaped.
        Some(libc::ENOENT) if root_id.is_some() => {
            escapes("the folder the commit is confined to is gone since its checks")
        }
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
        cur = open_or_make_dir(&cur, &cname(seg)?, seg)?;
    }
    Ok((cur, cname(name)?, name))
}

/// The folder `name` of `parent`, never through a link: opened `O_NOFOLLOW | O_DIRECTORY`, made
/// with `mkdirat` (`0777 & !umask`) when missing.
fn open_or_make_dir(parent: &OwnedFd, name: &CStr, shown: &OsStr) -> Result<OwnedFd, Fail> {
    const FLAGS: c_int = libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC;
    let pfd = parent.as_raw_fd();
    for _ in 0..3 {
        let e = match openat(pfd, name, FLAGS, 0) {
            Ok(fd) => return Ok(fd),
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
