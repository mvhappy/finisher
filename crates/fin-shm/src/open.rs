//! Opening and moving job files under the rules of spec §3.4: no link at any segment, a
//! regular file with one link, a size cap; bounded positioned reads that turn a short read
//! into `truncated`.

use std::fs::File;
use std::path::{Component, Path};

use fin_core::CoreError;
use serde_json::json;

use crate::SHM_REFUSED;
use crate::checks::{Facts, Fail, Reason, check_file};

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

mod commit;
mod input;

#[cfg(unix)]
use unix as os;
#[cfg(windows)]
use windows as os;

pub use commit::{
    CommitCancel, CommitOptions, Expect, Landed, Removal, TempName, birth_of, commit_output,
    commit_output_copy, commit_output_identified, commit_output_landed, commit_output_no_replace,
    commit_output_nonced, commit_output_with, confined_entry_exists, open_confined_for_read,
    remove_confined, remove_confined_verified, remove_matching_confined, sweep_export_temporaries,
};
pub(crate) use commit::{Plan, copy_exact, is_temp_name_for, record_temp, temp_name};
pub use input::{read_checked, write_input_from};

/// Whether this process runs in an AppContainer (Windows, #870).
#[cfg(windows)]
pub(crate) fn contained() -> bool {
    windows::anchor::contained()
}

/// The job directory `root` opened itself and recorded as where walks below it start (Windows
/// inside an AppContainer, #870): its final path, or the refusal.
#[cfg(windows)]
pub(crate) fn anchor_job_dir(root: &Path) -> Result<std::path::PathBuf, CoreError> {
    check_path(root).map_err(|f| to_error(root, f))?;
    windows::anchor::record(root).map_err(|f| to_error(root, f))
}

/// How a file is opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// Read-only, sharing writes (a reader of a ring another party is writing).
    Read,
    /// Read and write (a writer opening the ring 5C created for it).
    ReadWrite,
    /// Read-only, for the move out of `out/` (Windows: with `DELETE`, refusing a file another
    /// handle can still write).
    Commit,
    /// Read-only, for a commit's copy out of `out/`: shares writes as `Read` does, with `DELETE`
    /// on Windows so the source can be removed after the copy.
    CopyOut,
}

/// An opened, checked file and what the OS needs to move it.
pub(crate) struct Opened {
    pub file: File,
    pub facts: Facts,
    #[cfg_attr(windows, allow(dead_code))]
    pub anchor: os::Anchor,
}

/// The checks every open performs (spec §3.4): no segment of `path` is a link (unix
/// `O_NOFOLLOW` per segment; Windows: no reparse point at any segment), the file is a regular
/// file with `nlink == 1` and at most `cap` bytes. `path` must be absolute without `.`/`..`.
/// A ring's size is checked against its header by [`crate::RingReader`]. Never maps.
///
/// Refusals are `SHM_REFUSED {file, reason}` ([`Reason`]).
pub fn checked_open(path: &Path, cap: u64) -> Result<File, CoreError> {
    open_checked(path, cap, Mode::Read).map(|o| o.file)
}

/// `file`'s identity as every check here reads it (`(dev, ino)`; Windows: the volume serial and
/// the file id), or `None` when it cannot be read.
pub fn identity_of(file: &File) -> Option<(u64, u64)> {
    os::facts(file).ok().map(|f| f.id)
}

pub(crate) fn open_checked(path: &Path, cap: u64, mode: Mode) -> Result<Opened, CoreError> {
    check_path(path).map_err(|f| to_error(path, f))?;
    let opened = os::open(path, mode).map_err(|f| to_error(path, f))?;
    check_file(&opened.facts, cap).map_err(|f| to_error(path, f))?;
    Ok(opened)
}

/// `create_new` for a host input (`write_input_from`): on Windows its handle also holds
/// `DELETE`, so a refused input is discarded through it (`os::discard`).
pub(crate) fn create_new_input(path: &Path) -> Result<Opened, CoreError> {
    check_path(path).map_err(|f| to_error(path, f))?;
    os::create_input(path).map_err(|f| to_error(path, f))
}

/// Creates `path` (it must not exist; no segment may be a link), read-write, mode 0600.
pub(crate) fn create_new(path: &Path) -> Result<Opened, CoreError> {
    check_path(path).map_err(|f| to_error(path, f))?;
    os::create(path).map_err(|f| to_error(path, f))
}

