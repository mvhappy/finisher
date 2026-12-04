//! The Windows opener: every segment from the volume root down is opened with
//! `FILE_FLAG_OPEN_REPARSE_POINT` (so a junction, symlink or other reparse point is seen, not
//! followed) and refused if it is one; the walk's directory handles have attribute access only,
//! which Windows does not check against share modes, so holding them does **not** stop an
//! ancestor being renamed or replaced meanwhile: what catches a redirected open is the last
//! check, the file's final path (`GetFinalPathNameByHandleW`), which must be the walked one. The
//! file must be a disk file (`GetFileType`), not a directory, device or reparse point. A
//! confined commit (`confined.rs`) holds its folders with share-checked access, which stops a
//! rename or a delete of them but not a reparse point set in place on an empty one, so it moves
//! the file relative to the held folder's handle, verifies every handle it opens by its final
//! path, never replaces, and checks the moved file's final path as a backstop.
//!
//! Inside an AppContainer the walk starts at the job directory instead of the volume root
//! (`anchor.rs`, #870): the container may open none of server data's ancestors. Below the anchor
//! every segment is checked as here, and the file's final path is still the whole walked one.
//!
//! A **read** whose path has no anchor (a cache entry, a plugin call's `in/`) and whose walk the
//! container is refused opens the file by its full path instead (`anchor::by_full_path`): the
//! same leaf open and the same final-path check, so a link anywhere on the way is still `Link`.
//! A path through an anchor never does: a refusal there (of the anchor or below it) stands.
//!
//! The final path must be the requested one exactly, but for the volume part's case
//! (`spelling.rs`): a junction to a sibling that differs only in case, in a case-sensitive
//! folder, is `Link`, and so is a path spelled otherwise than on disk. The host hands out
//! canonical paths (server data through the native real path, job directories resolved).
//!
//! The refusal tests for junctions and reparse points are `#[cfg(windows)]` and need a Windows
//! run (`tests/refusals.rs`, `tests/anchor_windows.rs`).

use std::ffi::OsString;
use std::fs::File;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::FileTimesExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Component, Path, Prefix};

use windows_sys::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, ERROR_NOT_SAME_DEVICE, ERROR_SHARING_VIOLATION, GENERIC_READ,
    GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, CREATE_NEW, CreateDirectoryW, CreateFileW, DELETE,
    FILE_ATTRIBUTE_DEVICE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TYPE_DISK,
    FILE_WRITE_ATTRIBUTES, GetFileInformationByHandle, GetFileType, GetFinalPathNameByHandleW,
    MOVEFILE_WRITE_THROUGH, MoveFileExW, OPEN_EXISTING, ReOpenFile,
};

use super::{Landed, Mode, Opened, Plan, copy_exact, record_temp, temp_name};

pub(crate) mod anchor;
mod confined;
mod confined_nt;
mod rename;
mod spelling;
use crate::checks::{Facts, Fail, Kind, Reason, check_file};
use rename::{delete_on_close, rename_handle, rename_relative};

/// Nothing: a Windows move works on the checked handle itself.
pub(crate) struct Anchor;

/// A walk's held folders and the file's full verbatim path.
type Walked = Result<(Vec<OwnedHandle>, Vec<u16>), Fail>;

fn wide(s: &[u16]) -> Vec<u16> {
    let mut v = s.to_vec();
    v.push(0);
    v
}

fn last_error() -> Fail {
    let e = io::Error::last_os_error();
    if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32) {
        return Fail {
            reason: Reason::Busy,
            message: "another handle has the file or a directory on its path open".into(),
            cause: Some(e),
            cleanup_failed: false,
        };
    }
    Fail::io(e)
}

fn create_file(
    path: &[u16],
    access: u32,
    share: u32,
    disposition: u32,
    flags: u32,
) -> Result<OwnedHandle, Fail> {
    let p = wide(path);
    // SAFETY: a NUL-terminated wide string; no security attributes or template.
    let h: HANDLE = unsafe {
        CreateFileW(
            p.as_ptr(),
            access,
            share,
            std::ptr::null(),
            disposition,
            flags,
            std::ptr::null_mut(),
        )
    };
    if h == INVALID_HANDLE_VALUE {
        return Err(last_error());
    }
    // SAFETY: `CreateFileW` returned a new handle that we own.
    Ok(unsafe { OwnedHandle::from_raw_handle(h as _) })
}

