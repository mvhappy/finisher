//! Opening and moving job files under the rules of spec §3.4: no link at any segment, a
//! regular file with one link, a size cap; bounded positioned reads that turn a short read
//! into `truncated`.

use std::fs::File;
use std::path::{Component, Path};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use fin_core::CoreError;
use serde_json::json;

use crate::SHM_REFUSED;
use crate::checks::{Facts, Fail, Reason, check_file};
use crate::hooks;

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
use unix as os;
#[cfg(windows)]
use windows as os;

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

pub(crate) fn open_checked(path: &Path, cap: u64, mode: Mode) -> Result<Opened, CoreError> {
    check_path(path).map_err(|f| to_error(path, f))?;
    let opened = os::open(path, mode).map_err(|f| to_error(path, f))?;
    check_file(&opened.facts, cap).map_err(|f| to_error(path, f))?;
    Ok(opened)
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
        .and_then(|()| file.sync_all())
        .map_err(|e| io_refusal(&tmp, &e));
    drop(file);
    done?;
    os::rename_within(&tmp, std::ffi::OsStr::new(name)).map_err(|f| to_error(&tmp, f))
}

/// The handle's current facts (`fstat`).
pub(crate) fn facts(file: &File) -> Result<Facts, Fail> {
    os::facts(file)
}

/// The move of a finished output from `out/` to its destination (spec §3.3, §3.4):
/// [`checked_open`] of `from` (with `cap`), then a rename from the checked directory to `to`
/// (replacing it), or, across volumes, a bounded copy into a temporary file beside `to` that
/// is synced and renamed over it, after which `from` is removed. After a rename the file at
/// `to` must be the one that was checked, with one link and at most `cap` bytes; otherwise it
/// is removed and the move is refused (`changed`, `hardLinked`, `overCap`).
///
/// `to`'s directory is the host's own and must exist. **A rename gives the destination the
/// writer's own inode**, so call this only once the writer has exited (5C's `onSucceeded` of a
/// cold job): on Windows a file another handle can still write is refused (`busy`); unix has
/// no such check, so a live writer could still change the moved file. For a writer that may
/// still be alive (a warm worker) use [`commit_output_copy`].
pub fn commit_output(from: &Path, to: &Path, cap: u64) -> Result<(), CoreError> {
    commit(from, to, cap, &Plan::replacing(false))
}

/// [`commit_output`] that never renames: the bytes of the checked handle are copied (bounded
/// by its size, which must not change meanwhile: a file that grew is `changed`, one that shrank
/// `truncated`) into a temporary file the host creates beside `to` (`O_EXCL`, no links, 0600),
/// synced and renamed over `to`; the source is then unlinked. The destination is a new inode no
/// other process holds, so a writer that outlives the call (a warm worker, spec §3.2) cannot
/// change it afterwards.
pub fn commit_output_copy(from: &Path, to: &Path, cap: u64) -> Result<(), CoreError> {
    commit(from, to, cap, &Plan::replacing(true))
}

/// A commit's cancel flag (plan 6E Decision 16): set from any thread, it stops a copy at its
/// next check (every 8 MiB, and before the rename), removes the temporary and renames nothing;
/// a rename that has not started yet does not start. `SHM_REFUSED {reason: cancelled}`.
#[derive(Debug, Clone, Default)]
pub struct CommitCancel(Arc<AtomicBool>);

