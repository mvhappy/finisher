//! A confined commit on Windows (plan 6E Task 14 review; #1057):
//!
//! - **The hold.** `root` is reached from the volume root one segment at a time via
//!   `NtCreateFile(RootDirectory, OBJ_CASE_INSENSITIVE | OBJ_DONT_REPARSE,
//!   FILE_OPEN_REPARSE_POINT)` (so neither `root` nor any moved-and-linked ancestor of `root` is
//!   followed), then every folder below `root` to `to`'s parent is opened or created strictly
//!   relative to its parent handle (`FILE_OPEN` / `FILE_CREATE`, never by-path `CreateDirectoryW`).
//!   Each held folder requests `FILE_TRAVERSE | FILE_READ_ATTRIBUTES | SYNCHRONIZE` (no
//!   `FILE_LIST_DIRECTORY`, so search-only folders stay traversable) and shares
//!   `FILE_SHARE_READ | FILE_SHARE_WRITE` without `FILE_SHARE_DELETE`: `FILE_TRAVERSE` is
//!   share-checked by Windows, so no held folder can be renamed or deleted while the commit runs.
//! - **No by-path creation or cleanup.** Even if an empty held folder has a mount point set in
//!   place (`FSCTL_SET_REPARSE_POINT`), subfolder creation and temporary creation use
//!   `NtCreateFile` relative to the held handle with `OBJ_DONT_REPARSE` and never create entries
//!   in the mount point's target. Every handle is also checked against `GetFinalPathNameByHandleW`
//!   as a defense-in-depth backstop; any cleanup deletes strictly through open handles
//!   (`FileDispositionInfoEx` / `FileDispositionInfo`), never by path.
//! - **Links are name surrogates** ([`crate::reparse::walk_kind`]): a folder with another reparse
//!   tag (OneDrive Files On-Demand's `CLOUD*`) is held as an ordinary folder.
//! - **A refused commit removes the folders its walk made**, deepest first, each reopened
//!   relative to its parent's handle and deleted only when it still has the file ID it was made
//!   with and is no link; anything else is left and reported (`cleanup_failed`).
//! - **The move is relative to the held folder's handle** (`FILE_RENAME_INFORMATION.RootDirectory`
//!   via `NtSetInformationFile`, bare name), and **never replaces**: a confined commit asked to
//!   replace is refused `ReplaceUnsupported` when a file is there (fail closed until plan 6E
//!   Batch G runs it on a host; `finisherd` refuses every Windows `--overwrite` onto a file first).

use std::fs::File;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::path::{Component, Path};

use windows_sys::Wdk::Storage::FileSystem::{FILE_CREATE, FILE_NON_DIRECTORY_FILE, FILE_OPEN};
use windows_sys::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, ERROR_FILE_EXISTS, ERROR_NOT_SAME_DEVICE, GENERIC_WRITE, HANDLE,
};
use windows_sys::Win32::Storage::FileSystem::{DELETE, FILE_READ_ATTRIBUTES};

use super::confined_nt::{
    DIR_ALL_SHARE, DIR_HOLD_SHARE, DIR_OPTS, DIR_TRAVERSE, below, child_of, delete_now, escapes,
    is_missing, nt_create_rel, same_path, shown, walk_facts, walk_root,
};
use super::{Landed, Opened, Plan, copy_exact, final_path, info, record_temp, temp_name};
use crate::checks::{Fail, Kind, Reason, check_file};

mod sweep;
pub(crate) use sweep::{delete_matching, remove, remove_matching};

/// An OS error `f` with the commit's step that failed named first (the error alone does not say
/// which call of the copy or move refused); a refusal of its own reason is left as it is.
fn step(what: &str, f: Fail) -> Fail {
    if f.reason != Reason::Io {
        return f;
    }
    Fail {
        message: format!("{what}: {}", f.message),
        ..f
    }
}

/// `f` with what became of something the commit made: removed, or where it may remain.
fn with_removal(f: Fail, h: &impl AsRawHandle, what: &str, at: &str) -> Fail {
    match delete_now(h) {
        Ok(()) => Fail {
            message: format!("{}; {what} was removed", f.message),
            ..f
        },
        Err(e) => f.with_cleanup_failed(format!(
            "; {what} could not be removed ({e}); it may remain at {at}"
        )),
    }
}

/// An escape found after something was made outside: removed by handle, or reported where it may
/// remain.
fn escaped_and_removed(h: &impl AsRawHandle, what: &str, at: &str) -> Fail {
    match delete_now(h) {
        Ok(()) => escapes(format!(
            "{what} landed outside the folder the commit is confined to ({at}); it was removed"
        )),
        Err(e) => escapes(format!(
            "{what} landed outside the folder the commit is confined to"
        ))
        .with_cleanup_failed(format!(
            " and could not be removed ({e}); it may remain at {at}"
        )),
    }
}

