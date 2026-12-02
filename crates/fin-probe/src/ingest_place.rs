//! An ingested file placed write-once beneath a project's `sources/` (plan
//! 2026-11-28-remote-ingest Task 3, arch §20, Decisions 2 and 6; core §3.4's temporaries).
//!
//! [`place_into_sources`] takes a staged file whose whole BLAKE3 the caller verified:
//!
//! 1. Its first bytes decide its kind ([`crate::place::kind_of`]); a type outside the probe's
//!    allow-list is `ASSET_TYPE_UNSUPPORTED`, and a kind over its ingest limit `ASSET_TOO_LARGE`.
//!    Ingest is held to the table's **linked** column (#869): no cap for media and images (the
//!    server's free-space headroom is the one limit, Owner decision 3), 16 MiB for an SVG or a
//!    Lottie template.
//! 2. The project root is opened without following a link at it and must still be the folder
//!    recorded at begin (`rootMoved`); `sources` is reached, or made, relative to its handle,
//!    never through a link, junction or reparse point (`symlink`) and only as a folder
//!    (`notAFolder`): `INGEST_PLACE_REFUSED {reason}`. Nothing has moved yet.
//! 3. The staged file becomes the temporary `.~fin-<ulid>.tmp` in `sources` (the caller's name,
//!    recorded before this call; iCloud never uploads `.tmp` names and the indexer skips
//!    dot-files): **moved** by the handle-relative no-replace rename when the staging lies on the
//!    same volume (never a second copy), else **copied** into the temporary created exclusively
//!    (a copy the file system may clone). File and folder are synced.
//! 4. The temporary is placed as `<stem>-<blake3:16>.<ext>` without replacing, relative to the
//!    open `sources` handle ([`crate::place_at`]), so a `sources` swapped for a link after it was
//!    opened cannot redirect it. A name already there (found through the handle; on a
//!    case-insensitive volume, a name differing in case only) holding the same bytes (the whole
//!    hash compared) is reused (`created: false`, the name as on disk, the temporary removed);
//!    other bytes (a 16-hex prefix collision) send the file to `<stem>-<blake3:64>.<ext>` by the
//!    same chain; that name held by other bytes too is `INGEST_PLACE_REFUSED {reason: name}`.
//! 5. The answer carries the placed file's `fp2` (read from it) and its content hash.
//!
//! [`sweep_temps`] removes stale temporaries (unchanged for [`STALE_AFTER`], not in `keep`)
//! through the `sources` handle, each checked again just before its removal
//! ([`crate::tree::remove_beneath`]).
//!
//! The stem (Decision 2, [`sanitise_stem`]): the client's name in NFC, every character outside
//! `[A-Za-z0-9._-]` replaced by `_`, a leading dot by `_`, trailing dots trimmed, cut to 120
//! bytes; a part before its first dot that is a Windows reserved name gets `_` after it.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use fin_core::CoreError;
use serde_json::json;
use unicode_normalization::UnicodeNormalization;

use crate::create::folder_id;
use crate::create::{FolderId, root_handle};
use crate::open::{self, Refused};
use crate::place::{Use, limit};
use crate::place_at::{Found, Name, create_new, discard_new, lookup, place_at, remove_if};
use crate::tree::{self, Hash, Removed};
use crate::{FileMeta, fp2_reader, io_error};

/// The project's folder ingest places into.
pub const SOURCES: &str = "sources";
/// A temporary unchanged this long is stale (core §3.4), so another writer's live one survives.
pub const STALE_AFTER: Duration = Duration::from_secs(10 * 60);
/// The longest stem, in bytes (ASCII after sanitising).
const STEM_MAX: usize = 120;
/// The longest extension kept, in bytes: the name stays under 255 bytes with the full hash.
const EXT_MAX: usize = 32;
/// How many first bytes decide the kind (`place`'s own head).
const HEAD: usize = 512;
/// How often a name that appeared between the lookup and the place is looked up again.
const RETRIES: usize = 3;

