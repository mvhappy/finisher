//! Where a confined worker's walk starts (#870). An AppContainer may open none of the folders
//! above server data (the user profile's), so a walk from the volume root fails at its first
//! segment. Inside a container [`JobDir::resolve`](crate::JobDir::resolve) cannot open the job
//! directory's parent either; it opens the job directory itself (the broker grants the worker's
//! own capability traverse and attribute reads on it, not inherited, `job_grants::worker`) and
//! records it here as an **anchor**. A walk whose path runs through an anchor opens the anchor
//! first and every segment below it as before:
//!
//! - the anchor is opened with `FILE_FLAG_OPEN_REPARSE_POINT` and must be a directory (a reparse
//!   point is `Link`), the one recorded (its volume and file id: another folder put in its place
//!   is `Changed`), at the path recorded (its final path, case-insensitively: a link swapped in
//!   above it is `Link`; one to the same folder in another case reaches the folder the id pins);
//! - below it every segment keeps its per-segment checks, and the file its final-path check, so
//!   the walked path is the file's from the volume root down.
//!
//! Only a process in an AppContainer records an anchor, and only when the parent is refused
//! (or a test that pretends so, `hooks::pretend_contained`): `finisherd` and unconfined workers
//! walk from the volume root as before.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::OwnedHandle;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, HANDLE};
use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TokenIsAppContainer};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
    FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

use super::{create_file, final_path, info, join, split};
use crate::checks::{Fail, Kind, Reason};

/// At most this many anchors are kept (a warm worker records one per visiting job); the oldest
/// goes first. A path below a forgotten anchor is one with no anchor: its walk starts at the
/// volume root, which the container is refused, so a write fails closed and a read opens by its
/// full path ([`by_full_path`], the exact final-path check).
const MAX_ANCHORS: usize = 64;

struct Anchor {
    /// The final path, lower-cased (Windows compares paths without case).
    key: String,
    id: (u64, u64),
}

static ANCHORS: Mutex<Vec<Anchor>> = Mutex::new(Vec::new());

// Lossy and lowercased, so two paths can share a key: safe only because every use also checks the
// recorded volume and file id (`open`, `start`), which a different directory cannot match.
fn key(w: &[u16]) -> String {
    OsString::from_wide(w).to_string_lossy().to_lowercase()
}

/// Whether this process runs in an AppContainer (`TokenIsAppContainer`), asked once.
pub(crate) fn contained() -> bool {
    static IN: OnceLock<bool> = OnceLock::new();
    *IN.get_or_init(|| {
        let mut token: HANDLE = std::ptr::null_mut();
        // SAFETY: the current process's pseudo handle and an out pointer.
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
            return false;
        }
        let mut is: u32 = 0;
        let mut len = 0u32;
        // SAFETY: a valid token, a u32 buffer of its size and an out length.
        let ok = unsafe {
            GetTokenInformation(
                token,
                TokenIsAppContainer,
                (&raw mut is).cast(),
                size_of::<u32>() as u32,
                &mut len,
            )
        };
        // SAFETY: the token handle opened above.
        unsafe { CloseHandle(token) };
        ok != 0 && is != 0
    })
}

/// Whether a read whose walk failed with `fail`, and started at no anchor (the caller asks only
/// then, from the walk's own lookup), opens its file by its full path instead: the walk was
/// refused (`ERROR_ACCESS_DENIED`) in an AppContainer (or a test pretends one). A path through
/// an anchor never does: a refused anchor, or a folder below it, is not stepped around (the
/// anchor's id check stands). The
/// token holds `SeChangeNotifyPrivilege` (every AppContainer token keeps it: no folder on the
/// way is access-checked), so the file's own ACL decides: the container opens only what it was
/// granted. The open is the walk's leaf open, with `FILE_FLAG_OPEN_REPARSE_POINT` (a reparse
/// point is `Link`), and its final path must still be the whole requested one (a junction or
/// symlink anywhere above is `Link`).
pub(super) fn by_full_path(fail: &Fail) -> bool {
    let denied = fail
        .cause
        .as_ref()
        .is_some_and(|e| e.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32));
    denied && (crate::hooks::pretends_contained() || contained())
}