/// Removes an empty folder newly created below `parent` strictly relative to `parent`'s handle
/// (never by path), and only when what is there now is that folder: no link, and the file ID it
/// had when it was made (`made_id`; unknown, it is left), so a folder or junction swapped in
/// under its name is never deleted.
fn remove_made_rel(
    f: Fail,
    parent: &OwnedHandle,
    seg: &[u16],
    made_id: Option<(u64, u64)>,
) -> Fail {
    match nt_create_rel(
        parent,
        seg,
        DELETE | FILE_READ_ATTRIBUTES,
        DIR_ALL_SHARE,
        FILE_OPEN,
        DIR_OPTS,
    )
    .and_then(|h| {
        let now = walk_facts(&h)?;
        if now.kind != Kind::Dir || Some(now.id) != made_id {
            return Err(escapes("it is no longer the folder the commit made"));
        }
        delete_now(&h).map_err(Fail::io)
    }) {
        Ok(()) => Fail {
            message: format!("{}; the folder made there was removed", f.message),
            ..f
        },
        Err(e) => f.with_cleanup_failed(format!(
            "; the folder made there could not be removed ({}); it may remain at {}",
            e.message,
            shown(seg)
        )),
    }
}

/// The backstop after the move: the file behind `file` must sit below `root`; any failure to show
/// it is an escape and the file is deleted through its handle.
fn backstop(file: &File, root: &[u16], to: &Path) -> Result<(), Fail> {
    match final_path(file) {
        Ok(f) if below(&f, root) => Ok(()),
        Ok(f) => Err(escaped_and_removed(file, "the file", &shown(&f))),
        Err(_) => Err(escaped_and_removed(
            file,
            "the file",
            &to.display().to_string(),
        )),
    }
}

/// A held folder below the root: its name and, when the walk made it, `Some` of its file ID then
/// (`None` inside when it could not be read: such a folder is never removed).
type Walked = (Vec<u16>, Option<Option<(u64, u64)>>);

/// The held folders, root first, with the root's and the last folder's final paths, and per
/// folder below the root what [`Walked`] records.
struct Held {
    folders: Vec<OwnedHandle>,
    walked: Vec<Walked>,
    root_path: Vec<u16>,
    last_path: Vec<u16>,
}

/// Opens `seg` relative to `parent` with the hold's access and share; when missing, creates it
/// relative to `parent` (`FILE_CREATE`, never by path). Answers `(handle, made)`.
fn open_or_make_rel(parent: &OwnedHandle, seg: &[u16]) -> Result<(OwnedHandle, bool), Fail> {
    match nt_create_rel(
        parent,
        seg,
        DIR_TRAVERSE,
        DIR_HOLD_SHARE,
        FILE_OPEN,
        DIR_OPTS,
    ) {
        Err(f) if is_missing(&f) => {}
        other => return other.map(|h| (h, false)),
    }
    match nt_create_rel(
        parent,
        seg,
        DIR_TRAVERSE,
        DIR_HOLD_SHARE,
        FILE_CREATE,
        DIR_OPTS,
    ) {
        Ok(h) => Ok((h, true)),
        Err(f)
            if matches!(
                f.cause.as_ref().and_then(io::Error::raw_os_error),
                Some(c) if c == ERROR_ALREADY_EXISTS as i32 || c == ERROR_FILE_EXISTS as i32
            ) =>
        {
            nt_create_rel(
                parent,
                seg,
                DIR_TRAVERSE,
                DIR_HOLD_SHARE,
                FILE_OPEN,
                DIR_OPTS,
            )
            .map(|h| (h, false))
        }
        Err(f) => Err(f),
    }
}

