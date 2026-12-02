//! The staging file's errors and argument checks (`staging.rs`).

use std::io;
use std::path::Path;

use fin_core::CoreError;
use serde_json::json;

use super::{Error, MAX_BYTES};

pub(super) fn invalid(message: &str, details: serde_json::Value) -> Error {
    CoreError::new("INVALID_REQUEST", message).with_details(details)
}

pub(super) fn not_found(session: &str) -> Error {
    CoreError::new("INGEST_NOT_FOUND", "no such upload session")
        .with_details(json!({ "session": session }))
        .with_fix("begin the upload again")
}

pub(super) fn busy(session: &str) -> Error {
    CoreError::new(
        "INGEST_BUSY",
        "another request for this upload session is running",
    )
    .with_details(json!({ "session": session }))
    .with_fix("retry after the request in flight ends")
}

pub(super) fn exists(dir: &Path, session: &str) -> Error {
    CoreError::new("ALREADY_EXISTS", "the upload session is already staged")
        .with_details(json!({ "path": dir.join(session).display().to_string() }))
}

pub(super) fn offset_error(expected: u64) -> Error {
    CoreError::new("INGEST_OFFSET", "the chunk is not at the session's offset")
        .with_details(json!({ "expected": expected }))
        .with_fix("send the chunk at the expected offset")
}

pub(super) fn io_error(op: &str, e: &io::Error) -> Error {
    CoreError::new(
        "IO_ERROR",
        format!("cannot {op} the upload's staging file: {e}"),
    )
    .with_details(json!({ "op": op, "reason": e.kind().to_string() }))
}

/// A cut back to the committed offset failed: the file may hold bytes past it until the next
/// chunk or resume cuts them (`problem`: what the call failed with first, if anything).
pub(super) fn truncate_error(e: &io::Error, first: Option<&Error>) -> Error {
    let mut err = io_error("truncate", e);
    if let Some(first) = first {
        err.details["problem"] = json!(first.code);
    }
    err
}

/// A session a failed file operation poisoned: it takes only a discard. `IO_ERROR` (no new
/// code): it is the lasting consequence of an I/O failure, and a client already treats that as
/// the server's, giving the session up.
pub(super) fn poisoned(session: &str) -> Error {
    CoreError::new(
        "IO_ERROR",
        "a file operation on the upload's staging file failed; it takes only a discard",
    )
    .with_details(json!({ "op": "session", "reason": "poisoned", "session": session }))
    .with_fix("discard the session and upload the file again")
}

pub(super) fn other_root(dir: &Path) -> Error {
    invalid(
        "the session is staged under another folder",
        json!({ "field": "dir", "reason": "otherStagingRoot", "path": dir.display().to_string() }),
    )
}

pub(super) fn unsafe_error(path: &Path, problems: Vec<String>) -> Error {
    CoreError::new(
        "SERVER_DATA_UNSAFE",
        format!(
            "the upload's staging at {} is not a private folder and file",
            path.display()
        ),
    )
    .with_details(json!({ "path": path.display().to_string(), "problems": problems }))
}

pub(super) fn ended() -> Error {
    invalid("the chunk already ended", json!({}))
}

/// Ids are the server's canonical ones: lower-case, so one id is one name in the table and on a
/// case-insensitive volume alike.
pub(super) fn check_id(session: &str) -> Result<(), Error> {
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-';
    if (1..=64).contains(&session.len()) && session.chars().all(plain) {
        return Ok(());
    }
    Err(invalid(
        "a session id is 1 to 64 of a-z, 0-9, '_' and '-'",
        json!({ "field": "session" }),
    ))
}

pub(super) fn check_bytes(bytes: u64) -> Result<(), Error> {
    if (1..=MAX_BYTES).contains(&bytes) {
        return Ok(());
    }
    Err(invalid(
        "an upload's size is 1 to 2^53 bytes",
        json!({ "field": "bytes", "bytes": bytes }),
    ))
}

/// The 32 bytes of `blake3:<64 lower-case hex digits>`.
pub(super) fn parse_hash(text: &str) -> Result<blake3::Hash, Error> {
    let bad = || {
        invalid(
            "a chunk hash is blake3: and 64 lower-case hex digits",
            json!({ "field": "chunkHash" }),
        )
    };
    let hex = text.strip_prefix("blake3:").ok_or_else(bad)?;
    if hex.len() != 64 || !hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return Err(bad());
    }
    blake3::Hash::from_hex(hex).map_err(|_| bad())
}

/// Why an open of the staging was refused.
pub(super) enum OpenErr {
    /// Nothing at the staging root, the session folder or its `data`.
    Missing,
    /// A real session folder is already there.
    Exists,
    /// A link, a non-folder or non-file, another owner, an open mode, a second link.
    Unsafe(Vec<String>),
    Io(&'static str, io::Error),
}

/// The error for `e` at `<dir>/<session>` (`at_root`: the refusal is of `dir` itself).
pub(super) fn open_error(e: OpenErr, dir: &Path, session: &str, at_root: bool) -> Error {
    let path = if at_root {
        dir.to_path_buf()
    } else {
        dir.join(session)
    };
    match e {
        OpenErr::Missing => not_found(session),
        OpenErr::Exists => exists(dir, session),
        OpenErr::Unsafe(problems) => unsafe_error(&path, problems),
        OpenErr::Io(op, e) => io_error(op, &e),
    }
}
