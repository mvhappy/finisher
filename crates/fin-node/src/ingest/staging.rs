//! The remote-ingest staging file and its resumable hash (plan 2026-11-28-remote-ingest Task 2,
//! arch §20): the bytes a device uploads land in `<dir>/<sessionId>/data` (`dir`: the server's
//! `<server-data>/ingest`, made private by `finisherd`), one verified chunk at a time. No napi
//! here: `ingest/mod.rs` runs each call on the libuv pool; `tests/ingest_staging.rs` includes it.
//!
//! - **Created private and confined:** the session folder is made exclusively (0700) and opened
//!   relative to `dir`'s handle without following a link (`openat(O_DIRECTORY | O_NOFOLLOW)`),
//!   and `data` is created exclusively (0600) in that open folder (`O_EXCL | O_NOFOLLOW`), both
//!   checked on their handles (this user's, no group or other bit, one link). A link or file
//!   already at either name is never followed or taken over (`SERVER_DATA_UNSAFE`,
//!   `ALREADY_EXISTS`). On Windows both are created with fin-registry's protected owner-only
//!   DACL in the call that makes them, and a reparse point at either name is refused.
//! - **One chunk at a time:** [`Sessions::write`] hands out the session's one [`Chunk`] (a
//!   second is `INGEST_BUSY` until it ends) for the bytes `[offset, offset + len)`, `offset` being
//!   the committed one and `offset + len` at most the declared size. Its pieces are written at
//!   their offsets as they come (no chunk is held whole), hashed by a chunk hasher and a clone of
//!   the file's; [`Chunk::end`] needs `len` bytes and the chunk hash, `fsync`s, then adopts both. A
//!   refusal, an I/O failure, [`Chunk::abort`] or a dropped chunk truncates the file back to the
//!   committed offset and nothing advances, so the whole-file hash only ever covers verified
//!   chunks (the clone costs no re-read and no buffered copy of the chunk).
//! - **Sniffed first:** the head of the chunk at offset 0 (its first 512 bytes, the probe's own
//!   head, or all of a shorter chunk) is gathered before anything is written and refused when
//!   `fin_probe::place::kind_of` does not take it (`ASSET_TYPE_UNSUPPORTED`), so nothing of a file
//!   the probe would refuse reaches the disk.
//! - **Resumable:** after a restart, [`Sessions::resume`] reopens the file (checked as above),
//!   truncates anything past the offset the caller committed (a crash between the `fsync` and the
//!   caller's record) and rebuilds the hasher from the staged prefix.

use std::collections::HashMap;
use std::fs::File;
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use fin_core::CoreError;
use serde_json::json;

pub type Error = CoreError;

/// The head the chunk at offset 0 is sniffed on: `fin_probe::place`'s own (its sniff's 16 bytes and
/// enough text to find an SVG's `<`).
const SNIFF_HEAD: u64 = 512;
/// The piece size a resume reads the staged prefix in.
const READ_PIECE: usize = 1 << 20;
/// The largest declared size: what a JS number holds exactly (the contracts' `Count`).
const MAX_BYTES: u64 = 1 << 53;
/// The staging file's name in its session folder.
const DATA: &str = "data";

/// A staged upload between chunks.
struct Staging {
    file: File,
    /// The declared size.
    bytes: u64,
    /// The verified, synced length.
    committed: u64,
    /// The BLAKE3 of `[0, committed)`.
    hasher: blake3::Hasher,
    /// A truncation back failed: the file may hold bytes past `committed`, cut before the next chunk.
    dirty: bool,
    /// Test hook: a write reaching past this offset fails there.
    #[cfg(test)]
    fail_after: Option<u64>,
}

enum State {
    Idle(Box<Staging>),
    /// A chunk, an open or a resume has it.
    Busy,
}

type Map = Arc<Mutex<HashMap<String, State>>>;

/// The staging files open in this process, by session id.
#[derive(Default)]
pub struct Sessions {
    map: Map,
}

/// A session's committed offset, declared size and the BLAKE3 of what is committed.
#[allow(dead_code)] // `ingestFinish` (plan Task 3) and the native tests read it.
#[derive(Debug)]
pub struct Digest {
    pub offset: u64,
    pub bytes: u64,
    pub hash: blake3::Hash,
}

