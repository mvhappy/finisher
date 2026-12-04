//! The move of a finished output out of `out/` (spec §3.3, §3.4): [`commit_output`] and its
//! variants, the plan the OS layer follows and the bounded copy.

use std::fs::File;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use fin_core::CoreError;

use super::{Mode, open_checked, os, read_at, read_exact_at, refusal, to_error};
use crate::checks::{Fail, Reason};
use crate::hooks;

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
    commit(from, to, cap, &Plan::replacing(false), None).map(|_| ())
}

/// [`commit_output`] that never renames: the bytes of the checked handle are copied (bounded
/// by its size, which must not change meanwhile: a file that grew is `changed`, one that shrank
/// `truncated`) into a temporary file the host creates beside `to` (`O_EXCL`, no links, 0600),
/// synced and renamed over `to`; the source is then unlinked. The destination is a new inode no
/// other process holds, so a writer that outlives the call (a warm worker, spec §3.2) cannot
/// change it afterwards.
pub fn commit_output_copy(from: &Path, to: &Path, cap: u64) -> Result<(), CoreError> {
    commit(from, to, cap, &Plan::replacing(true), None).map(|_| ())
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
        keep_source: false,
        temp_nonce: None,
        temp_record: None,
    };
    commit(from, to, cap, &plan, None).map(|_| ())
}

/// What [`commit_output_identified`] holds the source to once it is opened: its identity (`(dev,
/// ino)`; Windows: the volume serial and the file id) and its size. Another file is `changed`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Expect {
    pub id: (u64, u64),
    pub size: u64,
}

/// [`commit_output_with`] answering the identity of the file now at `to`, taken from the handle
/// that was moved (a rename keeps it) or written (a copy's), never from `to`'s path; with
/// `expect`, the source opened must be that file (`changed` otherwise); with `keep_source`, a copy
/// leaves the source where it was (plan 8L Task 6: an export's `out/` stays whole until its
/// file is placed).
pub fn commit_output_identified(
    from: &Path,
    to: &Path,
    cap: u64,
    opts: &CommitOptions,
    keep_source: bool,
    expect: Option<Expect>,
) -> Result<(u64, u64), CoreError> {
    commit_output_nonced(from, to, cap, opts, keep_source, expect, None)
}

/// How [`commit_output_nonced`] names its copy's temporary, and where it records it.
#[derive(Debug, Clone, Copy)]
pub struct TempName<'a> {
    /// The temporary is `.<name>.fin-shm-<pid>-<nonce>.tmp`.
    pub nonce: u64,
    /// Right after the temporary is made (exclusively) and before anything is written to it, its
    /// identity is written here, synced: `<dev>:<ino>`, then `:<birth>` (nanoseconds since the
    /// epoch) where the file system keeps a birth time ([`birth_of`]). A sweep removes the
    /// temporary only while it is that file (#942 review round 4): its exclusive making proves
    /// only that the name was free then, not what is there after a crash.
    pub record: Option<&'a Path>,
}

/// [`commit_output_identified`] whose copy's temporary beside `to` is named with the caller's
/// `temp_nonce` (`.<name>.fin-shm-<pid>-<temp_nonce>.tmp`, made exclusively: one already there
/// refuses the move) instead of this process's counter, so a caller that recorded the nonce
/// first can sweep exactly that name after a crash ([`sweep_export_temporary`]) and nothing it
/// did not make (#942 review round 3).
pub fn commit_output_nonced(
    from: &Path,
    to: &Path,
    cap: u64,
    opts: &CommitOptions,
    keep_source: bool,
    expect: Option<Expect>,
    temp: Option<TempName<'_>>,
) -> Result<(u64, u64), CoreError> {
    commit_output_landed(from, to, cap, opts, keep_source, expect, temp).map(|l| l.id)
}

/// What a commit placed at its destination: the file's identity and its birth time ([`birth_of`]),
/// both read from the handle moved or written once the move is made, never from the destination's
/// path. A rename may change a file's creation time (NTFS and FAT tunnelling: a name removed from
/// a folder within about 15 s hands its creation time on to the next file given that name there),
/// so the birth is the moved file's own, read after the move (#942 review round 5). On Windows a
/// commit sets the moved file's creation time back to its own (the source's, or the copy's
/// temporary's) after the rename, best effort (round 7): a move a crash leaves unrecorded then
/// still holds the birth its stage recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Landed {
    pub id: (u64, u64),
    pub birth: Option<u128>,
}