/// Walks from the volume root to `root` (verifying `root_id` and refusing any link on the way),
/// then opens or makes each subfolder from `root` to `to`'s parent relative to its parent handle.
fn hold(root: &Path, root_id: Option<(u64, u64)>, to: &Path) -> Result<Held, Fail> {
    let dir = to.parent().ok_or_else(|| {
        Fail::new(
            Reason::NotAbsolute,
            "the destination needs a directory and a name",
        )
    })?;
    let rel = dir.strip_prefix(root).map_err(|_| {
        escapes("the destination is not inside the folder the commit is confined to")
    })?;
    let mut segs: Vec<Vec<u16>> = Vec::new();
    for c in rel.components() {
        let Component::Normal(seg) = c else {
            return Err(escapes(
                "the destination's folder has a `.` or `..` segment",
            ));
        };
        segs.push(seg.encode_wide().collect());
    }
    let (root_h, root_path) = walk_root(root, root_id, DIR_TRAVERSE, DIR_HOLD_SHARE)?;
    let mut folders: Vec<OwnedHandle> = Vec::with_capacity(1 + segs.len());
    // Per held folder below the root: its name and, when this walk made it, its file ID then.
    let mut walked: Vec<Walked> = Vec::with_capacity(segs.len());
    let mut prev = root_path.clone();
    folders.push(root_h);
    crate::hooks::run_after_confined_hold(0);
    for seg in segs {
        let parent = folders
            .last()
            .ok_or_else(|| escapes("no parent folder was held"))?;
        let (opened, made) = match open_or_make_rel(parent, &seg) {
            Ok(v) => v,
            Err(f) => return Err(unwind(f, folders, walked)),
        };
        // The handle `FILE_CREATE` answered is the folder made: its ID is the one to remove.
        let made = made.then(|| info(&opened).ok().map(|i| i.id));
        match checked(&opened, &prev, &seg) {
            Ok(here) => prev = here,
            Err(f) => {
                drop(opened);
                let f = match made {
                    Some(id) => remove_made_rel(f, parent, &seg, id),
                    None => f,
                };
                return Err(unwind(f, folders, walked));
            }
        }
        folders.push(opened);
        walked.push((seg, made));
        crate::hooks::run_after_confined_hold(folders.len() - 1);
    }
    Ok(Held {
        folders,
        walked,
        root_path,
        last_path: prev,
    })
}

/// A held folder's checks: a folder, no name-surrogate reparse point, at the final path its walk expects (the
/// child `seg` of `prev`). Answers its final path.
fn checked(opened: &OwnedHandle, prev: &[u16], seg: &[u16]) -> Result<Vec<u16>, Fail> {
    match walk_facts(opened)?.kind {
        Kind::Dir => {}
        Kind::Link => {
            return Err(escapes(format!(
                "the folder `{}` on the way to the destination is a reparse point",
                shown(seg)
            )));
        }
        _ => {
            return Err(Fail::new(
                Reason::NotRegular,
                format!(
                    "`{}` on the way to the destination is not a folder",
                    shown(seg)
                ),
            ));
        }
    }
    let here = final_path(opened)?;
    if !same_path(&child_of(prev, seg), &here) {
        return Err(escapes(format!(
            "the folder `{}` on the way to the destination is not where it was walked",
            shown(&here)
        )));
    }
    Ok(here)
}

/// `f` after letting go of a refused walk's held folders, deepest first, removing each one the
/// walk made relative to its parent's handle (a held folder shares no delete, so it is closed
/// before its removal).
fn unwind(mut f: Fail, mut folders: Vec<OwnedHandle>, mut walked: Vec<Walked>) -> Fail {
    while let Some((seg, made)) = walked.pop() {
        drop(folders.pop());
        if let (Some(id), Some(parent)) = (made, folders.last()) {
            f = remove_made_rel(f, parent, &seg, id);
        }
    }
    f
}

/// Moves the file behind `h` to `name` in the held folder `dir`, relative to its handle, never
/// replacing a file there.
fn move_into(h: &File, dir: &OwnedHandle, name: &[u16]) -> Result<(), io::Error> {
    super::rename_relative(h, dir.as_raw_handle() as HANDLE, name, false)
}

/// A refused move: `ReplaceUnsupported` when the commit was asked to replace and a file is there
/// (fail closed until Batch G), `Exists` when it was not, else the OS's error.
fn move_refusal(e: io::Error, plan: &Plan) -> Fail {
    let exists = matches!(
        e.raw_os_error(),
        Some(c) if c == ERROR_ALREADY_EXISTS as i32 || c == ERROR_FILE_EXISTS as i32
    );
    match (exists, plan.replace) {
        (true, true) => Fail::new(
            Reason::ReplaceUnsupported,
            "an export does not replace a file on Windows yet; remove the existing file or export under a new name",
        ),
        (true, false) => Fail::new(
            Reason::Exists,
            "the destination exists and the commit does not replace it",
        ),
        _ => Fail::io(e),
    }
}

pub(super) fn commit(
    src: &Opened,
    root: &Path,
    to: &Path,
    cap: u64,
    plan: &Plan,
) -> Result<Landed, Fail> {
    let held = hold(root, plan.confine_id, to)?;
    crate::hooks::run_after_confined_walk();
    // A refused commit also removes the (empty) folders its walk made, so a refusal that says
    // nothing was written is true; one it cannot remove is reported (`cleanup_failed`).
    commit_held(src, &held, to, cap, plan).map_err(|f| unwind(f, held.folders, held.walked))
}

