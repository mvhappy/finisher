//! [`place_once`] and [`place_content_once`]: a finished file the host wrote moved into the
//! project folder write-once (6D Task 17: a matte job's `assets/matte-<blake3>.mp4`), with
//! [`super::write_once`]'s no-replace chain, so it works where hard links do not (SMB, exFAT,
//! sync folders).
//!
//! **Why the chain is write-once.** The first two steps never replace anything: a hard link
//! fails on an existing name, and the kernel's no-replace rename (`renameat2(RENAME_NOREPLACE)`
//! on Linux, `renamex_np(RENAME_EXCL)` on macOS) is atomic. The last fallback, for a filesystem
//! with neither, checks that the name is free and then renames, and the rename replaces a file
//! that appears between the two. That is still write-once **because every name placed here is
//! a function of the file's bytes** (as fin-store names its log segments by their hash): the
//! only file that can appear under a name in that window is another writer's copy of the same
//! bytes, so the rename swaps identical bytes, and a reader sees one complete copy or the other
//! (the rename is atomic), never a mix. Callers must never place a name that is not derived
//! from the content ([`place_content_once`] derives it). Both racing writers then report the
//! name as theirs (`created`), so a caller that removes "its" file must first check that
//! nothing references the name.

#[cfg(all(unix, any(test, feature = "test-hooks")))]
use std::cell::{Cell, RefCell};
#[cfg(unix)]
use std::fs;
use std::fs::File;
use std::io::{self, ErrorKind, Read};
use std::path::Path;

/// Moves the host's own finished file `from` to `to` without replacing an existing name (the
/// chain above; `to` must be content-addressed), then fsyncs `to`'s directory. `from` must
/// already be synced and lie on `to`'s volume.
///
/// `Ok(true)` once placed (`from` is gone); `Ok(false)` when `to` exists (both left as they
/// were). An error from the directory fsync is returned although the file is in place.
fn place_once(from: &Path, to: &Path) -> io::Result<bool> {
    match super::rename_noreplace(from, to) {
        Ok(()) => {}
        Err(e) if e.kind() == ErrorKind::AlreadyExists => return Ok(false),
        Err(e) => return Err(e),
    }
    super::sync_dir(to.parent().unwrap_or(Path::new(".")))?;
    Ok(true)
}

/// What [`place_content_once`] placed: the file's name in the folder, and whether this call
/// created it (`false`: the same bytes were already there).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed {
    pub name: String,
    pub created: bool,
}

/// The BLAKE3 of the file at `path` (64 lower-case hex digits), read in 1 MiB pieces.
pub fn blake3_file(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            return Ok(hasher.finalize().to_hex().to_string());
        }
        hasher.update(&buf[..n]);
    }
}

/// [`place_once`] of `from` as `<dir>/<prefix><blake3 of its bytes><ext>`. A file already
/// under that name must hold the same bytes (it is hashed again): otherwise `InvalidData`
/// (something rewrote a server-written file), and nothing is moved. `prefix` and `ext` are
/// plain (`[A-Za-z0-9._-]`, `InvalidInput` otherwise).
pub fn place_content_once(from: &Path, dir: &Path, prefix: &str, ext: &str) -> io::Result<Placed> {
    let plain = |s: &str| {
        s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    };
    if !plain(prefix) || !plain(ext) {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "a placed name's prefix and extension are plain",
        ));
    }
    place_content_named(from, dir, |hash| format!("{prefix}{hash}{ext}"))
}

/// [`place_content_once`] under the name `name_of(blake3)` gives (plan 7G Decision 9: a
/// workspace file as `assets/<stem>-<blake3:16>.<ext>`). The name must be a plain file name
/// that is a function of the hash for the chain to stay write-once (module docs): callers
/// derive it from the hash and their own fixed parts only. A file already under it must hold
/// the same bytes (hashed again, the whole hash compared): otherwise `InvalidData`.
pub fn place_content_named(
    from: &Path,
    dir: &Path,
    name_of: impl FnOnce(&str) -> String,
) -> io::Result<Placed> {
    let hash = blake3_file(from)?;
    place_hashed(from, dir, &name_of(&hash), &hash)
}

/// [`place_content_named`] with the hash of `from` already known (`hash`, from
/// [`blake3_file`]) and `name` derived from it: a caller that records the name before the
/// file appears (#363: the mattes this server placed) hashes once. `from` must still hold the
/// bytes hashed (the caller's own file).
pub fn place_hashed(from: &Path, dir: &Path, name: &str, hash: &str) -> io::Result<Placed> {
    let name = name.to_owned();
    if name.is_empty()
        || name.starts_with('.')
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "a placed name is a plain file name",
        ));
    }
    let to = dir.join(&name);
    if place_once(from, &to)? {
        return Ok(Placed {
            name,
            created: true,
        });
    }
    if blake3_file(&to)? != *hash {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            format!("{} holds other bytes than its name says", to.display()),
        ));
    }
    Ok(Placed {
        name,
        created: false,
    })
}

#[cfg(all(unix, any(test, feature = "test-hooks")))]
type Between = Box<dyn FnOnce(&Path)>;

// The hooks drive the Unix no-replace chain (link, no-replace rename, checked rename); on
// Windows `super::rename_noreplace` is one `MoveFileExW`, so there is nothing to hook.
#[cfg(all(unix, any(test, feature = "test-hooks")))]
thread_local! {
    static REFUSE_LINKS: Cell<u32> = const { Cell::new(0) };
    static REFUSE_LINKS_WITH: Cell<i32> = const { Cell::new(libc::EPERM) };
    static REFUSE_EXCLUSIVE: Cell<u32> = const { Cell::new(0) };
    static BETWEEN: RefCell<Option<Between>> = const { RefCell::new(None) };
}