impl Landed {
    /// `id`'s, with the birth time `file` (its handle, after the move) has now.
    pub(crate) fn of(id: (u64, u64), file: &File) -> Landed {
        Landed {
            id,
            birth: birth_of(file),
        }
    }
}

/// [`commit_output_nonced`] answering what landed ([`Landed`]): the identity and the birth time of
/// the file now at `to`, so a caller records both straight from the move (#942 review round 5).
pub fn commit_output_landed(
    from: &Path,
    to: &Path,
    cap: u64,
    opts: &CommitOptions,
    keep_source: bool,
    expect: Option<Expect>,
    temp: Option<TempName<'_>>,
) -> Result<Landed, CoreError> {
    let plan = Plan {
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
        keep_source,
        temp_nonce: temp.map(|t| t.nonce),
        temp_record: temp.and_then(|t| t.record),
    };
    commit(from, to, cap, &plan, expect)
}

/// Removes the regular files in the folder `dir` whose names `matches`, reaching `dir` (absolute,
/// canonical: no link on its path) from the file system's root one component at a time without
/// following a link or making anything, and listing and unlinking relative to the folder's handle
/// (#939 review round 4: the start-up sweep of commit temporaries). A link anywhere on the way is
/// `escapes`, nothing is removed through it; a missing folder removes nothing. Answers the names
/// removed.
pub fn remove_matching_confined(
    dir: &Path,
    matches: &dyn Fn(&std::ffi::OsStr) -> bool,
) -> Result<Vec<std::ffi::OsString>, CoreError> {
    os::remove_matching(dir, matches).map_err(|f| to_error(dir, f))
}

/// Removes the file `path` (absolute, below `root`) if it is still the file of identity `id`,
/// reaching its folder from `root`'s handle one component at a time without following a link (as
/// a confined commit does, making nothing) and unlinking it relative to that folder's handle:
/// `true` when removed, `false` when nothing or another file is there. `root` itself is opened
/// without following a link and, with `root_id`, must be that folder (`escapes`).
pub fn remove_confined(
    root: &Path,
    root_id: Option<(u64, u64)>,
    path: &Path,
    id: (u64, u64),
) -> Result<bool, CoreError> {
    let removed = os::remove_confined(root, root_id, path, id, &|_: &File| Ok(true))
        .map_err(|f| to_error(path, f))?;
    Ok(removed == Removal::Removed)
}

/// What [`remove_confined_verified`] found at the name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Removal {
    /// The file of the identity, which `verify` accepted, was removed.
    Removed,
    /// Nothing is there (or its folder is gone).
    Gone,
    /// Something else is there: another kind or identity, or a file `verify` did not accept. It
    /// is left as it is.
    Other,
}

/// [`remove_confined`] that also holds the file to evidence beyond its identity (#942 review
/// round 3: an identity can be reused once its file is gone): the name is opened relative to its
/// folder's handle without following a link, must be a regular file of identity `id`, and
/// `verify` reads that open file (its size and hash, say); only when it answers `true` is the
/// name removed. A `verify` that fails is the removal's error, nothing removed.
pub fn remove_confined_verified(
    root: &Path,
    root_id: Option<(u64, u64)>,
    path: &Path,
    id: (u64, u64),
    verify: &dyn Fn(&File) -> std::io::Result<bool>,
) -> Result<Removal, CoreError> {
    os::remove_confined(root, root_id, path, id, verify).map_err(|f| to_error(path, f))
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
    /// A copy leaves the source in place ([`commit_output_identified`]).
    pub keep_source: bool,
    /// [`commit_output_nonced`]'s: the copy's temporary is named with it.
    pub temp_nonce: Option<u64>,
    /// [`TempName::record`].
    pub temp_record: Option<&'a Path>,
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
            keep_source: false,
            temp_nonce: None,
            temp_record: None,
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

fn commit(
    from: &Path,
    to: &Path,
    cap: u64,
    plan: &Plan,
    expect: Option<Expect>,
) -> Result<Landed, CoreError> {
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
    if expect.is_some_and(|e| e.id != src.facts.id || e.size != src.facts.size) {
        return Err(refusal(
            from,
            Reason::Changed,
            "the file is not the one recorded for this move",
        ));
    }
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
    crate::sync::sync_file(dst).map_err(Fail::io)?;
    plan.check_cancel()
}

/// How often a copy looks at its cancel flag (Decision 16: between 8 MiB chunks).
pub(crate) const CANCEL_EVERY: u64 = 8 << 20;

/// A temporary name beside a destination: `.<name>.fin-shm-<pid>-<n>.tmp`, `n` the caller's
/// nonce or else this process's counter.
pub(crate) fn temp_name(name: &std::ffi::OsStr, nonce: Option<u64>) -> std::ffi::OsString {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let mut s = std::ffi::OsString::from(".");
    s.push(name);
    let n = nonce.unwrap_or_else(|| N.fetch_add(1, Ordering::Relaxed));
    s.push(format!(".fin-shm-{}-{n}.tmp", std::process::id()));
    s
}

/// `file`'s birth (creation) time in nanoseconds since the epoch, where its file system keeps one
/// (Linux `statx`'s `btime`, Apple's `st_birthtime`, Windows' creation time): evidence beyond an
/// identity, which a file system reuses once its file is gone (#942 review round 4).
pub fn birth_of(file: &File) -> Option<u128> {
    let created = file.metadata().ok()?.created().ok()?;
    created
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_nanos())
        .filter(|&n| n > 0)
}

