//! Finishing an upload (plan 2026-11-28-remote-ingest Task 3): the staged file, whole hash
//! checked, placed write-once beneath the project's `sources/`
//! ([`fin_probe::ingest_place`]); the name it would place under (`begin`'s refusal of a name that
//! sanitises to nothing); the sweep of stale temporaries there; and, after a restart, the
//! placement of what a cut-off finish left in `sources/` ([`recover`], Task 7). No napi here:
//! `ingest/finish_napi.rs` binds these as `ingestFinish`, `ingestPlacedName`, `ingestSweepTemps`
//! and `ingestFinishFromTemp` on the libuv pool; `tests/ingest_finish.rs` includes it.
//!
//! A finish holds its session from start to end ([`Sessions::finishing`]): no chunk, resume or
//! discard runs beside it. Its outcome:
//! - `INGEST_HASH_MISMATCH {expected, actual}`: the session goes back to idle with its staging,
//!   for the caller's discard;
//! - a refusal before anything moved (the kind, its limit, the root, `sources`, a bad temporary
//!   name): back to idle, the staging kept;
//! - any later failure (the move or copy, the place, `INGEST_PLACE_REFUSED {reason: name}`): the
//!   session is poisoned, the temporary removed, and only a discard is taken;
//! - placed: the session ends here and its staging folder is removed (a failure removing it
//!   leaves the session discard-pending; the placement stands).

use std::ffi::OsStr;
use std::path::Path;

use fin_core::CoreError;
use fin_probe::create::FolderId;
use fin_probe::ingest_place::{self, Placed, Request, Staged};
use fin_probe::ingest_recover::{self, Left};
use serde_json::json;

use super::staging::{End, Sessions};

/// A `blake3:` + 64 lower-case hex hash; `INVALID_REQUEST {field}` otherwise.
fn parse_hash(text: &str, field: &str) -> Result<blake3::Hash, CoreError> {
    text.strip_prefix("blake3:")
        .filter(|h| h.len() == 64 && h.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
        .and_then(|h| blake3::Hash::from_hex(h).ok())
        .ok_or_else(|| {
            CoreError::new(
                "INVALID_REQUEST",
                format!("{field} is `blake3:` and 64 lower-case hex digits"),
            )
            .with_details(json!({ "field": field }))
        })
}

/// What a finish places.
pub struct Finish<'a> {
    /// The staging root (`<server-data>/ingest`).
    pub dir: &'a Path,
    pub session: &'a str,
    /// The declared `blake3:` content hash.
    pub expected: &'a str,
    /// The project folder, canonical, and its identity recorded at begin.
    pub project_root: &'a Path,
    pub expect: FolderId,
    /// The client's file name.
    pub name: &'a str,
    /// The temporary's name, recorded in the session row (`tempName`) before this call.
    pub temp: &'a str,
}

/// Whether a placement error came before the staged file moved (module docs).
fn before_move(e: &CoreError) -> bool {
    match e.code.as_str() {
        "ASSET_TYPE_UNSUPPORTED" | "ASSET_TOO_LARGE" | "INVALID_REQUEST" => true,
        "INGEST_PLACE_REFUSED" => e.details["reason"] != "name",
        _ => false,
    }
}

/// Finishes the session `f.session` (module docs).
pub fn finish(sessions: &Sessions, f: &Finish) -> Result<Placed, CoreError> {
    let want = parse_hash(f.expected, "expected")?;
    let held = sessions.finishing(f.dir, f.session)?;
    let digest = held.digest();
    if digest.hash != want {
        held.release(End::Keep)?;
        return Err(CoreError::new(
            "INGEST_HASH_MISMATCH",
            "the uploaded bytes do not hash to the declared content hash",
        )
        .with_details(json!({
            "expected": f.expected,
            "actual": format!("blake3:{}", digest.hash.to_hex()),
        })));
    }
    let (folder, data) = held.folder();
    let placed = ingest_place::place_into_sources(
        &Request {
            project_root: f.project_root,
            expect: f.expect,
            temp: f.temp,
            name: f.name,
            hash: digest.hash,
        },
        Staged {
            file: held.file(),
            dir: folder,
            name: OsStr::new(data),
        },
    );
    match placed {
        Ok(p) => {
            // The file is placed; a staging folder left behind is the discard's to retry.
            let _ = held.release(End::Done);
            Ok(p)
        }
        Err(e) => {
            let end = if before_move(&e) {
                End::Keep
            } else {
                End::Poison
            };
            held.release(end)?;
            Err(e)
        }
    }
}

/// The name a file of `content_hash` sent as `name` places under first
/// (`<stem>-<blake3:16>.<ext>`); `INGEST_PLACE_REFUSED {reason: name}` for a name that
/// sanitises to nothing.
pub fn placed_name(name: &str, content_hash: &str) -> Result<String, CoreError> {
    let hash = parse_hash(content_hash, "contentHash")?;
    ingest_place::placed_name(name, &hash, false)
}

/// Removes the stale `.~fin-*.tmp` temporaries in the project's `sources/` not named in `keep`
/// ([`ingest_place::sweep_temps`]); answers the names removed.
pub fn sweep_temps(
    project_root: &Path,
    expect: FolderId,
    keep: &[String],
) -> Result<Vec<String>, CoreError> {
    ingest_place::sweep_temps(project_root, expect, keep)
}

/// Places what a finish cut off after its move left in the project's `sources/`: the temporary
/// `temp` (the session row's `tempName`), checked against the declared hash `expected`, or the
/// content-named file it already became ([`ingest_recover::place_left_temp`]). No session is
/// held: after a restart the staging holds nothing of the upload.
pub fn recover(
    project_root: &Path,
    expect: FolderId,
    expected: &str,
    name: &str,
    temp: &str,
) -> Result<Placed, CoreError> {
    let hash = parse_hash(expected, "expected")?;
    ingest_recover::place_left_temp(&Left {
        project_root,
        expect,
        temp,
        name,
        hash,
    })
}

/// Removes `name` from the project's `sources/` only while it is the file `id`
/// ([`ingest_recover::remove_placed`]).
pub fn remove_placed(
    project_root: &Path,
    expect: FolderId,
    name: &str,
    id: FolderId,
) -> Result<bool, CoreError> {
    ingest_recover::remove_placed(project_root, expect, name, id)
}