impl CommitCancel {
    pub fn new() -> CommitCancel {
        CommitCancel::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// How [`commit_output_with`] moves a file.
#[derive(Debug, Clone, Copy, Default)]
pub struct CommitOptions<'a> {
    /// Copy rather than rename (a writer that may still be alive, [`commit_output_copy`]).
    pub copy: bool,
    /// Replace an existing destination. Without it the final step refuses one atomically
    /// (`exists`): `renameat2(RENAME_NOREPLACE)` on Linux, `renameatx_np(RENAME_EXCL)` on macOS,
    /// `MoveFileExW` without `MOVEFILE_REPLACE_EXISTING` on Windows, `link` + `unlink` where the
    /// first is unsupported.
    pub replace: bool,
    /// The file lands `0644 & !umask` (unix; Windows: the directory's inherited ACL), not the
    /// 0600 of a worker's output or of the copy's temporary.
    pub public_mode: bool,
    pub cancel: Option<&'a CommitCancel>,
    /// Confine the destination to this folder (absolute, the project's real root; plan 6E Task
    /// 14 review): the destination's folder is reached from this folder's handle one component
    /// at a time without following a link (a missing folder is made there), and the final
    /// rename or copy is made relative to the folder handle walked, so a folder swapped for a
    /// link after the caller's checks cannot redirect it (`escapes`). Absent: the folder is
    /// opened by its path, following links (a person's export).
    pub confine: Option<&'a Path>,
    /// With `confine`: the confining folder's identity the caller's checks saw (`(dev, ino)`;
    /// Windows: the volume serial and the file id); a root that is another folder by then is
    /// `escapes`.
    pub confine_id: Option<(u64, u64)>,
}

/// [`commit_output`] with [`CommitOptions`]; see each option. Refusals as [`commit_output`]'s,
/// plus `exists`, `cancelled` and `noSpace` (the destination's volume is full).
pub fn commit_output_with(
    from: &Path,
    to: &Path,
    cap: u64,
    opts: &CommitOptions,
) -> Result<(), CoreError> {
    let plan = Plan {
        // Windows: a renamed file keeps the job directory's private ACL; a copy made in the
        // destination's directory inherits that directory's, which is the public mode there.
        copy: opts.copy || (opts.public_mode && cfg!(windows)),
        replace: opts.replace,
        mode: if opts.public_mode {
            os::public_mode()
        } else {
            None
        },
        cancel: opts.cancel,
        confine: opts.confine,
        confine_id: opts.confine_id,
    };
    commit(from, to, cap, &plan)
}

/// An export's commit (plan 6E Decision 16): never over an existing destination, landing
/// `0644 & !umask`, a copy cancellable through `cancel`. See [`commit_output_with`].
pub fn commit_output_no_replace(
    from: &Path,
    to: &Path,
    cap: u64,
    copy: bool,
    cancel: &CommitCancel,
) -> Result<(), CoreError> {
    let opts = CommitOptions {
        copy,
        replace: false,
        public_mode: true,
        cancel: Some(cancel),
        confine: None,
        confine_id: None,
    };
    commit_output_with(from, to, cap, &opts)
}

/// What the OS layer does with a checked file.
pub(crate) struct Plan<'a> {
    pub copy: bool,
    pub replace: bool,
    /// The mode the file lands with (unix), when not the source's.
    #[cfg_attr(windows, allow(dead_code))]
    pub mode: Option<u32>,
    pub cancel: Option<&'a CommitCancel>,
    /// [`CommitOptions::confine`].
    pub confine: Option<&'a Path>,
    /// [`CommitOptions::confine_id`].
    pub confine_id: Option<(u64, u64)>,
}

impl Plan<'_> {
    fn replacing(copy: bool) -> Plan<'static> {
        Plan {
            copy,
            replace: true,
            mode: None,
            cancel: None,
            confine: None,
            confine_id: None,
        }
    }

    /// `Cancelled` once the flag is set.
    pub(crate) fn check_cancel(&self) -> Result<(), Fail> {
        match self.cancel {
            Some(c) if c.is_cancelled() => Err(Fail::new(
                Reason::Cancelled,
                "the commit was cancelled; nothing was moved",
            )),
            _ => Ok(()),
        }
    }
}