/// Creates the output file `path` for a worker to fill: no segment may be a link (so a linked
/// `out/` is refused), the file itself is made `O_EXCL` and `O_NOFOLLOW`, read-write, mode 0600.
/// An entry of that name already there (a retried attempt's earlier output, or a link or file a
/// worker or a previous run left) is unlinked first, never followed, and the file made new. A
/// directory of that name is kept and refused `notRegular` (#693).
pub fn create_output(path: &Path) -> Result<File, CoreError> {
    check_path(path).map_err(|f| to_error(path, f))?;
    let made = match os::create(path) {
        Err(f) if f.reason == Reason::Exists => {
            os::remove(path).map_err(|f| to_error(path, dir_not_file(path, f)))?;
            os::create(path)
        }
        other => other,
    };
    made.map(|o| o.file)
        .map_err(|f| to_error(path, dir_not_file(path, f)))
}

/// An I/O failure to create or replace `path` where a directory has that name (`EISDIR` on
/// Linux, `EPERM` on macOS, access denied on Windows) as `NotRegular`, not `Io` (#693). Only
/// the refusal's reason is read from it: the checked calls already failed.
fn dir_not_file(path: &Path, f: Fail) -> Fail {
    let dir = std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_dir());
    if f.reason == Reason::Io && dir {
        Fail::new(Reason::NotRegular, "the path is a directory")
    } else {
        f
    }
}

/// [`create_output`] that never replaces: an entry of that name already there is
/// `SHM_REFUSED {reason: exists}`.
pub fn create_new_output(path: &Path) -> Result<File, CoreError> {
    check_path(path).map_err(|f| to_error(path, f))?;
    create_new(path).map(|o| o.file)
}

/// Makes the output directory `path` for a worker to fill (a cache entry's `out/<key>/`, plan
/// 6B-1 Task 14): no segment may be a link, the directory itself is made new (mode 0700 on
/// unix) or, when a retried attempt already made it, kept if it is a real directory. A link,
/// reparse point or file of that name is `SHM_REFUSED`.
pub fn create_output_dir(path: &Path) -> Result<(), CoreError> {
    check_path(path).map_err(|f| to_error(path, f))?;
    os::create_dir(path).map_err(|f| to_error(path, f))
}

/// Writes `bytes` as `dir/name` for a worker to read: to `dir/<name>.tmp` made new (an earlier
/// attempt's leftover is unlinked first), synced, then renamed over `dir/name`. No segment of
/// `dir` may be a link, and the rename happens on the descriptor of the directory the
/// temporary file was made in, so a link swapped in for `dir` between the two steps cannot
/// redirect either (plan 6A Task 11-12 review L2). A link planted at `dir/name` is replaced,
/// not followed.
pub fn write_input(dir: &Path, name: &str, bytes: &[u8]) -> Result<(), CoreError> {
    use std::io::Write;
    let tmp = dir.join(format!("{name}.tmp"));
    let mut file = create_output(&tmp)?;
    let done = file
        .write_all(bytes)
        .and_then(|()| crate::sync::sync_file(&file))
        .map_err(|e| io_refusal(&tmp, &e));
    drop(file);
    done?;
    os::rename_within(&tmp, std::ffi::OsStr::new(name)).map_err(|f| to_error(&tmp, f))
}

/// The handle's current facts (`fstat`).
pub(crate) fn facts(file: &File) -> Result<Facts, Fail> {
    os::facts(file)
}

/// A path the walk accepts: absolute, no `.` or `..` segment, at least one normal segment.
fn check_path(path: &Path) -> Result<(), Fail> {
    if !path.is_absolute() {
        return Err(Fail::new(Reason::NotAbsolute, "the path must be absolute"));
    }
    let mut normal = false;
    for c in path.components() {
        match c {
            Component::CurDir | Component::ParentDir => {
                return Err(Fail::new(
                    Reason::NotAbsolute,
                    "the path has a `.` or `..` segment",
                ));
            }
            Component::Normal(_) => normal = true,
            Component::Prefix(_) | Component::RootDir => {}
        }
    }
    if normal {
        Ok(())
    } else {
        Err(Fail::new(Reason::NotRegular, "the path is a root"))
    }
}