/// Opens the directory `full` names without following a reparse point: a directory, else
/// `Link` or `NotRegular`.
fn open_dir(full: &[u16]) -> Result<(OwnedHandle, (u64, u64)), Fail> {
    let h = create_file(
        full,
        FILE_READ_ATTRIBUTES,
        FILE_SHARE_READ | FILE_SHARE_WRITE,
        OPEN_EXISTING,
        FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
    )?;
    let shown = OsString::from_wide(full).to_string_lossy().into_owned();
    let facts = info(&h)?;
    match facts.kind {
        Kind::Dir => Ok((h, facts.id)),
        Kind::Link => Err(Fail::new(
            Reason::Link,
            format!("the job directory `{shown}` is a reparse point"),
        )),
        _ => Err(Fail::new(
            Reason::NotRegular,
            format!("the job directory `{shown}` is not a directory"),
        )),
    }
}

/// `f`, the failed final-path query of the job directory `full`, saying so. A container can
/// open a path through an 8.3 alias (`RUNNER~1`: no folder on the way is access-checked) but not
/// resolve it: the normalised final path expands the alias, which takes a listing of the folder
/// holding it, one the container is never granted (a hosted runner's `TEMP`, #870). The worker
/// cannot learn the long name itself, so the host hands it every path in its long form.
fn unresolved(f: Fail, full: &[u16]) -> Fail {
    let alias = full.contains(&u16::from(b'~'));
    let hint = if alias {
        "; a path through an 8.3 short name cannot be resolved inside an AppContainer: the host \
         must hand the worker its long form"
    } else {
        ""
    };
    Fail {
        message: format!("its final path: {}{hint}", f.message),
        ..f
    }
}

/// The job directory `root`, opened itself (never its parent) and recorded as an anchor:
/// answers its final path (verbatim, `\\?\…`), as `canonicalize` of the parent would have
/// resolved the host's own links above it. A reparse point at `root` is refused.
pub(crate) fn record(root: &Path) -> Result<PathBuf, Fail> {
    let (volume, segments) = split(root)?;
    if segments.is_empty() {
        return Err(Fail::new(Reason::NotRegular, "the path is a root"));
    }
    let full = segments.iter().fold(volume, |acc, s| join(&acc, s));
    let (h, id) = open_dir(&full)?;
    let canonical = final_path(&h).map_err(|f| unresolved(f, &full))?;
    let k = key(&canonical);
    let mut anchors = ANCHORS.lock().unwrap_or_else(|e| e.into_inner());
    anchors.retain(|a| a.key != k);
    if anchors.len() >= MAX_ANCHORS {
        anchors.remove(0);
    }
    anchors.push(Anchor { key: k, id });
    Ok(PathBuf::from(OsString::from_wide(&canonical)))
}

/// The index in `dirs` (the walk's folders, volume root first) of the deepest recorded anchor,
/// with its file id.
pub(super) fn start(dirs: &[Vec<u16>]) -> Option<(usize, (u64, u64))> {
    let anchors = ANCHORS.lock().unwrap_or_else(|e| e.into_inner());
    if anchors.is_empty() {
        return None;
    }
    dirs.iter().enumerate().rev().find_map(|(i, d)| {
        let k = key(d);
        anchors.iter().find(|a| a.key == k).map(|a| (i, a.id))
    })
}

/// Opens the anchor `full` for a walk: a directory, not a reparse point, the folder recorded
/// (`id`) and at the path recorded (its final path).
pub(super) fn open(full: &[u16], id: (u64, u64)) -> Result<OwnedHandle, Fail> {
    let (h, now) = open_dir(full)?;
    if now != id {
        return Err(Fail::new(
            Reason::Changed,
            "the job directory is not the one the job started with",
        ));
    }
    let here = final_path(&h)?;
    if key(&here) != key(full) {
        return Err(Fail::new(
            Reason::Link,
            "the job directory was reached through a link",
        ));
    }
    Ok(h)
}