fn commit(from: &Path, to: &Path, cap: u64, plan: &Plan) -> Result<(), CoreError> {
    // A copy reads a file a writer may hold open (Windows: `Commit` refuses that as `busy`), and
    // on Windows needs `DELETE` to remove it once copied: a public-mode commit there always
    // copies, and without it the job's file stayed behind (#489).
    let mode = if plan.copy {
        Mode::CopyOut
    } else {
        Mode::Commit
    };
    let src = match open_checked(from, cap, mode) {
        // A writer that shares writes but not deletes refuses `DELETE` (`busy`), and so does an
        // ACL that grants reading but not deleting (`io`, access denied): an unconfined copy still
        // reads it, as before #489, and the job's file stays for the caller's sweep.
        Err(e)
            if mode == Mode::CopyOut
                && plan.confine.is_none()
                && (e.details["reason"] == "busy"
                    || (e.details["reason"] == "io" && e.details["cause"] == "5")) =>
        {
            open_checked(from, cap, Mode::Read)?
        }
        r => r?,
    };
    let (Some(_), Some(_)) = (to.parent(), to.file_name()) else {
        return Err(refusal(
            to,
            Reason::NotAbsolute,
            "the destination needs a directory and a name",
        ));
    };
    if !to.is_absolute() || plan.confine.is_some_and(|r| !r.is_absolute()) {
        return Err(refusal(
            to,
            Reason::NotAbsolute,
            "the destination (and a confining folder) must be an absolute path",
        ));
    }
    hooks::run_before_rename();
    plan.check_cancel().map_err(|f| to_error(from, f))?;
    let forced = Plan {
        copy: plan.copy || hooks::copy_forced(),
        ..*plan
    };
    os::commit(&src, to, cap, &forced).map_err(|f| to_error(from, f))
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
fn read_at(file: &File, buf: &mut [u8], offset: u64) -> std::io::Result<usize> {
    std::os::unix::fs::FileExt::read_at(file, buf, offset)
}

#[cfg(windows)]
fn read_at(file: &File, buf: &mut [u8], offset: u64) -> std::io::Result<usize> {
    std::os::windows::fs::FileExt::seek_read(file, buf, offset)
}

/// Copies exactly `size` bytes of `src` into `dst` and syncs it; `src` must end there (a file
/// that grew is `Changed`, one that shrank `Truncated`). `plan`'s cancel flag is checked every
/// [`CANCEL_EVERY`] bytes (`Cancelled`).
pub(crate) fn copy_exact(src: &File, size: u64, dst: &mut File, plan: &Plan) -> Result<(), Fail> {
    use std::io::Write;
    const CHUNK: u64 = 1 << 20;
    let mut buf = vec![0u8; CHUNK.min(size.max(1)) as usize];
    let mut at = 0u64;
    while at < size {
        if at.is_multiple_of(CANCEL_EVERY) {
            hooks::copy_chunk(at);
            plan.check_cancel()?;
        }
        let n = (size - at).min(CHUNK) as usize;
        read_exact_at(src, &mut buf[..n], at)?;
        hooks::throttle(n as u64);
        if let Some(e) = hooks::write_fault() {
            return Err(Fail::io(e));
        }
        dst.write_all(&buf[..n]).map_err(Fail::io)?;
        at += n as u64;
    }
    let mut one = [0u8; 1];
    loop {
        match read_at(src, &mut one, size) {
            Ok(0) => break,
            Ok(_) => {
                return Err(Fail::new(
                    Reason::Changed,
                    "the file grew while it was copied",
                ));
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(Fail::io(e)),
        }
    }
    dst.sync_all().map_err(Fail::io)?;
    plan.check_cancel()
}

/// How often a copy looks at its cancel flag (Decision 16: between 8 MiB chunks).
pub(crate) const CANCEL_EVERY: u64 = 8 << 20;

/// A temporary name beside a destination: `.<name>.fin-shm-<pid>-<n>.tmp`.
pub(crate) fn temp_name(name: &std::ffi::OsStr) -> std::ffi::OsString {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let mut s = std::ffi::OsString::from(".");
    s.push(name);
    s.push(format!(
        ".fin-shm-{}-{}.tmp",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    s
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