/// The one chunk being written to a session ([`Sessions::write`]).
pub struct Chunk {
    home: Map,
    session: String,
    /// `None` once the chunk ended (its staging went back to the session).
    staging: Option<Box<Staging>>,
    offset: u64,
    len: u64,
    /// Bytes pushed so far (the gathered head included).
    received: u64,
    expected: blake3::Hash,
    chunk: blake3::Hasher,
    /// The whole file's hasher with this chunk's pieces, adopted when the chunk holds.
    whole: blake3::Hasher,
    /// The head of the chunk at offset 0, gathered until it is sniffed.
    head: Option<Vec<u8>>,
}

fn lock(map: &Map) -> MutexGuard<'_, HashMap<String, State>> {
    // A panic never happens with the map held (no call under it can panic but an allocation).
    map.lock().unwrap_or_else(|p| p.into_inner())
}

fn invalid(message: &str, details: serde_json::Value) -> Error {
    CoreError::new("INVALID_REQUEST", message).with_details(details)
}

fn not_found(session: &str) -> Error {
    CoreError::new("INGEST_NOT_FOUND", "no such upload session")
        .with_details(json!({ "session": session }))
        .with_fix("begin the upload again")
}

fn busy(session: &str) -> Error {
    CoreError::new(
        "INGEST_BUSY",
        "another request for this upload session is running",
    )
    .with_details(json!({ "session": session }))
    .with_fix("retry after the request in flight ends")
}

fn offset_error(expected: u64) -> Error {
    CoreError::new("INGEST_OFFSET", "the chunk is not at the session's offset")
        .with_details(json!({ "expected": expected }))
        .with_fix("send the chunk at the expected offset")
}

fn io_error(op: &str, e: &io::Error) -> Error {
    CoreError::new(
        "IO_ERROR",
        format!("cannot {op} the upload's staging file: {e}"),
    )
    .with_details(json!({ "op": op, "reason": e.kind().to_string() }))
}

fn unsafe_error(path: &Path, problems: Vec<String>) -> Error {
    CoreError::new(
        "SERVER_DATA_UNSAFE",
        format!(
            "the upload's staging at {} is not a private folder and file",
            path.display()
        ),
    )
    .with_details(json!({ "path": path.display().to_string(), "problems": problems }))
}

fn check_id(session: &str) -> Result<(), Error> {
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    if (1..=64).contains(&session.len()) && session.chars().all(plain) {
        return Ok(());
    }
    Err(invalid(
        "a session id is 1 to 64 of A-Z, a-z, 0-9, '_' and '-'",
        json!({ "field": "session" }),
    ))
}

fn check_bytes(bytes: u64) -> Result<(), Error> {
    if (1..=MAX_BYTES).contains(&bytes) {
        return Ok(());
    }
    Err(invalid(
        "an upload's size is 1 to 2^53 bytes",
        json!({ "field": "bytes", "bytes": bytes }),
    ))
}

