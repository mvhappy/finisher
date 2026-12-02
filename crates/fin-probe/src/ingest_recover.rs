//! An upload's placement finished after a restart (plan 2026-11-28-remote-ingest Task 7). A
//! finish cut off after the staged file was moved into `sources/` as its temporary
//! (`.~fin-<ulid>.tmp`, recorded in the session row before the move) and before it was placed
//! leaves the only copy of the bytes there, and nothing in the staging folder.
//! [`place_left_temp`] takes it up through the `sources` handle, as
//! [`crate::ingest_place::place_into_sources`] would have:
//!
//! - the project root is opened without following a link and must still be the folder recorded
//!   at begin (`INGEST_PLACE_REFUSED {reason: rootMoved}`); `sources` is reached relative to its
//!   handle, never through a link (`symlink`), and never made: a missing `sources` holds nothing;
//! - the temporary is opened relative to that handle, never through a link, as a regular file.
//!   Its whole BLAKE3 must be the declared hash (`INGEST_HASH_MISMATCH {expected, actual}`), and
//!   its kind and size pass the finish's own check (`ASSET_TYPE_UNSUPPORTED`, `ASSET_TOO_LARGE`);
//!   either refusal removes the temporary (the session fails). Then it is placed under its
//!   content name by the finish's chain ([`crate::ingest_place::place_temp`]);
//! - no temporary: the finish may have placed it before it was cut off, so a content name holding
//!   the declared bytes is the answer (`created: false`); otherwise nothing of the upload is left,
//!   `INGEST_NOT_FOUND`.
//!
//! Also here: [`remove_placed`], a placement the session lost (it ended while the finish ran)
//! removed again through the `sources` handle, only while the name is still the file placed; and
//! [`sweep_temps`], the stale temporaries a cut-off finish left.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use fin_core::CoreError;
use serde_json::json;

use crate::create::{FolderId, folder_id, root_handle};
use crate::ingest_place::{
    Placed, SOURCES, STALE_AFTER, head_of, is_temp_name, place_refused, place_temp, placed_name,
    refused, remove_ours,
};
use crate::open::{self, Refused};
use crate::place::{Use, limit};
use crate::place_at::{Found, lookup};
use crate::tree::{self, Hash, Removed};
use crate::{FileMeta, content_hash_reader, fp2_reader, io_error};

/// What a cut-off finish left to place.
pub struct Left<'a> {
    /// The project folder, canonical.
    pub project_root: &'a Path,
    /// Its identity recorded at begin.
    pub expect: FolderId,
    /// The temporary's name recorded in the session row.
    pub temp: &'a str,
    /// The client's file name.
    pub name: &'a str,
    /// The declared whole BLAKE3.
    pub hash: blake3::Hash,
}

fn nothing_left() -> CoreError {
    CoreError::new("INGEST_NOT_FOUND", "nothing of the upload is left to place")
}

/// The placed file's answer, read through the handle it was placed (or found) through: its
/// `fp2`, size, mtime and identity, never by path.
pub(crate) fn answer(
    dir: &Path,
    name: String,
    created: bool,
    file: &std::fs::File,
    content_hash: String,
    moved: bool,
) -> Result<Placed, CoreError> {
    let meta = file.metadata().map_err(|e| io_error(dir, &e))?;
    let at = |e: io::Error| io_error(&dir.join(&name), &e);
    let file_meta = FileMeta::of(&meta);
    let fingerprint = fp2_reader(file, file_meta).map_err(at)?;
    let id = folder_id(file).map_err(at)?;
    Ok(Placed {
        name,
        created,
        fingerprint,
        content_hash,
        bytes: meta.len(),
        moved,
        mtime_ns: file_meta.mtime_ns,
        id,
    })
}

/// Places what a cut-off finish left in `sources/` (module docs).
pub fn place_left_temp(req: &Left) -> Result<Placed, CoreError> {
    if !is_temp_name(req.temp) {
        return Err(CoreError::new(
            "INVALID_REQUEST",
            "the temporary's name is `.~fin-<ulid>.tmp`",
        )
        .with_details(json!({ "field": "tempName" })));
    }
    let short = placed_name(req.name, &req.hash, false)?;
    let full = placed_name(req.name, &req.hash, true)?;
    let want = format!("blake3:{}", req.hash.to_hex());
    let dir_path = req.project_root.join(SOURCES);
    let root = root_handle(req.project_root, Some(req.expect))
        .map_err(|r| refused(r, req.project_root))?;
    let sources = match open::folder_beneath(root, Path::new(SOURCES)) {
        Ok(s) => s,
        Err(Refused::Io(e)) if e.kind() == io::ErrorKind::NotFound => return Err(nothing_left()),
        Err(r) => return Err(refused(r, &dir_path)),
    };
    let io = |e: io::Error| io_error(&dir_path, &e);
    let temp = OsStr::new(req.temp);
    match lookup(&sources, temp).map_err(io)? {
        Found::File(file, _) => {
            let size = file.metadata().map_err(io)?.len();
            let ours = folder_id(&file).map_err(io)?;
            let checked = (|| {
                let got = content_hash_reader(&file, size).map_err(io)?;
                if got != want {
                    return Err(CoreError::new(
                        "INGEST_HASH_MISMATCH",
                        "the uploaded bytes do not hash to the declared content hash",
                    )
                    .with_details(json!({ "expected": want, "actual": got })));
                }
                let head = head_of(&file).map_err(io)?;
                limit(&dir_path.join(&short), &head, size, Use::Linked).map(drop)
            })();
            if let Err(e) = checked {
                let _ = remove_ours(&sources, temp, ours);
                return Err(e);
            }
            match place_temp(&sources, temp, ours, [&short, &full], &req.hash) {
                Ok((name, created, placed)) => {
                    answer(&dir_path, name, created, &placed, want, true)
                }
                Err(e) => {
                    let _ = remove_ours(&sources, temp, ours);
                    Err(e.into_core(&dir_path))
                }
            }
        }
        // Placed before the finish was cut off, or nothing left.
        Found::Absent | Found::Other => {
            for name in [&short, &full] {
                if let Found::File(file, disk) = lookup(&sources, OsStr::new(name)).map_err(io)? {
                    let size = file.metadata().map_err(io)?.len();
                    if content_hash_reader(&file, size).map_err(io)? == want {
                        return answer(&dir_path, disk, false, &file, want, true);
                    }
                }
            }
            Err(nothing_left())
        }
    }
}

/// Removes `name` from the project's `sources/` (the root still `expect`, `sources` reached by
/// handle, never through a link) only while it is the file `id` a finish placed: a finish whose
/// session ended meanwhile takes back what it created. `false`: nothing of ours there (gone, or
/// another file under the name, which stays).
pub fn remove_placed(
    project_root: &Path,
    expect: FolderId,
    name: &str,
    id: FolderId,
) -> Result<bool, CoreError> {
    let plain = !name.is_empty()
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
    if !plain {
        return Err(
            CoreError::new("INVALID_REQUEST", "a placed name is one plain component")
                .with_details(json!({ "field": "name" })),
        );
    }
    let dir_path = project_root.join(SOURCES);
    let root = root_handle(project_root, Some(expect)).map_err(|r| refused(r, project_root))?;
    let sources = match open::folder_beneath(root, Path::new(SOURCES)) {
        Ok(s) => s,
        Err(Refused::Io(e)) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(r) => return Err(refused(r, &dir_path)),
    };
    crate::place_at::remove_if(&sources, OsStr::new(name), id).map_err(|e| io_error(&dir_path, &e))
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