/// A placement to make.
pub struct Request<'a> {
    /// The project folder, canonical.
    pub project_root: &'a Path,
    /// Its identity recorded at begin.
    pub expect: FolderId,
    /// The temporary's name, `.~fin-<ulid>.tmp` ([`is_temp_name`]), recorded by the caller first.
    pub temp: &'a str,
    /// The client's file name (the asset's display name).
    pub name: &'a str,
    /// The whole BLAKE3 of the staged file, verified by the caller.
    pub hash: blake3::Hash,
}

/// The staged file: its open handle, and its folder's open handle and its name there (the move
/// renames it relative to them). On Windows the handle needs no `DELETE` access: the rename
/// opens the name again.
pub struct Staged<'a> {
    pub file: &'a File,
    pub dir: &'a File,
    pub name: &'a OsStr,
}

/// What was placed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed {
    /// The file's name in `sources/`, as on disk.
    pub name: String,
    /// `false`: the same bytes were already there under that name.
    pub created: bool,
    /// `fp2:…` of the placed file.
    pub fingerprint: String,
    /// `blake3:…`.
    pub content_hash: String,
    pub bytes: u64,
    /// The staged file was moved (same volume), not copied.
    pub moved: bool,
}

pub(crate) fn place_refused(reason: &str) -> CoreError {
    CoreError::new(
        "INGEST_PLACE_REFUSED",
        "the uploaded file cannot be placed in the project's sources folder",
    )
    .with_details(json!({ "reason": reason }))
}

pub(crate) fn refused(r: Refused, path: &Path) -> CoreError {
    match r {
        Refused::Outside("projectReplaced") => place_refused("rootMoved"),
        Refused::Outside(reason) => place_refused(reason),
        Refused::NotAFile => place_refused("notAFolder"),
        Refused::Io(e) => io_error(path, &e),
    }
}

/// Whether `name` is a temporary of ingest: `.~fin-` + 26 Crockford base-32 digits + `.tmp`.
pub fn is_temp_name(name: &str) -> bool {
    let Some(id) = name
        .strip_prefix(".~fin-")
        .and_then(|r| r.strip_suffix(".tmp"))
    else {
        return false;
    };
    id.len() == 26
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b.is_ascii_uppercase() && !b"ILOU".contains(&b)))
}

/// One name component a client may send: non-empty, at most 255 bytes, not `.` or `..`, no
/// separator or control character. Trailing dots and Windows reserved names pass: the stem
/// sanitises them (Decision 2).
fn plain_component(name: &str) -> bool {
    !matches!(name, "" | "." | "..")
        && name.len() <= 255
        && !name
            .chars()
            .any(|c| c == '/' || c == '\\' || c.is_control())
}

const RESERVED: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];

fn reserved(part: &str) -> bool {
    let up = part.to_ascii_uppercase();
    RESERVED.contains(&up.as_str())
        || ((up.starts_with("COM") || up.starts_with("LPT"))
            && up.len() == 4
            && matches!(up.as_bytes()[3], b'1'..=b'9'))
}