/// The 32 bytes of `blake3:<64 lower-case hex digits>`.
fn parse_hash(text: &str) -> Result<blake3::Hash, Error> {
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
enum OpenErr {
    /// Nothing at the session folder or its `data`.
    Missing,
    /// A real session folder is already there.
    Exists,
    /// A link, a non-folder or non-file, another owner, an open mode.
    Unsafe(Vec<String>),
    Io(&'static str, io::Error),
}

fn open_error(e: OpenErr, dir: &Path, session: &str) -> Error {
    let path = dir.join(session);
    match e {
        OpenErr::Missing => not_found(session),
        OpenErr::Exists => CoreError::new(
            "ALREADY_EXISTS",
            "the session's staging folder is already there",
        )
        .with_details(json!({ "path": path.display().to_string() })),
        OpenErr::Unsafe(problems) => unsafe_error(&path, problems),
        OpenErr::Io(op, e) => io_error(op, &e),
    }
}

impl Sessions {
    /// Creates the private staging file `<dir>/<session>/data` for `bytes` bytes (module docs).
    pub fn open(&self, dir: &Path, session: &str, bytes: u64) -> Result<(), Error> {
        check_id(session)?;
        check_bytes(bytes)?;
        {
            let mut map = lock(&self.map);
            if map.contains_key(session) {
                return Err(open_error(OpenErr::Exists, dir, session));
            }
            map.insert(session.to_string(), State::Busy);
        }
        match os::create(dir, session) {
            Ok(file) => {
                let st = Staging::new(file, bytes, 0, blake3::Hasher::new());
                settle(&self.map, session, Some(Box::new(st)));
                Ok(())
            }
            Err(e) => {
                settle(&self.map, session, None);
                Err(open_error(e, dir, session))
            }
        }
    }

    /// The session's one chunk `[offset, offset + len)` with the hash `chunk_hash`
    /// (`blake3:<hex>`): `INGEST_NOT_FOUND` for a session not open here, `INGEST_BUSY` while
    /// another chunk or call has it, `INGEST_OFFSET {expected}` off the committed offset,
    /// `INVALID_REQUEST` for an empty chunk or one past the declared size.
    pub fn write(
        &self,
        session: &str,
        offset: u64,
        len: u64,
        chunk_hash: &str,
    ) -> Result<Chunk, Error> {
        let expected = parse_hash(chunk_hash)?;
        let mut staging = {
            let mut map = lock(&self.map);
            let state = map.get_mut(session).ok_or_else(|| not_found(session))?;
            let State::Idle(st) = state else {
                return Err(busy(session));
            };
            if offset != st.committed {
                return Err(offset_error(st.committed));
            }
            if len == 0 || offset.checked_add(len).is_none_or(|end| end > st.bytes) {
                return Err(invalid(
                    "a chunk holds 1 byte or more and ends at most at the upload's size",
                    json!({ "offset": offset, "len": len, "bytes": st.bytes }),
                ));
            }
            let State::Idle(st) = std::mem::replace(state, State::Busy) else {
                unreachable!("matched above")
            };
            st
        };
        if staging.dirty {
            if let Err(e) = staging.file.set_len(staging.committed) {
                settle(&self.map, session, Some(staging));
                return Err(io_error("truncate", &e));
            }
            staging.dirty = false;
        }
        Ok(Chunk {
            home: self.map.clone(),
            session: session.to_string(),
            whole: staging.hasher.clone(),
            staging: Some(staging),
            offset,
            len,
            received: 0,
            expected,
            chunk: blake3::Hasher::new(),
            head: (offset == 0).then(Vec::new),
        })
    }

    /// Reopens the staging file of `session` (after a restart, or open here and idle) at the
    /// committed `offset`: anything past it is cut, and the hasher is rebuilt from `[0, offset)`.
    /// `INGEST_OFFSET {expected}` when less than `offset` is staged (nothing changed),
    /// `INGEST_NOT_FOUND` when nothing is.
    pub fn resume(&self, dir: &Path, session: &str, bytes: u64, offset: u64) -> Result<u64, Error> {
        check_id(session)?;
        check_bytes(bytes)?;
        if offset > bytes {
            return Err(invalid(
                "the offset is past the upload's size",
                json!({ "offset": offset, "bytes": bytes }),
            ));
        }
        let held = {
            let mut map = lock(&self.map);
            match map.insert(session.to_string(), State::Busy) {
                Some(State::Busy) => return Err(busy(session)),
                Some(State::Idle(st)) => Some(st),
                None => None,
            }
        };
        let (file, held) = match held {
            Some(st) => (None, Some(st)),
            None => match os::reopen(dir, session) {
                Ok(f) => (Some(f), None),
                Err(e) => {
                    settle(&self.map, session, None);
                    return Err(open_error(e, dir, session));
                }
            },
        };
        let result = match (&file, &held) {
            (Some(f), _) => rebuild(f, offset),
            (None, Some(st)) => rebuild(&st.file, offset),
            (None, None) => unreachable!("one of the two is set"),
        };
        match result {
            Ok(hasher) => {
                let file = file
                    .or(held.map(|st| st.file))
                    .expect("one of the two is set");
                let st = Staging::new(file, bytes, offset, hasher);
                settle(&self.map, session, Some(Box::new(st)));
                Ok(offset)
            }
            // Less is staged than `offset`: nothing changed, a session open here stays as it was.
            Err(e) if e.code == "INGEST_OFFSET" => {
                settle(&self.map, session, held);
                Err(e)
            }
            Err(e) => {
                // The file may be cut already: the session is closed here, a later resume reopens it.
                settle(&self.map, session, None);
                Err(e)
            }
        }
    }

    /// Ends `session` here and removes its staging folder (a link there is removed, never
    /// followed); done already when nothing is there. `INGEST_BUSY` while a chunk has it.
    pub fn discard(&self, dir: &Path, session: &str) -> Result<(), Error> {
        check_id(session)?;
        let held = {
            let mut map = lock(&self.map);
            if matches!(map.get(session), Some(State::Busy)) {
                return Err(busy(session));
            }
            map.remove(session)
        };
        drop(held);
        os::remove(dir, session).map_err(|e| io_error("remove", &e))
    }

    /// The committed offset, declared size and BLAKE3 of what is committed of `session`.
    #[allow(dead_code)] // `ingestFinish` (plan Task 3) and the native tests call it.
    pub fn digest(&self, session: &str) -> Result<Digest, Error> {
        let map = lock(&self.map);
        match map.get(session) {
            Some(State::Idle(st)) => Ok(Digest {
                offset: st.committed,
                bytes: st.bytes,
                hash: st.hasher.finalize(),
            }),
            Some(State::Busy) => Err(busy(session)),
            None => Err(not_found(session)),
        }
    }

    /// Test hook: the next write of `session` reaching past `offset` fails there.
    #[cfg(test)]
    #[allow(dead_code)] // `tests/ingest_staging.rs` only.
    pub fn fail_writes_after_for_test(&self, session: &str, offset: u64) {
        if let Some(State::Idle(st)) = lock(&self.map).get_mut(session) {
            st.fail_after = Some(offset);
        }
    }
}

/// Ends a `Busy` hold of `session`: back to idle with `staging`, or gone without.
fn settle(map: &Map, session: &str, staging: Option<Box<Staging>>) {
    let mut map = lock(map);
    match staging {
        Some(st) => {
            map.insert(session.to_string(), State::Idle(st));
        }
        None => {
            map.remove(session);
        }
    }
}

impl Staging {
    fn new(file: File, bytes: u64, committed: u64, hasher: blake3::Hasher) -> Staging {
        Staging {
            file,
            bytes,
            committed,
            hasher,
            dirty: false,
            #[cfg(test)]
            fail_after: None,
        }
    }

    fn write_at(&mut self, buf: &[u8], at: u64) -> io::Result<()> {
        #[cfg(test)]
        if let Some(limit) = self.fail_after.filter(|&n| at + buf.len() as u64 > n) {
            self.fail_after = None;
            let keep = usize::try_from(limit.saturating_sub(at)).unwrap_or(usize::MAX);
            os::write_all_at(&self.file, &buf[..keep.min(buf.len())], at)?;
            return Err(io::Error::other("injected write failure"));
        }
        os::write_all_at(&self.file, buf, at)
    }
}

/// The BLAKE3 of `[0, offset)` of `file`, cut to `offset` first.
fn rebuild(file: &File, offset: u64) -> Result<blake3::Hasher, Error> {
    let staged = file.metadata().map_err(|e| io_error("inspect", &e))?.len();
    if staged < offset {
        return Err(offset_error(staged));
    }
    if staged > offset {
        file.set_len(offset).map_err(|e| io_error("truncate", &e))?;
        fin_store::fsio::sync_file(file).map_err(|e| io_error("sync", &e))?;
    }
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; READ_PIECE];
    let mut at = 0u64;
    while at < offset {
        let n = usize::try_from(offset - at).map_or(READ_PIECE, |left| left.min(READ_PIECE));
        os::read_exact_at(file, &mut buf[..n], at).map_err(|e| io_error("read", &e))?;
        hasher.update(&buf[..n]);
        at += n as u64;
    }
    Ok(hasher)
}

impl Chunk {
    /// Writes the next piece of the body at its offset (module docs). A body longer than
    /// declared is `INVALID_REQUEST`, a head the probe does not take `ASSET_TYPE_UNSUPPORTED`
    /// (nothing written), a failed write `IO_ERROR`; each ends the chunk, truncated back.
    pub fn push(&mut self, piece: &[u8]) -> Result<(), Error> {
        if self.staging.is_none() {
            return Err(ended());
        }
        if piece.len() as u64 > self.len - self.received {
            return Err(self.fail(invalid(
                "the chunk's body is longer than its declared length",
                json!({ "offset": self.offset, "len": self.len }),
            )));
        }
        let mut rest = piece;
        if let Some(head) = self.head.as_mut() {
            let need = usize::try_from(SNIFF_HEAD.min(self.len)).unwrap_or(usize::MAX);
            let take = (need - head.len()).min(rest.len());
            head.extend_from_slice(&rest[..take]);
            rest = &rest[take..];
            if head.len() == need {
                let head = self.head.take().unwrap_or_default();
                self.flush_head(&head)?;
            }
        }
        if self.head.is_none() && !rest.is_empty() {
            let at = self.offset + self.received + (piece.len() - rest.len()) as u64;
            self.write(rest, at)?;
        }
        self.chunk.update(piece);
        self.whole.update(piece);
        self.received += piece.len() as u64;
        Ok(())
    }

    /// Ends the chunk: exactly `len` bytes came and they hash to the declared chunk hash
    /// (`INGEST_CHUNK_HASH {offset}`), the file is synced, and the new committed offset is
    /// returned. A refusal truncates the file back and nothing advances.
    pub fn end(mut self) -> Result<u64, Error> {
        if self.staging.is_none() {
            return Err(ended());
        }
        if self.received != self.len || self.head.is_some() {
            return Err(self.fail(invalid(
                "the chunk's body is shorter than its declared length",
                json!({ "offset": self.offset, "len": self.len, "received": self.received }),
            )));
        }
        if self.chunk.finalize() != self.expected {
            let offset = self.offset;
            return Err(self.fail(
                CoreError::new(
                    "INGEST_CHUNK_HASH",
                    "the chunk does not hash to its declared hash",
                )
                .with_details(json!({ "offset": offset }))
                .with_fix("send the chunk again"),
            ));
        }
        let Some(mut staging) = self.staging.take() else {
            return Err(ended());
        };
        if let Err(e) = fin_store::fsio::sync_file(&staging.file) {
            self.staging = Some(staging);
            return Err(self.fail(io_error("sync", &e)));
        }
        staging.committed = self.offset + self.len;
        staging.hasher = self.whole.clone();
        let committed = staging.committed;
        settle(&self.home, &self.session, Some(staging));
        Ok(committed)
    }

    /// Ends the chunk without committing it: the file is truncated back to the committed offset.
    pub fn abort(mut self) {
        self.release();
    }

    fn flush_head(&mut self, head: &[u8]) -> Result<(), Error> {
        if let Err(detected) = fin_probe::place::kind_of(head) {
            let mut details = json!({});
            if let Some(d) = detected {
                details["detected"] = json!(d);
            }
            return Err(self.fail(
                CoreError::new(
                    "ASSET_TYPE_UNSUPPORTED",
                    "the upload is not a type Finisher adds as an asset",
                )
                .with_details(details),
            ));
        }
        self.write(head, 0)
    }

    fn write(&mut self, buf: &[u8], at: u64) -> Result<(), Error> {
        let Some(st) = self.staging.as_mut() else {
            return Err(ended());
        };
        match st.write_at(buf, at) {
            Ok(()) => Ok(()),
            Err(e) => Err(self.fail(io_error("write", &e))),
        }
    }

    /// Ends the chunk with `e`, truncated back.
    fn fail(&mut self, e: Error) -> Error {
        self.release();
        e
    }

    /// Truncates the file back to the committed offset and gives the staging back to its session.
    fn release(&mut self) {
        let Some(mut st) = self.staging.take() else {
            return;
        };
        st.dirty = st.file.set_len(st.committed).is_err();
        settle(&self.home, &self.session, Some(st));
    }
}

impl std::fmt::Debug for Chunk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Chunk({} at {} of {})",
            self.session, self.offset, self.len
        )
    }
}

impl Drop for Chunk {
    fn drop(&mut self) {
        self.release();
    }
}

fn ended() -> Error {
    invalid("the chunk already ended", json!({}))
}

#[cfg(unix)]
#[path = "staging_unix.rs"]
mod os;

#[cfg(windows)]
#[path = "staging_windows.rs"]
mod os;
