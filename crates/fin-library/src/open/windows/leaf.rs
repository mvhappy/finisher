//! The contained open (#870): inside an AppContainer a media worker is granted each original
//! (`WorkerScope::Cold { sources }`, per file) and its library roots `READ`, which lacks the
//! `FILE_TRAVERSE` the root's handle asks for, and none of the folders above them, so
//! [`super::open`]'s first step, the root by its path, is refused (`ERROR_ACCESS_DENIED`). Only
//! then, and only in a container, the file is opened **by its full path** instead: the token
//! holds `SeChangeNotifyPrivilege` (every AppContainer token keeps it), so Windows checks no
//! folder on the way, and the file's own ACL decides; the container reaches only what it was
//! granted. The same checks as the walk, from the handles alone:
//!
//! 1. **The leaf as itself** (`FILE_OPEN_REPARSE_POINT`, attributes only): a name-surrogate
//!    reparse point (symlink, junction, mount point) is [`OpenError::NameSurrogate`], a
//!    placeholder [`OpenError::CloudOnly`] unless `hydrate`, a directory [`OpenError::Changed`];
//!    a name that is gone with a stub there is `CloudOnly`, else [`OpenError::NotFound`].
//! 2. **Open for data** without `FILE_OPEN_REPARSE_POINT` (data-bearing filters serve it), the
//!    walk's access, share and options; its tag and recall bits checked again.
//! 3. **Where it is:** the handle's final path must be the requested one: a link or mounted
//!    folder anywhere above the leaf (or a short name) gives another path and is
//!    `NameSurrogate`, a leaf of another name (its short name) `Changed`. The volume part
//!    (`\\?\C:`) is compared without case; the rest matches without case only when the
//!    binding has a file id: in a case-sensitive folder a junction `A` to its sibling `a` gives
//!    the same final path but for case, and only the id then says it is the bound file. With no
//!    id, a path spelled otherwise than on disk is `NameSurrogate`. Then the id must be the
//!    leaf's from step 1, and size, mtime and id `expect`'s. A catalogued device must be the
//!    handle's volume; with none the volume is not checked further (the root, whose volume the
//!    walk compares, cannot be opened here), so a folder mounted on the way that keeps the
//!    requested final path is crossed as the walk crosses a nested mount.
//!
//! Stricter than the walk in one way: the walk resolves links in the root's own path (the
//! owner's canonical root); here none may be on the way. The host spells every binding
//! canonically (fin-node `locate.rs` resolves an absolute original; library roots are
//! canonical), so no binding it writes is refused for it. A relative original keeps its stored
//! spelling, which NTFS and ReFS bindings carry a file id for, so its case does not refuse it.

use std::fs::File;
use std::io;
use std::os::windows::io::OwnedHandle;
use std::path::{Component, Path};

use windows_sys::Wdk::Storage::FileSystem::{
    FILE_OPEN_FOR_BACKUP_INTENT, FILE_OPEN_REPARSE_POINT, FILE_SYNCHRONOUS_IO_NONALERT,
};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, HANDLE};
use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TokenIsAppContainer};
use windows_sys::Win32::Storage::FileSystem::{FILE_NAME_NORMALIZED, FILE_NAME_OPENED};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

use super::{is_placeholder, is_surrogate, map_error};
use crate::open::stub_names;
use crate::source::win;
use crate::source::windows::{WinDir, open_root_dir};
use crate::types::{Expect, OpenError};

/// `VOLUME_NAME_DOS` (0): the final path as `\\?\C:\…` or `\\?\UNC\server\share\…`.
const VOLUME_NAME_DOS: u32 = 0;

/// The leaf opened as itself: never through its reparse point, a file or a directory.
const LEAF_OPTIONS: u32 =
    FILE_OPEN_REPARSE_POINT | FILE_SYNCHRONOUS_IO_NONALERT | FILE_OPEN_FOR_BACKUP_INTENT;

#[cfg(feature = "test-hooks")]
thread_local! {
    static PRETEND: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static BETWEEN: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
}

/// Runs `f` once, on this thread, between the next contained open's leaf open and its open for
/// data (test hook: to swap the file or a folder above it in between).
#[cfg(feature = "test-hooks")]
pub fn between_leaf_opens(f: impl FnOnce() + 'static) {
    BETWEEN.with(|b| *b.borrow_mut() = Some(Box::new(f)));
}

fn between() {
    #[cfg(feature = "test-hooks")]
    if let Some(f) = BETWEEN.with(|b| b.borrow_mut().take()) {
        f();
    }
}

/// From now on, on this thread, [`crate::open_for_read`] acts as in an AppContainer that may
/// not open the root (test hook): it opens the file by its full path.
#[cfg(feature = "test-hooks")]
pub fn pretend_contained(on: bool) {
    PRETEND.with(|p| p.set(on));
}