fn plain_chars(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._-".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// The client's `name` as `(stem, extension)` in the placed name's alphabet (module docs;
/// the extension without its dot, empty for none); `None` for a name that is not one plain
/// component.
pub fn sanitise_stem(name: &str) -> Option<(String, String)> {
    if !plain_component(name) {
        return None;
    }
    let nfc: String = name.nfc().collect();
    let (stem, ext) = match nfc.rfind('.') {
        Some(i) if i > 0 => (&nfc[..i], &nfc[i + 1..]),
        _ => (nfc.as_str(), ""),
    };
    let mut stem = plain_chars(stem);
    if stem.starts_with('.') {
        stem.replace_range(..1, "_");
    }
    let first = stem.find('.').unwrap_or(stem.len());
    if reserved(&stem[..first]) {
        stem.insert(first, '_');
    }
    stem.truncate(STEM_MAX);
    let stem = stem.trim_end_matches('.').to_string();
    let mut ext = plain_chars(ext);
    ext.truncate(EXT_MAX);
    (!stem.is_empty()).then_some((stem, ext))
}

/// The name a file of `hash` sent as `name` places under: `<stem>-<blake3:16>.<ext>`, or with
/// `full` the whole hash. `INGEST_PLACE_REFUSED {reason: name}` for a name that sanitises to
/// nothing.
pub fn placed_name(name: &str, hash: &blake3::Hash, full: bool) -> Result<String, CoreError> {
    let (stem, ext) = sanitise_stem(name).ok_or_else(|| place_refused("name"))?;
    let hex = hash.to_hex();
    let h = if full { &hex[..] } else { &hex[..16] };
    Ok(if ext.is_empty() {
        format!("{stem}-{h}")
    } else {
        format!("{stem}-{h}.{ext}")
    })
}

/// The staged file's first bytes.
pub(crate) fn head_of(file: &File) -> io::Result<Vec<u8>> {
    let mut head = vec![0u8; HEAD];
    let mut got = 0;
    while got < HEAD {
        #[cfg(unix)]
        let n = std::os::unix::fs::FileExt::read_at(file, &mut head[got..], got as u64)?;
        #[cfg(windows)]
        let n = std::os::windows::fs::FileExt::seek_read(file, &mut head[got..], got as u64)?;
        if n == 0 {
            break;
        }
        got += n;
    }
    head.truncate(got);
    Ok(head)
}

/// Places the staged file beneath `sources/` (module docs).
pub fn place_into_sources(req: &Request, staged: Staged) -> Result<Placed, CoreError> {
    if !is_temp_name(req.temp) {
        return Err(CoreError::new(
            "INVALID_REQUEST",
            "the temporary's name is `.~fin-<ulid>.tmp`",
        )
        .with_details(json!({ "field": "tempName" })));
    }
    let short = placed_name(req.name, &req.hash, false)?;
    let full = placed_name(req.name, &req.hash, true)?;
    let dir_path = req.project_root.join(SOURCES);
    let target = dir_path.join(&short);
    let size = staged
        .file
        .metadata()
        .map_err(|e| io_error(&target, &e))?
        .len();
    let head = head_of(staged.file).map_err(|e| io_error(&target, &e))?;
    limit(&target, &head, size, Use::Linked)?;

    let root = root_handle(req.project_root, Some(req.expect))
        .map_err(|r| refused(r, req.project_root))?;
    #[cfg(any(test, feature = "test-hooks"))]
    hooks::run(&hooks::AFTER_ROOT_OPEN);
    let sources = open::mkdir_in(&root, OsStr::new(SOURCES)).map_err(|r| refused(r, &dir_path))?;

    let temp = OsStr::new(req.temp);
    let (moved, ours) =
        into_temp(&staged, &sources, temp, size).map_err(|e| io_error(&dir_path, &e))?;
    #[cfg(any(test, feature = "test-hooks"))]
    hooks::run(&hooks::BEFORE_PLACE);
    let placed = place_temp(&sources, temp, ours, [&short, &full], &req.hash);
    let (name, created, file) = match placed {
        Ok(p) => p,
        Err(e) => {
            let _ = remove_ours(&sources, temp, ours);
            return Err(e.into_core(&dir_path));
        }
    };
    let meta = file.metadata().map_err(|e| io_error(&dir_path, &e))?;
    let fingerprint =
        fp2_reader(&file, FileMeta::of(&meta)).map_err(|e| io_error(&dir_path.join(&name), &e))?;
    Ok(Placed {
        name,
        created,
        fingerprint,
        content_hash: format!("blake3:{}", req.hash.to_hex()),
        bytes: meta.len(),
        moved,
    })
}

/// The staged file as the temporary `temp` in `sources`, synced with its folder: moved when the
/// volume allows it without replacing a name (`true`), else copied into a file created
/// exclusively; answers that file's identity, what every later step checks the names against
/// (review H3). A name already at `temp` is never touched (`AlreadyExists`, review H1); a
/// temporary this call created and could not finish is removed.
fn into_temp(
    staged: &Staged,
    sources: &File,
    temp: &OsStr,
    size: u64,
) -> io::Result<(bool, FolderId)> {
    // The identity is read before the move (a rename keeps it), so no failure after the move
    // can leave the only staged copy under the temporary's name unaccounted for (review 2, #3).
    let ours = folder_id(staged.file)?;
    match place_at(staged.dir, staged.name, sources, temp, Name::Other) {
        Ok(()) => {
            // The rename is done: what fails from here leaves our file under `temp`, removed.
            let synced = fin_shm::sync_file(staged.file).and_then(|()| sync_dir(sources));
            if let Err(e) = synced {
                let _ = remove_ours(sources, temp, ours);
                return Err(e);
            }
            Ok((true, ours))
        }
        // Another volume, or neither a no-replace rename nor hard links here (review H2).
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::CrossesDevices | io::ErrorKind::Unsupported
            ) =>
        {
            copy_into(staged.file, sources, temp, size).map(|id| (false, id))
        }
        Err(e) => Err(e),
    }
}

