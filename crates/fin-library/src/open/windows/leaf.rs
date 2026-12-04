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
//!    Where the final path with the DOS volume name is refused (`ERROR_ACCESS_DENIED`: GitHub's
//!    Windows runner refused a container the mount manager's step, #870), the NT one stands in:
//!    its device (`\Device\…`) cannot be named by a drive letter here (the container is
//!    refused that lookup too), so the requested path's own volume part is put in its place and
//!    only the remainder (`\Users\…`; for a share `\server\share\…`) is compared, with the
//!    same rules. This gives up one thing: the proof that the handle is on the volume the
//!    requested letter names, so a link above the leaf to **another volume** at an identical
//!    remainder (junction `C:\Lib` → `D:\Lib`) is no longer `NameSurrogate` by itself. What
//!    still tells is only what the binding carries: a catalogued device (`Expect::dev`: a serial
//!    that differs is `Changed`; with none the volume is not checked), and a file id where both
//!    the binding and the handle have one (ids are per volume, so a match elsewhere is unlikely
//!    but not ruled out); a binding with neither (a font cache read) is held to size and mtime
//!    alone. Only the owner of the folders above can make such a link, and the broker granted
//!    the file by this very path. Any link on the same volume, and a short name, still changes
//!    the remainder. Stricter in two ways: a folder mounted on the way changes the remainder, so
//!    it is `NameSurrogate` here; and only a drive (`\\?\C:`) or share (`\\?\UNC`) path is
//!    placed so: a volume-GUID one (`\\?\Volume{…}`) is refused.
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
    static DENY_DOS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static NT_PLACED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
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

/// From now on, on this thread, the handle's final path with the DOS volume name is refused
/// (`ERROR_ACCESS_DENIED`), as GitHub's Windows runner refused a container (test hook, #870);
/// in a whole process when `FIN_LIBRARY_TEST_DENY_DOS_FINAL_PATH=1` (a worker in a real
/// container).
#[cfg(feature = "test-hooks")]
pub fn deny_dos_final_path(on: bool) {
    DENY_DOS.with(|d| d.set(on));
}

/// How many contained opens on this thread were placed by their NT final path (test hook).
#[cfg(feature = "test-hooks")]
pub fn nt_placed() -> u64 {
    NT_PLACED.with(std::cell::Cell::get)
}

fn denies_dos() -> bool {
    #[cfg(feature = "test-hooks")]
    {
        static ENV: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let env = *ENV.get_or_init(|| {
            std::env::var("FIN_LIBRARY_TEST_DENY_DOS_FINAL_PATH").as_deref() == Ok("1")
        });
        if env || DENY_DOS.with(std::cell::Cell::get) {
            return true;
        }
    }
    false
}

fn count_nt_placed() {
    #[cfg(feature = "test-hooks")]
    NT_PLACED.with(|n| n.set(n.get() + 1));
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
    if denies_dos() {
        return Err(io::Error::from_raw_os_error(ERROR_ACCESS_DENIED as i32));
    }
    win::final_path(h, FILE_NAME_NORMALIZED | VOLUME_NAME_DOS)
        .or_else(|_| win::final_path(h, FILE_NAME_OPENED | VOLUME_NAME_DOS))
}

/// [`same_place`] of the handle `h`: by its DOS final path, or where that is refused by its NT
/// one under `full`'s own volume part (module docs, step 3).
fn same_place_of(full: &[u16], h: &OwnedHandle) -> Result<bool, OpenError> {
    match dos_path(h) {
        Ok(at) => same_place(full, &at),
        Err(e) if e.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32) => {
            let at = under_volume(full, &super::nt_path(h)?).ok_or_else(|| {
                invalid(
                    "the final path with a drive letter is refused, and the path is neither a \
                     drive nor a share path, or the handle's NT final path names no device",
                )
            })?;
            count_nt_placed();
            same_place(full, &at)
        }
        Err(e) => Err(map_error(e)),
    }
}

/// The NT final path `nt` (`\Device\<name>\<rest>`) with `full`'s volume part in place of its
/// device: `\\?\C:` + `\<rest>`, or `\\?\UNC` + `\<rest>` (the redirector's rest is
/// `\server\share\…`). `None` when `nt` names no device, or `full` is neither a drive nor a
/// share path (a volume-GUID one).
fn under_volume(full: &[u16], nt: &[u16]) -> Option<Vec<u16>> {
    let device: Vec<u16> = r"\Device\".encode_utf16().collect();
    let head = nt.get(..device.len())?;
    if fold(head) != fold(&device) {
        return None;
    }
    let name = nt[device.len()..]
        .iter()
        .position(|c| *c == u16::from(b'\\'))
        .unwrap_or(nt.len() - device.len());
    if name == 0 {
        return None;
    }
    let rest = &nt[device.len() + name..];
    let mut at = full[..volume_part(full)?].to_vec();
    at.extend_from_slice(rest);
    Some(at)
}

/// The length of `full`'s volume part as `under_volume` replaces it: 6 for `\\?\C:` (then a `\`
/// or the end), 7 for `\\?\UNC\`; `None` for anything else.
fn volume_part(full: &[u16]) -> Option<usize> {
    let ascii = |i: usize| full.get(i).and_then(|c| u8::try_from(*c).ok());
    let head: Vec<u16> = r"\\?\".encode_utf16().collect();
    if !full.starts_with(&head) {
        return None;
    }
    let unc = full
        .get(4..8)
        .is_some_and(|s| String::from_utf16_lossy(s).eq_ignore_ascii_case("UNC\\"));
    if unc {
        return Some(7);
    }
    let drive = ascii(4).is_some_and(|c| c.is_ascii_alphabetic())
        && ascii(5) == Some(b':')
        && full.get(6).is_none_or(|c| *c == u16::from(b'\\'));
    drive.then_some(6)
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
    if !same_place_of(&full, &h)? && expect.file_id.is_none() {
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
    fn an_nt_final_path_takes_the_requested_volume_part() {
        let s = |p: Option<Vec<u16>>| p.map(|p| String::from_utf16_lossy(&p));
        let full = w(r"\\?\C:\Lib\a\b.mov");
        assert_eq!(
            s(under_volume(
                &full,
                &w(r"\Device\HarddiskVolume2\Lib\a\b.mov")
            )),
            Some(r"\\?\C:\Lib\a\b.mov".into())
        );
        assert_eq!(
            s(under_volume(
                &full,
                &w(r"\device\HarddiskVolume2\Other\b.mov")
            )),
            Some(r"\\?\C:\Other\b.mov".into())
        );
        let unc = w(r"\\?\UNC\Srv\Share\a");
        assert_eq!(
            s(under_volume(&unc, &w(r"\Device\Mup\srv\share\a"))),
            Some(r"\\?\UNC\srv\share\a".into())
        );
        assert!(
            same_place(
                &unc,
                &under_volume(&unc, &w(r"\Device\Mup\srv\share\a")).unwrap()
            )
            .unwrap()
        );
        assert_eq!(s(under_volume(&full, &w(r"\??\C:\Lib"))), None);
        let guid = w(r"\\?\Volume{0a1b2c3d-0000-0000-0000-000000000000}\Lib\b.mov");
        assert_eq!(
            s(under_volume(
                &guid,
                &w(r"\Device\HarddiskVolume2\Lib\b.mov")
            )),
            None
        );
        assert_eq!(volume_part(&w(r"\\?\c:")), Some(6));
        assert_eq!(volume_part(&w(r"\\?\C:x")), None);
        assert_eq!(s(under_volume(&full, &w(r"\Device\\x"))), None);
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