fn info(h: &impl AsRawHandle) -> Result<Facts, Fail> {
    // SAFETY: plain data, filled by the call.
    let mut i: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: a valid handle and out pointer.
    if unsafe { GetFileInformationByHandle(h.as_raw_handle() as HANDLE, &mut i) } == 0 {
        return Err(last_error());
    }
    // SAFETY: a valid handle.
    let disk = unsafe { GetFileType(h.as_raw_handle() as HANDLE) } == FILE_TYPE_DISK;
    let a = i.dwFileAttributes;
    let kind = if a & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        Kind::Link
    } else if a & FILE_ATTRIBUTE_DIRECTORY != 0 {
        Kind::Dir
    } else if a & FILE_ATTRIBUTE_DEVICE != 0 || !disk {
        Kind::Other
    } else {
        Kind::File
    };
    Ok(Facts {
        kind,
        nlink: u64::from(i.nNumberOfLinks),
        size: (u64::from(i.nFileSizeHigh) << 32) | u64::from(i.nFileSizeLow),
        id: (
            u64::from(i.dwVolumeSerialNumber),
            (u64::from(i.nFileIndexHigh) << 32) | u64::from(i.nFileIndexLow),
        ),
    })
}

/// `path` as a verbatim (`\\?\`) path: the volume root, the directory segments and the name.
fn split(path: &Path) -> Result<(Vec<u16>, Vec<Vec<u16>>), Fail> {
    let mut root: Vec<u16> = Vec::new();
    let mut segments = Vec::new();
    for c in path.components() {
        match c {
            Component::Prefix(p) => {
                let s = match p.kind() {
                    Prefix::Disk(d) | Prefix::VerbatimDisk(d) => format!(r"\\?\{}:", d as char),
                    Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
                        format!(
                            r"\\?\UNC\{}\{}",
                            server.to_string_lossy(),
                            share.to_string_lossy()
                        )
                    }
                    _ => {
                        return Err(Fail::new(
                            Reason::NotAbsolute,
                            "the path's prefix is not a drive or a share",
                        ));
                    }
                };
                root = s.encode_utf16().collect();
            }
            Component::RootDir => root.push(u16::from(b'\\')),
            Component::Normal(s) => segments.push(s.encode_wide().collect()),
            Component::CurDir | Component::ParentDir => {
                return Err(Fail::new(
                    Reason::NotAbsolute,
                    "the path has a `.` or `..` segment",
                ));
            }
        }
    }
    if root.len() < 2 {
        return Err(Fail::new(
            Reason::NotAbsolute,
            "the path must start with a drive or a share",
        ));
    }
    Ok((root, segments))
}

fn join(base: &[u16], seg: &[u16]) -> Vec<u16> {
    let mut v = base.to_vec();
    if v.last() != Some(&u16::from(b'\\')) {
        v.push(u16::from(b'\\'));
    }
    v.extend_from_slice(seg);
    v
}

/// `path` as one verbatim path (`\\?\C:\…`), checked as [`split`] checks it.
fn full_path(path: &Path) -> Result<Vec<u16>, Fail> {
    let (root, segments) = split(path)?;
    if segments.is_empty() {
        return Err(Fail::new(Reason::NotRegular, "the path is a root"));
    }
    Ok(segments.iter().fold(root, |acc, s| join(&acc, s)))
}

/// The folders a walk of `path` opens (the volume root first, each a full verbatim path) and the
/// file's name.
fn folders(path: &Path) -> Result<(Vec<Vec<u16>>, Vec<u16>), Fail> {
    let (root, mut segments) = split(path)?;
    let name = segments
        .pop()
        .ok_or_else(|| Fail::new(Reason::NotRegular, "the path is a root"))?;
    let mut dirs = vec![root];
    for s in &segments {
        dirs.push(join(&dirs[dirs.len() - 1], s));
    }
    Ok((dirs, name))
}

/// Opens the volume root (or the deepest recorded job-directory anchor on the path, `anchor.rs`)
/// and every directory segment below it without following a reparse point and without
/// `FILE_SHARE_DELETE`; answers the held handles and the file's full verbatim path. The handles
/// have attribute access only, which is not share-checked: they do not stop a rename; the
/// caller's final-path check (`check_final_path`) catches a redirected open. Also answers whether
/// it started at an anchor, looked up once: `open`'s full-path read is decided by it, so an
/// anchor evicted meanwhile cannot change it.
fn walk_anchored(path: &Path) -> (bool, Walked) {
    let start = folders(path).map(|(dirs, name)| (anchor::start(&dirs), dirs, name));
    match start {
        Ok((start, dirs, name)) => (start.is_some(), walk_from(&dirs, &name, start)),
        Err(f) => (false, Err(f)),
    }
}