/// The move or copy into the held destination folder: answers the identity of the file now at
/// `to`, from the handle moved or written.
fn commit_held(
    src: &Opened,
    held: &Held,
    to: &Path,
    cap: u64,
    plan: &Plan,
) -> Result<Landed, Fail> {
    let dir = held
        .folders
        .last()
        .ok_or_else(|| escapes("no folder was held"))?;
    let name: Vec<u16> = to
        .file_name()
        .ok_or_else(|| Fail::new(Reason::NotAbsolute, "the destination needs a name"))?
        .encode_wide()
        .collect();
    if !plan.copy {
        // The test hooks' link fallback stands for a volume that cannot take the move: a copy
        // across, as on another volume.
        let before = super::super::birth_of(&src.file);
        let moved = if crate::hooks::link_fallback_forced() {
            Err(io::Error::from_raw_os_error(ERROR_NOT_SAME_DEVICE as i32))
        } else {
            move_into(&src.file, dir, &name)
        };
        match moved {
            Ok(()) => {
                backstop(&src.file, &held.root_path, to)?;
                super::keep_birth(&src.file, before);
                let verdict = info(&src.file).and_then(|now| check_file(&now, cap));
                if verdict.is_err() {
                    let _ = delete_now(&src.file);
                }
                return verdict.map(|()| Landed::of(src.facts.id, &src.file));
            }
            Err(e) if e.raw_os_error() == Some(ERROR_NOT_SAME_DEVICE as i32) => {}
            Err(e) => return Err(step("moving the file into place", move_refusal(e, plan))),
        }
    }
    plan.check_cancel()?;
    // Create the temporary strictly relative to the held folder's handle (`OBJ_DONT_REPARSE`,
    // `FILE_OPEN_REPARSE_POINT`, sharing nothing), never by path.
    let tmp_name: Vec<u16> = temp_name(to.file_name().unwrap_or_default(), plan.temp_nonce)
        .encode_wide()
        .collect();
    let mut out = File::from(
        nt_create_rel(
            dir,
            &tmp_name,
            GENERIC_WRITE | DELETE | FILE_READ_ATTRIBUTES,
            0,
            FILE_CREATE,
            FILE_NON_DIRECTORY_FILE,
        )
        .map_err(|f| step("creating the copy's temporary", f))?,
    );
    let expected_tmp = child_of(&held.last_path, &tmp_name);
    match final_path(&out) {
        Ok(p) if same_path(&expected_tmp, &p) => {}
        Ok(p) => {
            return Err(escaped_and_removed(
                &out,
                "the copy's temporary",
                &shown(&p),
            ));
        }
        Err(_) => {
            return Err(escaped_and_removed(
                &out,
                "the copy's temporary",
                &shown(&expected_tmp),
            ));
        }
    }
    // Its creation time, which its rename may change (tunnelling): set back after it.
    let temp_birth = super::super::birth_of(&out);
    // Its identity recorded before anything is written (`TempName::record`).
    if let Err(f) = info(&out).and_then(|f| record_temp(plan, f.id, &out).map_err(Fail::io)) {
        return Err(with_removal(
            step("recording the temporary", f),
            &out,
            "the copy's temporary",
            &shown(&expected_tmp),
        ));
    }
    let mut id = (0, 0);
    let done = copy_exact(&src.file, src.facts.size, &mut out, plan)
        .map_err(|f| step("copying into the temporary", f))
        .and_then(|()| {
            crate::sync::sync_file(&out).map_err(|e| step("syncing the temporary", Fail::io(e)))
        })
        .and_then(|()| {
            info(&out)
                .map(|f| id = f.id)
                .map_err(|f| step("reading the temporary's identity", f))
        })
        .and_then(|()| {
            move_into(&out, dir, &name)
                .map_err(|e| step("moving the temporary into place", move_refusal(e, plan)))
        });
    if let Err(f) = done {
        // Test hooks: a cancelled copy stopped as a killed process stops, its temporary left.
        if f.reason == Reason::Cancelled && crate::hooks::abandons_cancelled() {
            return Err(f);
        }
        return Err(with_removal(
            f,
            &out,
            "the copy's temporary",
            &shown(&expected_tmp),
        ));
    }
    backstop(&out, &held.root_path, to)?;
    super::keep_birth(&out, temp_birth);
    // Its birth from the handle written, after its move (#942 review round 5: tunnelling).
    let landed = Landed::of(id, &out);
    drop(out);
    // The source was opened with `DELETE` for this (`Mode::CopyOut`). A failure leaves the job's
    // output beside a committed export, which the caller's rerun removes (Decision 16): not an
    // error of the commit.
    if !plan.keep_source {
        let _ = delete_now(&src.file);
    }
    Ok(landed)
}