/// Writes the copy temporary `file`'s identity `id` to the plan's record ([`TempName::record`]),
/// synced (its folder too, where a folder can be opened): nothing without a record.
pub(crate) fn record_temp(plan: &Plan, id: (u64, u64), file: &File) -> std::io::Result<()> {
    let Some(path) = plan.temp_record else {
        return Ok(());
    };
    let birth = birth_of(file).map(|b| format!(":{b}")).unwrap_or_default();
    let text = format!("{}:{}{birth}\n", id.0, id.1);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = std::path::PathBuf::from(tmp);
    {
        let mut f = File::create(&tmp)?;
        std::io::Write::write_all(&mut f, text.as_bytes())?;
        crate::sync::sync_file(&f)?;
    }
    std::fs::rename(&tmp, path)?;
    #[cfg(unix)]
    if let Some(dir) = path.parent() {
        File::open(dir)?.sync_all()?;
    }
    Ok(())
}

/// Whether `entry` has [`temp_name`]'s form for `file_name` and `pid`:
/// `.<file_name>.fin-shm-<pid>-<digits>.tmp`.
pub(crate) fn is_temp_name_for(
    entry: &std::ffi::OsStr,
    file_name: &std::ffi::OsStr,
    pid: u32,
) -> bool {
    let (Some(e), Some(f)) = (entry.to_str(), file_name.to_str()) else {
        return false;
    };
    let prefix = format!(".{f}.fin-shm-{pid}-");
    let Some(rest) = e.strip_prefix(&prefix) else {
        return false;
    };
    let Some(digits) = rest.strip_suffix(".tmp") else {
        return false;
    };
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

/// Opens a regular file at `target` below the pinned `root` (verifying `root_id` and walking from
/// the filesystem/volume root without following links) for reading (`Ok(None)` when missing or
/// non-file; `SHM_REFUSED {reason: escapes}` if any parent folder is a link or changed).
pub fn open_confined_for_read(
    root: &Path,
    root_id: Option<(u64, u64)>,
    target: &Path,
) -> Result<Option<File>, CoreError> {
    if !target.is_absolute() || !root.is_absolute() {
        return Err(refusal(
            target,
            Reason::NotAbsolute,
            "the destination and confining folder must be absolute paths",
        ));
    }
    os::open_confined_for_read(root, root_id, target).map_err(|f| to_error(target, f))
}

/// Whether any entry exists at `target` below the pinned `root` (refuses swapped parent folders
/// as `SHM_REFUSED {reason: escapes}`; never follows a link at the leaf).
pub fn confined_entry_exists(
    root: &Path,
    root_id: Option<(u64, u64)>,
    target: &Path,
) -> Result<bool, CoreError> {
    if !target.is_absolute() || !root.is_absolute() {
        return Err(refusal(
            target,
            Reason::NotAbsolute,
            "the destination and confining folder must be absolute paths",
        ));
    }
    os::confined_entry_exists(root, root_id, target).map_err(|f| to_error(target, f))
}

/// Lists and unlinks regular commit-temporary files for `target` and `pid` strictly through a
/// no-follow folder handle walked from the filesystem/volume root (and verifying `root_id` at
/// `root` when given). Returns the removed paths, sorted.
pub fn sweep_export_temporaries(
    target: &Path,
    pid: u32,
    root: Option<&Path>,
    root_id: Option<(u64, u64)>,
) -> Result<Vec<std::path::PathBuf>, CoreError> {
    if !target.is_absolute() || root.is_some_and(|r| !r.is_absolute()) {
        return Err(refusal(
            target,
            Reason::NotAbsolute,
            "the destination (and confining folder) must be absolute paths",
        ));
    }
    os::sweep_export_temporaries(target, pid, root, root_id).map_err(|f| to_error(target, f))
}