fn walk_from(dirs: &[Vec<u16>], name: &[u16], start: Option<(usize, (u64, u64))>) -> Walked {
    let mut held = Vec::with_capacity(dirs.len());
    let cur = &dirs[dirs.len() - 1];
    let mut below = dirs;
    if let Some((at, id)) = start {
        crate::hooks::walk_started(&dirs[at]);
        held.push(anchor::open(&dirs[at], id)?);
        below = &dirs[at + 1..];
    } else if crate::hooks::pretends_contained() {
        // The container's view: no folder above server data opens (`anchor::by_full_path`).
        return Err(Fail::io(io::Error::from_raw_os_error(5)));
    } else {
        crate::hooks::walk_started(&dirs[0]);
    }
    for d in below {
        let flags = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT;
        let h = create_file(
            d,
            FILE_READ_ATTRIBUTES,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            OPEN_EXISTING,
            flags,
        )?;
        let shown = OsString::from_wide(d).to_string_lossy().into_owned();
        match info(&h)?.kind {
            Kind::Dir => {}
            Kind::Link => {
                return Err(Fail::new(
                    Reason::Link,
                    format!("the path segment `{shown}` is a reparse point"),
                ));
            }
            _ => {
                return Err(Fail::new(
                    Reason::NotRegular,
                    format!("the path segment `{shown}` is not a directory"),
                ));
            }
        }
        held.push(h);
    }
    Ok((held, join(cur, name)))
}

/// The handle's final path must be the walked one, exactly but for the volume part's case
/// (`spelling.rs`): nothing redirected the open.
fn check_final_path(h: &OwnedHandle, walked: &[u16]) -> Result<(), Fail> {
    use spelling::{Place, compare};
    match compare(walked, &final_path(h)?) {
        Place::Same => Ok(()),
        Place::CaseOnly => Err(Fail::new(
            Reason::Link,
            "the path is spelled otherwise than on disk, or reached through a link to a sibling of that spelling",
        )),
        Place::Other => Err(Fail::new(
            Reason::Link,
            "the open was redirected away from the walked path",
        )),
    }
}

/// The handle's final path (`GetFinalPathNameByHandleW`, normalised, with the DOS volume name).
fn final_path(h: &impl AsRawHandle) -> Result<Vec<u16>, Fail> {
    let mut buf = vec![0u16; 512];
    loop {
        // SAFETY: a valid handle and a buffer of `buf.len()` u16s; flags 0 = normalised, DOS volume name.
        let n = unsafe {
            GetFinalPathNameByHandleW(
                h.as_raw_handle() as HANDLE,
                buf.as_mut_ptr(),
                buf.len() as u32,
                0,
            )
        };
        if n == 0 {
            return Err(last_error());
        }
        if (n as usize) < buf.len() {
            buf.truncate(n as usize);
            break;
        }
        buf.resize(n as usize + 1, 0);
    }
    Ok(buf)
}

fn finish(h: OwnedHandle, walked: &[u16], held: Vec<OwnedHandle>) -> Result<Opened, Fail> {
    let facts = info(&h)?;
    if facts.kind != Kind::File {
        check_file(&facts, u64::MAX)?;
    }
    check_final_path(&h, walked)?;
    drop(held);
    Ok(Opened {
        file: File::from(h),
        facts,
        anchor: Anchor,
    })
}

pub(crate) fn open(path: &Path, mode: Mode) -> Result<Opened, Fail> {
    let (anchored, walked) = walk_anchored(path);
    let (held, full) = match walked {
        Ok(w) => w,
        // A read the container's walk is refused with no anchor on the path: the file by its
        // full path, checked as below (`anchor::by_full_path`).
        Err(f) if mode == Mode::Read && !anchored && anchor::by_full_path(&f) => {
            (Vec::new(), full_path(path)?)
        }
        Err(f) => return Err(f),
    };
    let (access, share) = match mode {
        Mode::Read => (
            GENERIC_READ,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
        ),
        Mode::ReadWrite => (
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
        ),
        // No `FILE_SHARE_WRITE`: a file another handle can still write is `Busy`.
        Mode::Commit => (GENERIC_READ | DELETE, FILE_SHARE_READ),
        Mode::CopyOut => (
            GENERIC_READ | DELETE,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
        ),
    };
    let flags = FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS;
    let h = create_file(&full, access, share, OPEN_EXISTING, flags)?;
    finish(h, &full, held)
}

pub(crate) fn create(path: &Path) -> Result<Opened, Fail> {
    create_with(path, GENERIC_READ | GENERIC_WRITE)
}