/// `size` bytes of `from`, from its start, into `temp` created exclusively in `sources`, synced
/// with the folder; its identity. Only a file this call created is removed on failure.
fn copy_into(from: &File, sources: &File, temp: &OsStr, size: u64) -> io::Result<FolderId> {
    let mut to = create_new(sources, temp)?;
    let id = folder_id(&to);
    #[cfg(any(test, feature = "test-hooks"))]
    let id = id.and_then(|i| match hooks::take(&hooks::NO_COPY_IDENTITY) {
        true => Err(io::Error::other("the copy's identity (test hook)")),
        false => Ok(i),
    });
    let ours = match id {
        Ok(id) => id,
        Err(e) => {
            // The empty file this call just made, its identity unreadable ([`discard_new`]).
            let _ = discard_new(sources, temp, to);
            return Err(e);
        }
    };
    let copied = (|| {
        let mut src = from.try_clone()?;
        src.seek(SeekFrom::Start(0))?;
        // On Linux `io::copy` between files is `copy_file_range`, which a volume may clone.
        if io::copy(&mut (&mut src).take(size), &mut to)? != size {
            return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
        }
        fin_shm::sync_file(&to)?;
        sync_dir(sources)
    })();
    match copied {
        Ok(()) => Ok(ours),
        Err(e) => {
            let _ = remove_ours(sources, temp, ours);
            Err(e)
        }
    }
}

/// Whether `name` in `dir` is still the file `ours`.
fn is_ours(dir: &File, name: &OsStr, ours: FolderId) -> io::Result<bool> {
    Ok(match lookup(dir, name)? {
        Found::File(f, _) => folder_id(&f)? == ours,
        _ => false,
    })
}

/// Removes `name` in `dir` only while it is the file `ours` ([`remove_if`]: on Windows checked
/// and deleted through one handle): another writer's file under that name stays.
pub(crate) fn remove_ours(dir: &File, name: &OsStr, ours: FolderId) -> io::Result<()> {
    remove_if(dir, name, ours).map(drop)
}

fn replaced(what: &str) -> io::Error {
    io::Error::other(format!("{what} was replaced in the sources folder"))
}

#[cfg(unix)]
fn sync_dir(dir: &File) -> io::Result<()> {
    dir.sync_all()
}

/// Windows cannot sync a folder handle; NTFS journals the rename.
#[cfg(windows)]
fn sync_dir(_dir: &File) -> io::Result<()> {
    Ok(())
}

/// Why [`place_temp`] stopped.
pub(crate) enum PlaceErr {
    Refused(CoreError),
    Io(io::Error),
}