/// Test hook: the next `n` hard links on this thread are refused as a filesystem without
/// them refuses (`EPERM`), so [`place_once`] takes its fallbacks.
#[cfg(all(unix, any(test, feature = "test-hooks")))]
#[doc(hidden)]
pub fn refuse_next_links_for_test(n: u32) {
    refuse_next_links_with_for_test(n, libc::EPERM);
}

/// Test hook: as [`refuse_next_links_for_test`], refused with `errno` (a NAS share that
/// answers `link()` with `EACCES`).
#[cfg(all(unix, any(test, feature = "test-hooks")))]
#[doc(hidden)]
pub fn refuse_next_links_with_for_test(n: u32, errno: i32) {
    REFUSE_LINKS.with(|c| c.set(n));
    REFUSE_LINKS_WITH.with(|c| c.set(errno));
}

/// Test hook: the next `n` no-replace renames on this thread are unsupported, so
/// [`place_once`] takes its last fallback (check, then rename).
#[cfg(all(unix, any(test, feature = "test-hooks")))]
#[doc(hidden)]
pub fn refuse_next_exclusive_renames_for_test(n: u32) {
    REFUSE_EXCLUSIVE.with(|c| c.set(n));
}

/// Test hook: the next last-fallback rename on this thread runs `f(to)` after its check found
/// the name free and before it renames (another writer's file appearing in that window).
#[cfg(all(unix, any(test, feature = "test-hooks")))]
#[doc(hidden)]
pub fn between_check_and_rename_for_test(f: impl FnOnce(&Path) + 'static) {
    BETWEEN.with(|b| *b.borrow_mut() = Some(Box::new(f)));
}

/// Takes one armed count of `hook`.
#[cfg(all(unix, any(test, feature = "test-hooks")))]
fn take(hook: &'static std::thread::LocalKey<Cell<u32>>) -> bool {
    hook.with(|c| c.replace(c.get().saturating_sub(1))) > 0
}

/// Whether a failed `link()` means "no hard links here" rather than a real failure: the one
/// classifier for every hard link in the project folder, so the lease publish and
/// [`super::write_once`] (export, compaction) agree on a share (SYNC-3). `EPERM` (Linux
/// local file systems without links, FAT), `EACCES` (some NAS shares refuse `link()` with
/// it although they allow creating files), `ENOTSUP`/`EOPNOTSUPP` (one value on Linux, two
/// on macOS), `ENOSYS`, `EINVAL`. Reading a true permission error as "no links" costs
/// nothing: the fallback that follows creates the file the same way and fails the same way.
#[cfg(unix)]
pub(crate) fn links_unsupported(e: &io::Error) -> bool {
    e.kind() == ErrorKind::Unsupported
        || e.raw_os_error().is_some_and(|code| {
            [
                libc::EPERM,
                libc::EACCES,
                libc::ENOTSUP,
                libc::EOPNOTSUPP,
                libc::ENOSYS,
                libc::EINVAL,
            ]
            .contains(&code)
        })
}

/// Whether a failed no-replace rename means the kernel or file system lacks it, so
/// [`rename_checked`] is the fallback. A permission refusal (`EACCES`) is a real error here.
#[cfg(unix)]
pub(super) fn exclusive_unsupported(e: &io::Error) -> bool {
    e.kind() == ErrorKind::Unsupported
        || e.raw_os_error().is_some_and(|code| {
            [
                libc::EPERM,
                libc::ENOTSUP,
                libc::EOPNOTSUPP,
                libc::ENOSYS,
                libc::EINVAL,
            ]
            .contains(&code)
        })
}

/// `fs::hard_link`, unless the [`refuse_next_links_for_test`] hook is armed.
#[cfg(unix)]
pub(super) fn hard_link(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(any(test, feature = "test-hooks"))]
    if take(&REFUSE_LINKS) {
        return Err(io::Error::from_raw_os_error(
            REFUSE_LINKS_WITH.with(Cell::get),
        ));
    }
    fs::hard_link(from, to)
}

/// `rename`, the kernel's no-replace rename, unless the
/// [`refuse_next_exclusive_renames_for_test`] hook is armed (`Unsupported`).
#[cfg(unix)]
pub(super) fn exclusive(rename: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
    #[cfg(any(test, feature = "test-hooks"))]
    if take(&REFUSE_EXCLUSIVE) {
        return Err(ErrorKind::Unsupported.into());
    }
    rename()
}

/// The last fallback of [`super::rename_noreplace`]: check that `to` is free, then rename. It
/// replaces a file that appears between the two, which is write-once only for content-addressed
/// names (module docs).
#[cfg(unix)]
pub(super) fn rename_checked(from: &Path, to: &Path) -> io::Result<()> {
    match fs::symlink_metadata(to) {
        Ok(_) => Err(io::Error::from(ErrorKind::AlreadyExists)),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            #[cfg(any(test, feature = "test-hooks"))]
            if let Some(f) = BETWEEN.with(|b| b.borrow_mut().take()) {
                f(to);
            }
            fs::rename(from, to)
        }
        Err(e) => Err(e),
    }
}

#[cfg(all(test, unix))]
#[path = "place_tests.rs"]
mod tests;