/// `create` for a host input (`write_input_from`) only: its handle also holds `DELETE`, so a
/// refused input is discarded through it (`discard`). Every other caller keeps `create`'s
/// access, which a reader or helper opening the file without `FILE_SHARE_DELETE` can share.
pub(crate) fn create_input(path: &Path) -> Result<Opened, Fail> {
    create_with(path, GENERIC_READ | GENERIC_WRITE | DELETE)
}

fn create_with(path: &Path, access: u32) -> Result<Opened, Fail> {
    let (held, full) = walk_anchored(path).1?;
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
    let flags = FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OPEN_REPARSE_POINT;
    let h = create_file(&full, access, share, CREATE_NEW, flags)?;
    finish(h, &full, held)
}

/// Discards a file `create_input` made and the caller still holds: marked for deletion on its
/// own handle, gone when the handle closes, never removed by path (a junction swapped in above
/// it meanwhile cannot redirect the removal). `Err` when the mark failed: the file may remain.
pub(crate) fn discard(created: Opened, _path: &Path) -> Result<(), Fail> {
    let marked = delete_on_close(&created.file);
    drop(created);
    marked.map_err(Fail::io)
}

/// Makes the directory `path` names below the checked walk; one already there is kept when it
/// is a real directory (a retried attempt's), refused when it is a reparse point or a file.
pub(crate) fn create_dir(path: &Path) -> Result<(), Fail> {
    let (held, full) = walk_anchored(path).1?;
    let p = wide(&full);
    // SAFETY: a NUL-terminated wide string; default security attributes.
    if unsafe { CreateDirectoryW(p.as_ptr(), std::ptr::null()) } == 0 {
        let e = io::Error::last_os_error();
        if e.raw_os_error() != Some(ERROR_ALREADY_EXISTS as i32) {
            return Err(Fail::io(e));
        }
    }
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
    let flags = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT;
    let h = create_file(&full, FILE_READ_ATTRIBUTES, share, OPEN_EXISTING, flags)?;
    let kind = info(&h)?.kind;
    drop(held);
    match kind {
        Kind::Dir => Ok(()),
        Kind::Link => Err(Fail::new(Reason::Link, "the directory is a reparse point")),
        _ => Err(Fail::new(Reason::NotRegular, "the path is not a directory")),
    }
}

/// Removes the entry `path` names (a link itself, not its target). The caller has just walked
/// the same path (`create` failed with `Exists`).
pub(crate) fn remove(path: &Path) -> Result<(), Fail> {
    std::fs::remove_file(path).map_err(Fail::io)
}

/// Renames the entry `from` names to `to_name` in the same directory (the caller has just
/// created `from` through the checked walk).
pub(crate) fn rename_within(from: &Path, to_name: &std::ffi::OsStr) -> Result<(), Fail> {
    let to = from.with_file_name(to_name);
    std::fs::rename(from, to).map_err(Fail::io)
}

pub(crate) fn facts(file: &File) -> Result<Facts, Fail> {
    info(file)
}

/// Windows takes no mode: the destination gets its directory's inherited ACL.
pub(crate) fn public_mode() -> Option<u32> {
    None
}