/// Reads exactly `buf.len()` bytes at `offset`; a short read (the file was truncated) is a
/// `Truncated` failure, never a fault.
pub(crate) fn read_exact_at(file: &File, buf: &mut [u8], offset: u64) -> Result<(), Fail> {
    let mut done = 0usize;
    while done < buf.len() {
        let at = offset + done as u64;
        match read_at(file, &mut buf[done..], at) {
            Ok(0) => {
                return Err(Fail::new(
                    Reason::Truncated,
                    format!(
                        "the file ended at {at} bytes while {} were read at {offset}",
                        buf.len()
                    ),
                ));
            }
            Ok(n) => done += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(Fail::io(e)),
        }
    }
    Ok(())
}

#[cfg(unix)]
pub(crate) fn read_at(file: &File, buf: &mut [u8], offset: u64) -> std::io::Result<usize> {
    std::os::unix::fs::FileExt::read_at(file, buf, offset)
}

#[cfg(windows)]
pub(crate) fn read_at(file: &File, buf: &mut [u8], offset: u64) -> std::io::Result<usize> {
    std::os::windows::fs::FileExt::seek_read(file, buf, offset)
}

/// `SHM_REFUSED {file, reason}` for `path`.
pub(crate) fn refusal(path: &Path, reason: Reason, message: &str) -> CoreError {
    to_error(path, Fail::new(reason, message))
}

pub(crate) fn io_refusal(path: &Path, e: &std::io::Error) -> CoreError {
    to_error(path, Fail::io(std::io::Error::new(e.kind(), e.to_string())))
}

pub(crate) fn to_error(path: &Path, f: Fail) -> CoreError {
    let file = path.display().to_string();
    let mut details = json!({ "file": file, "reason": f.reason.as_str() });
    if f.cleanup_failed {
        details["cleanup"] = json!("failed");
    }
    if let Some(e) = &f.cause {
        details["cause"] = json!(
            e.raw_os_error()
                .map_or_else(|| format!("{:?}", e.kind()), |c| c.to_string())
        );
    }
    let fix = match f.reason {
        Reason::Link | Reason::HardLinked | Reason::NotRegular => Some(
            "a job's files must be regular files the job created, never links or special files",
        ),
        Reason::OverCap | Reason::SizeMismatch | Reason::Header | Reason::Protocol => {
            Some("the writer broke the ring rules; re-run the job, and report it if it repeats")
        }
        _ => None,
    };
    let e = CoreError::new(SHM_REFUSED, format!("{file}: {}", f.message)).with_details(details);
    match fix {
        Some(fix) => e.with_fix(fix),
        None => e,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_and_dotted_paths_are_refused() {
        assert_eq!(
            check_path(Path::new("a/b")).unwrap_err().reason,
            Reason::NotAbsolute
        );
        #[cfg(unix)]
        {
            assert_eq!(
                check_path(Path::new("/a/../b")).unwrap_err().reason,
                Reason::NotAbsolute
            );
            assert_eq!(
                check_path(Path::new("/")).unwrap_err().reason,
                Reason::NotRegular
            );
            assert!(check_path(Path::new("/a/b")).is_ok());
        }
        #[cfg(windows)]
        {
            for p in [r"C:\a\..\b", r"\\?\C:\a\..\b", r"C:a\b", r"\a\b"] {
                assert_eq!(
                    check_path(Path::new(p)).unwrap_err().reason,
                    Reason::NotAbsolute,
                    "{p}"
                );
            }
            assert_eq!(
                check_path(Path::new(r"C:\")).unwrap_err().reason,
                Reason::NotRegular
            );
            assert!(check_path(Path::new(r"\\?\C:\a\b")).is_ok());
            assert!(check_path(Path::new(r"\\server\share\a")).is_ok());
        }
    }

    #[test]
    fn a_refusal_names_the_file_and_the_reason() {
        let e = refusal(Path::new("/j/out/x"), Reason::Link, "the file is a link");
        assert_eq!(e.code, SHM_REFUSED);
        assert_eq!(e.details["file"], "/j/out/x");
        assert_eq!(e.details["reason"], "link");
        assert!(e.fix.is_some());
    }
}