impl PlaceErr {
    pub(crate) fn into_core(self, dir: &Path) -> CoreError {
        match self {
            PlaceErr::Refused(e) => e,
            PlaceErr::Io(e) => io_error(dir, &e),
        }
    }
}

impl From<io::Error> for PlaceErr {
    fn from(e: io::Error) -> Self {
        PlaceErr::Io(e)
    }
}

/// The temporary (the file `ours`) placed under the first of `names` free or holding the same
/// bytes: `(name as on disk, created, the placed file opened for reading)`. The temporary must
/// still be `ours` before it is placed, and a published name must then be `ours` (review H3: an
/// entry swapped in `sources` meanwhile is never answered as the upload); a name reused holds the
/// whole hash of the upload, read through the handle answered.
pub(crate) fn place_temp(
    sources: &File,
    temp: &OsStr,
    ours: FolderId,
    names: [&String; 2],
    hash: &blake3::Hash,
) -> Result<(String, bool, File), PlaceErr> {
    let want = format!("blake3:{}", hash.to_hex());
    if !is_ours(sources, temp, ours)? {
        return Err(replaced("the temporary").into());
    }
    for name in names {
        let os = OsStr::new(name.as_str());
        for _ in 0..RETRIES {
            match lookup(sources, os)? {
                Found::File(file, disk) => {
                    let size = file.metadata()?.len();
                    if crate::content_hash_reader(&file, size)? != want {
                        break;
                    }
                    remove_ours(sources, temp, ours)?;
                    return Ok((disk, false, file));
                }
                Found::Other => break,
                Found::Absent => {}
            }
            match place_at(sources, temp, sources, os, Name::Content) {
                Ok(()) => {
                    sync_dir(sources)?;
                    return match lookup(sources, os)? {
                        Found::File(file, _) if folder_id(&file)? == ours => {
                            Ok((name.clone(), true, file))
                        }
                        // Published, but something else holds the name now: an error, never
                        // success; the caller's identity-checked cleanup removes only the
                        // temporary's name, never the published one (the `linkat` fallback
                        // reports success even when unlinking the temporary failed, so it may
                        // still be there). Review H3: whoever can write to `sources/` can change
                        // a placed file at any time; not a boundary.
                        _ => Err(replaced("the placed file").into()),
                    };
                }
                // Another writer's copy appeared since the lookup: look again.
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e.into()),
            }
        }
    }
    Err(PlaceErr::Refused(place_refused("name")))
}

/// Removes the stale temporaries (module docs) from `sources/` of the project at `project_root`
/// (still the folder `expect`); answers the names removed. No `sources` is nothing to sweep.
///
/// Each is removed by [`tree::remove_beneath`]: on Unix its identity is checked by `fstatat` and
/// the name then unlinked, relative to the `sources` handle. A file renamed onto that name between
/// the two would be removed unchecked (review M); that is harmless here: the name is a
/// `.~fin-<ulid>.tmp` already stale for 10 minutes, every writer of these names creates a fresh
/// ULID exclusively and never renames onto an existing one, so only a file planted under a stale
/// temporary's name can be lost, and nothing outside `sources` can be (Windows checks the
/// identity on the deleting handle itself).
pub fn sweep_temps(
    project_root: &Path,
    expect: FolderId,
    keep: &[String],
) -> Result<Vec<String>, CoreError> {
    let as_place = |e: CoreError| match e.details["reason"].as_str() {
        Some("projectReplaced") => place_refused("rootMoved"),
        Some(r @ ("symlink" | "notAFolder" | "outsideRoot")) => place_refused(r),
        _ => e,
    };
    let scan = tree::scan_beneath_with(
        project_root,
        Some(expect),
        Path::new(SOURCES),
        &Hash::Paths(BTreeSet::new()),
        usize::MAX,
        1,
    )
    .map_err(as_place)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as i128);
    let stale_before = now - STALE_AFTER.as_nanos() as i128;
    let stale: Vec<_> = scan
        .files
        .into_iter()
        .map(|l| l.id)
        .filter(|id| {
            let name = id.path.strip_prefix("sources/").unwrap_or_default();
            is_temp_name(name)
                && !keep.iter().any(|k| k == name)
                && id.mtime_ns.parse::<i128>().is_ok_and(|m| m < stale_before)
        })
        .collect();
    let removed = tree::remove_beneath(project_root, Some(expect), &stale).map_err(as_place)?;
    Ok(stale
        .into_iter()
        .zip(removed)
        .filter(|(_, r)| *r == Removed::Removed)
        .map(|(id, _)| {
            PathBuf::from(id.path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        })
        .collect())
}