/// Moves `tmp` to `to` without replacing it (`MoveFileExW` without
/// `MOVEFILE_REPLACE_EXISTING`: `ERROR_ALREADY_EXISTS` atomically), or, under the test hook,
/// as a hard link then a removal.
fn move_no_replace(tmp: &Path, to: &Path) -> io::Result<()> {
    if crate::hooks::link_fallback_forced() {
        std::fs::hard_link(tmp, to)?;
        return std::fs::remove_file(tmp);
    }
    let (from, dest) = (wide_path(tmp), wide_path(to));
    // SAFETY: NUL-terminated wide strings.
    if unsafe { MoveFileExW(from.as_ptr(), dest.as_ptr(), MOVEFILE_WRITE_THROUGH) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn wide_path(p: &Path) -> Vec<u16> {
    p.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn move_fail(e: io::Error) -> Fail {
    if e.kind() == io::ErrorKind::AlreadyExists {
        return Fail::new(
            Reason::Exists,
            "the destination exists and the commit does not replace it",
        );
    }
    Fail::io(e)
}

pub(crate) use confined::{remove as remove_confined, remove_matching};

/// Sets the creation time of the file behind `file` back to `birth`, its own from before a rename
/// (#942 review round 7): NTFS and FAT tunnelling give a file moved into a name removed from the
/// same folder within about 15 s the removed file's creation time, and a move a crash left
/// unrecorded is then no longer provably the one its stage recorded. Through a handle reopened
/// for `FILE_WRITE_ATTRIBUTES` alone (the moved handle may lack it; attributes are not
/// share-checked). Best effort: the birth a move answers is read after it either way.
fn keep_birth(file: &File, birth: Option<u128>) {
    let Some(b) = birth else { return };
    if super::birth_of(file) == Some(b) {
        return;
    }
    let Ok(ns) = u64::try_from(b) else { return };
    let created = std::time::UNIX_EPOCH + std::time::Duration::from_nanos(ns);
    // SAFETY: `file` is an open handle for the call; the result is checked before it is owned.
    let h = unsafe {
        ReOpenFile(
            file.as_raw_handle() as HANDLE,
            FILE_WRITE_ATTRIBUTES,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            0,
        )
    };
    if h.is_null() || h == INVALID_HANDLE_VALUE {
        return;
    }
    // SAFETY: `h` is a new, valid handle no one else owns.
    let attrs = unsafe { File::from_raw_handle(h as _) };
    let _ = attrs.set_times(std::fs::FileTimes::new().set_created(created));
}

/// The move (`commit::commit`): answers the identity of the file now at `to`, from its handle, and
/// its birth from that handle after the move where one is held (an unconfined copy is renamed by
/// its path: none).
pub(crate) fn commit(src: &Opened, to: &Path, cap: u64, plan: &Plan) -> Result<Landed, Fail> {
    if let Some(root) = plan.confine {
        return confined::commit(src, root, to, cap, plan);
    }
    if !plan.copy {
        let before = super::birth_of(&src.file);
        match rename_handle(&src.file, to, plan.replace) {
            Ok(()) => {
                keep_birth(&src.file, before);
                // No other handle can write it (no `FILE_SHARE_WRITE`), but a hard link may
                // have been made since the checks.
                let verdict = info(&src.file).and_then(|now| check_file(&now, cap));
                if verdict.is_err() {
                    let _ = delete_on_close(&src.file);
                }
                return verdict.map(|()| Landed::of(src.facts.id, &src.file));
            }
            Err(e) if e.raw_os_error() == Some(ERROR_NOT_SAME_DEVICE as i32) => {}
            Err(e) => return Err(move_fail(e)),
        }
    }
    let (Some(dir), Some(name)) = (to.parent(), to.file_name()) else {
        return Err(Fail::new(
            Reason::NotAbsolute,
            "the destination needs a directory and a name",
        ));
    };
    plan.check_cancel()?;
    let tmp = dir.join(temp_name(name, plan.temp_nonce));
    let mut out = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .map_err(Fail::io)?;
    // Its identity recorded before anything is written (`TempName::record`).
    if let Err(f) = info(&out).and_then(|f| record_temp(plan, f.id, &out).map_err(Fail::io)) {
        drop(out);
        let _ = std::fs::remove_file(&tmp);
        return Err(f);
    }
    let mut id = (0, 0);
    let done = copy_exact(&src.file, src.facts.size, &mut out, plan).and_then(|()| {
        id = info(&out)?.id;
        drop(out);
        if plan.replace {
            std::fs::rename(&tmp, to).map_err(Fail::io)
        } else {
            move_no_replace(&tmp, to).map_err(move_fail)
        }
    });
    if let Err(f) = done {
        // Test hooks: a cancelled copy stopped as a killed process stops, its temporary left.
        if !(f.reason == Reason::Cancelled && crate::hooks::abandons_cancelled()) {
            let _ = std::fs::remove_file(&tmp);
        }
        return Err(f);
    }
    if !plan.keep_source {
        let _ = delete_on_close(&src.file);
    }
    Ok(Landed { id, birth: None })
}

pub(crate) fn open_confined_for_read(
    root: &Path,
    root_id: Option<(u64, u64)>,
    target: &Path,
) -> Result<Option<File>, Fail> {
    confined_nt::open_for_read(root, root_id, target)
}

pub(crate) fn confined_entry_exists(
    root: &Path,
    root_id: Option<(u64, u64)>,
    target: &Path,
) -> Result<bool, Fail> {
    confined_nt::entry_exists(root, root_id, target)
}

pub(crate) fn sweep_export_temporaries(
    target: &Path,
    pid: u32,
    root: Option<&Path>,
    root_id: Option<(u64, u64)>,
) -> Result<Vec<std::path::PathBuf>, Fail> {
    confined_nt::sweep_temps(target, pid, root, root_id)
}
