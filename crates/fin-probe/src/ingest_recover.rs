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

use std::ffi::OsStr;
use std::io;
use std::path::Path;

use fin_core::CoreError;
use serde_json::json;

use crate::create::{FolderId, folder_id, root_handle};
use crate::ingest_place::{
    Placed, SOURCES, head_of, is_temp_name, place_temp, placed_name, refused, remove_ours,
};
use crate::open::{self, Refused};
use crate::place::{Use, limit};
use crate::place_at::{Found, lookup};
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

/// The placed file's answer, read through its open handle.
fn answer(
    dir: &Path,
    name: String,
    created: bool,
    file: &std::fs::File,
    content_hash: String,
) -> Result<Placed, CoreError> {
    let meta = file.metadata().map_err(|e| io_error(dir, &e))?;
    let fingerprint =
        fp2_reader(file, FileMeta::of(&meta)).map_err(|e| io_error(&dir.join(&name), &e))?;
    Ok(Placed {
        name,
        created,
        fingerprint,
        content_hash,
        bytes: meta.len(),
        moved: true,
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
                Ok((name, created, placed)) => answer(&dir_path, name, created, &placed, want),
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
                        return answer(&dir_path, disk, false, &file, want);
                    }
                }
            }
            Err(nothing_left())
        }
    }
}