fn pretends() -> bool {
    #[cfg(feature = "test-hooks")]
    if PRETEND.with(std::cell::Cell::get) {
        return true;
    }
    false
}

/// Whether this process runs in an AppContainer (`TokenIsAppContainer`), asked once. The same
/// question as `fin-shm`'s `open::windows::anchor::contained`.
fn contained() -> bool {
    static IN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *IN.get_or_init(|| {
        let mut token: HANDLE = std::ptr::null_mut();
        // SAFETY: the current process's pseudo handle and an out pointer.
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
            return false;
        }
        let (mut is, mut len) = (0u32, 0u32);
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

/// The root's handle, or `None` when the file is to be opened by its full path: the root is
/// refused and this process is in an AppContainer (or a test pretends so).
pub(super) fn root_or_leaf(root: &Path) -> Result<Option<WinDir>, OpenError> {
    if pretends() {
        return Ok(None);
    }
    match open_root_dir(root) {
        Ok(d) => Ok(Some(d)),
        Err(e) if e.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32) && contained() => Ok(None),
        Err(e) => Err(map_error(e)),
    }
}

fn invalid(msg: &'static str) -> OpenError {
    OpenError::Io(io::Error::new(io::ErrorKind::InvalidInput, msg))
}

/// `root` and the chain below it as one verbatim path (`\\?\C:\…`), without the NUL.
fn full_path(root: &Path, dir: &[Vec<u8>], name: &[u8]) -> Result<Vec<u16>, OpenError> {
    if !root.is_absolute()
        || root
            .components()
            .any(|c| matches!(c, Component::CurDir | Component::ParentDir))
    {
        return Err(invalid(
            "the root is not an absolute path without `.` or `..`",
        ));
    }
    let mut p = win::verbatim(root);
    p.pop();
    while p.last() == Some(&u16::from(b'\\')) {
        p.pop();
    }
    for c in dir.iter().map(Vec::as_slice).chain([name]) {
        p.push(u16::from(b'\\'));
        p.extend(win::wide_name(c)?);
    }
    Ok(p)
}

/// A verbatim path in the NT form `NtCreateFile` takes without a parent: `\\?\` → `\??\`.
fn nt_form(full: &[u16]) -> Vec<u16> {
    let mut nt = full.to_vec();
    nt[1] = u16::from(b'?');
    nt[2] = u16::from(b'?');
    nt
}

/// `NtCreateFile` of `full` with no parent (`RootDirectory` null: the name is the absolute NT
/// path).
fn by_path(full: &[u16], access: u32, options: u32) -> io::Result<OwnedHandle> {
    win::nt_open(std::ptr::null_mut(), &nt_form(full), access, options)
}

/// A missing file with a stub there for it is cloud-only; else it is gone.
fn missing(full: &[u16], name: &[u8]) -> OpenError {
    let cut = full
        .iter()
        .rposition(|&c| c == u16::from(b'\\'))
        .unwrap_or(0);
    for stub in stub_names(name) {
        let Ok(w) = win::wide_name(&stub) else {
            continue;
        };
        let mut p = full[..=cut].to_vec();
        p.extend(w);
        let h = by_path(&p, win::FILE_READ_ATTRIBUTES_ONLY, LEAF_OPTIONS);
        if h.is_ok_and(|h| win::size(&h).is_ok_and(|(_, dir)| !dir)) {
            return OpenError::CloudOnly;
        }
    }
    OpenError::NotFound
}

fn fold(w: &[u16]) -> String {
    String::from_utf16_lossy(w).to_lowercase()
}

/// The length of `p`'s volume part: `\\?\C:` or `\\?\UNC\server\share`.
fn volume_len(p: &[u16]) -> usize {
    let unc = p
        .get(4..8)
        .is_some_and(|s| String::from_utf16_lossy(s).eq_ignore_ascii_case("UNC\\"));
    let nth = if unc { 5 } else { 3 };
    p.iter()
        .enumerate()
        .filter(|(_, c)| **c == u16::from(b'\\'))
        .nth(nth)
        .map_or(p.len(), |(i, _)| i)
}

/// Whether the handle's final path `at` is `full`: `Ok(true)` when it is but for the volume
/// part's case, `Ok(false)` when it is only without case, `Changed` when only the leaf's name
/// differs, else `NameSurrogate` (something on the way leads elsewhere).
fn same_place(full: &[u16], at: &[u16]) -> Result<bool, OpenError> {
    let (i, j) = (volume_len(full), volume_len(at));
    if full[i..] == at[j..] && fold(&full[..i]) == fold(&at[..j]) {
        return Ok(true);
    }
    let (want, got) = (fold(full), fold(at));
    if want == got {
        return Ok(false);
    }
    let parent = |s: &str| s.rsplit_once('\\').map(|(d, _)| d.to_owned());
    if parent(&want) == parent(&got) {
        return Err(OpenError::Changed);
    }
    Err(OpenError::NameSurrogate)
}

/// The handle's final path in the DOS form (normalised where the file system can).
fn dos_path(h: &OwnedHandle) -> io::Result<Vec<u16>> {
    win::final_path(h, FILE_NAME_NORMALIZED | VOLUME_NAME_DOS)
        .or_else(|_| win::final_path(h, FILE_NAME_OPENED | VOLUME_NAME_DOS))
}

/// Opens `root\dir…\name` by its full path (module docs).
pub(super) fn open(
    root: &Path,
    dir: &[Vec<u8>],
    name: &[u8],
    expect: &Expect,
    hydrate: bool,
) -> Result<File, OpenError> {
    let full = full_path(root, dir, name)?;
    // 1. The leaf as itself.
    let leaf = match by_path(&full, win::FILE_READ_ATTRIBUTES_ONLY, LEAF_OPTIONS).map_err(map_error)
    {
        Ok(h) => h,
        Err(OpenError::NotFound) => return Err(missing(&full, name)),
        Err(e) => return Err(e),
    };
    let (attributes, tag) = win::attribute_tag(&leaf)?;
    if is_surrogate(attributes, tag) {
        return Err(OpenError::NameSurrogate);
    }
    if is_placeholder(attributes) && !hydrate {
        return Err(OpenError::CloudOnly);
    }
    if win::size(&leaf)?.1 {
        return Err(OpenError::Changed);
    }
    let (_, first) = win::file_id(&leaf)?;
    drop(leaf);
    between();

    // 2. Open for data.
    let h = by_path(&full, win::FILE_ACCESS, win::FILE_OPTIONS).map_err(map_error)?;
    let (attributes, tag) = win::attribute_tag(&h)?;
    if is_surrogate(attributes, tag) {
        return Err(OpenError::NameSurrogate);
    }
    if is_placeholder(attributes) && !hydrate {
        return Err(OpenError::CloudOnly);
    }

    // 3. Where it is, and which file.
    if !same_place(&full, &dos_path(&h)?)? && expect.file_id.is_none() {
        return Err(OpenError::NameSurrogate);
    }
    let (serial, id) = win::file_id(&h)?;
    if id != first {
        return Err(OpenError::Changed);
    }
    expect.check_volume(&win::dev_string(serial), || true)?;
    let (size, is_dir) = win::size(&h)?;
    let mtime = win::mtime_ns(&h)?;
    if is_dir || !expect.matches(size, mtime, win::id_bytes(id).as_deref()) {
        return Err(OpenError::Changed);
    }
    Ok(File::from(h))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn the_full_path_is_verbatim_and_joined_by_component() {
        let got = full_path(Path::new(r"C:\Users\u\"), &[b"a".to_vec()], b"b.mov").unwrap();
        assert_eq!(String::from_utf16_lossy(&got), r"\\?\C:\Users\u\a\b.mov");
        let unc = full_path(Path::new(r"\\srv\share"), &[], b"f").unwrap();
        assert_eq!(String::from_utf16_lossy(&unc), r"\\?\UNC\srv\share\f");
        assert_eq!(
            String::from_utf16_lossy(&nt_form(&got)),
            r"\??\C:\Users\u\a\b.mov"
        );
        assert!(full_path(Path::new(r"C:\x\..\y"), &[], b"f").is_err());
        assert!(full_path(Path::new(r"x"), &[], b"f").is_err());
        assert!(full_path(Path::new(r"C:\x"), &[], b"a\\b").is_err());
    }

    #[test]
    fn the_final_path_must_be_the_requested_one() {
        let full = w(r"\\?\C:\Lib\a\b.mov");
        assert!(same_place(&full, &w(r"\\?\c:\Lib\a\b.mov")).unwrap());
        assert!(!same_place(&full, &w(r"\\?\c:\lib\A\B.MOV")).unwrap());
        let unc = w(r"\\?\UNC\Srv\Share\a");
        assert!(same_place(&unc, &w(r"\\?\unc\srv\share\a")).unwrap());
        assert!(!same_place(&unc, &w(r"\\?\UNC\Srv\Share\A")).unwrap());
        assert!(matches!(
            same_place(&full, &w(r"\\?\C:\Lib\a\LONGNA~1.MOV")),
            Err(OpenError::Changed)
        ));
        assert!(matches!(
            same_place(&full, &w(r"\\?\D:\elsewhere\a\b.mov")),
            Err(OpenError::NameSurrogate)
        ));
        assert!(matches!(
            same_place(&full, &w(r"\\?\C:\Lib\real\b.mov")),
            Err(OpenError::NameSurrogate)
        ));
    }
}