/// Test hooks, per thread (a placement runs on its caller's thread).
#[cfg(any(test, feature = "test-hooks"))]
pub mod hooks {
    use std::cell::{Cell, RefCell};

    use crate::place_at::hooks as at;

    type Hook = RefCell<Option<Box<dyn FnOnce()>>>;

    thread_local! {
        pub(crate) static AFTER_ROOT_OPEN: Hook = const { RefCell::new(None) };
        pub(crate) static BEFORE_PLACE: Hook = const { RefCell::new(None) };
        pub(crate) static NO_COPY_IDENTITY: Cell<bool> = const { Cell::new(false) };
    }

    pub(crate) fn take(flag: &'static std::thread::LocalKey<Cell<bool>>) -> bool {
        flag.with(|c| c.replace(false))
    }

    /// The next copy into the temporary cannot read its new file's identity.
    pub fn unreadable_copy_identity() {
        NO_COPY_IDENTITY.with(|c| c.set(true));
    }

    pub(crate) fn run(hook: &'static std::thread::LocalKey<Hook>) {
        if let Some(f) = hook.with(|h| h.borrow_mut().take()) {
            f();
        }
    }

    /// `f` runs once after the project root is opened, before `sources` is reached.
    pub fn after_root_open(f: impl FnOnce() + 'static) {
        AFTER_ROOT_OPEN.with(|h| *h.borrow_mut() = Some(Box::new(f)));
    }

    /// `f` runs once after the temporary is in `sources`, before it is placed.
    pub fn before_place(f: impl FnOnce() + 'static) {
        BEFORE_PLACE.with(|h| *h.borrow_mut() = Some(Box::new(f)));
    }

    /// The existence check folds ASCII case (Linux: a case-insensitive volume's lookup).
    pub fn fold_case(on: bool) {
        at::FOLD_CASE.with(|c| c.set(on));
    }

    /// The next `n` no-replace renames are unsupported.
    pub fn refuse_noreplace(n: u32) {
        at::REFUSE_NOREPLACE.with(|c| c.set(n));
    }

    /// The next `n` hard links are refused with `errno`.
    pub fn refuse_links(n: u32, errno: i32) {
        at::REFUSE_LINKS.with(|c| c.set(n));
        at::REFUSE_LINKS_WITH.with(|c| c.set(errno));
    }

    /// The next `n` places fail as across volumes (the move falls back to a copy).
    pub fn refuse_move_cross_device(n: u32) {
        at::CROSS_DEVICE.with(|c| c.set(n));
    }

    /// `f` runs once in the next checked rename, after its check found the name free and before
    /// it renames (another writer's entry appearing in that window).
    pub fn between_check_and_rename(f: impl FnOnce() + 'static) {
        at::BETWEEN.with(|h| *h.borrow_mut() = Some(Box::new(f)));
    }

    /// Windows: the next `n` deletions take the classic delete-on-last-close disposition, not
    /// POSIX semantics (no effect elsewhere).
    pub fn classic_delete(n: u32) {
        at::CLASSIC_DELETE.with(|c| c.set(n));
    }

    /// How many checked renames this thread made.
    pub fn checked_renames() -> u32 {
        at::CHECKED.with(std::cell::Cell::get)
    }
}
