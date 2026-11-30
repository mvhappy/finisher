//! The remote-ingest staging file and its resumable hash (plan 2026-11-28-remote-ingest Task 2,
//! arch §20): the bytes a device uploads land in `<dir>/<sessionId>/data` (`dir`: the server's
//! `<server-data>/ingest`, made private by `finisherd`), one verified chunk at a time. No napi
//! here: `ingest/mod.rs` runs each call on the libuv pool; `tests/ingest_staging*.rs` include it.
//!
//! Threat model (plan Task 2 Decisions): a process of the server's own user racing inside the
//! owner-only root is out of scope; other users, a link or reparse point planted at the root,
//! the session folder or `data` (the confused deputy), and crashes and I/O failures are in it.
//!
//! - **Confined:** `dir` is opened without following a link at it and must be this user's and
//!   owner-only (no group or other bit; an owner-only DACL and no reparse point on Windows). The
//!   session folder is made in it and `data` in that folder, each relative to its parent's open
//!   handle, no-follow and exclusive (`mkdirat`/`openat`; Windows `NtCreateFile` with
//!   `RootDirectory` and an owner-only DACL in the call), modes set on the handles whatever the
//!   umask. A reopened `data` must be a regular file with one link (on Windows also no reparse
//!   point and the owner-only DACL, read from the handle). A failed create removes only what it
//!   made, relative to the handle.
//! - **Bound to its root:** a session open here belongs to the root it was opened under (its
//!   folder identity): a resume, discard or open naming another is `INVALID_REQUEST {reason:
//!   otherStagingRoot}`. Ids are the server's canonical `[a-z0-9_-]{1,64}`, one name in the
//!   table and on a case-insensitive volume alike.
//! - **One holder at a time:** a chunk ([`Sessions::write`]), an open, a resume or a discard holds
//!   the session for its whole run (a discard through the deletion, also of a session not open
//!   here); anything else meanwhile is `INGEST_BUSY`. The chunk's rules are in `staging_chunk.rs`.
//! - **One authority:** the live record (handle, offset, hasher) changes only after the file
//!   operation behind it succeeded. [`Sessions::resume`] cuts, syncs and rehashes `[0, offset)`
//!   from the file, then takes the offset and hasher together (after a restart it reopens the
//!   file first).
//! - **Poisoned for good:** any failed file operation (a write, a sync, a cut back, a resume's
//!   cut or rehash, a discard) poisons the session: everything but a discard is `IO_ERROR
//!   {reason: poisoned}`. A refusal or abort whose cut back succeeds does not poison.
//! - **Discard:** `data`, then the folder, is unlinked by name relative to its parent (gone
//!   already counts as done); a failure leaves the session discard-pending and a retry repeats
//!   both until the folder is gone.

use std::collections::HashMap;
use std::fs::File;
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use fin_core::CoreError;
use fin_probe::create::{FolderId, folder_id};
use serde_json::json;

#[path = "staging_chunk.rs"]
mod chunk;
#[path = "staging_err.rs"]
mod err;

pub use self::chunk::Chunk;
#[allow(unused_imports)] // the napi wrapper's refusal of a piece it does not copy
pub use self::chunk::piece_too_large;
use self::err::*;

#[cfg(unix)]
#[path = "staging_unix.rs"]
mod os;

#[cfg(windows)]
#[path = "staging_windows.rs"]
mod os;

pub type Error = CoreError;

/// The largest piece one push takes: the napi wrapper refuses a larger one before copying it.
pub const MAX_PIECE: usize = 1 << 20;
/// The head the chunk at offset 0 is sniffed on: `fin_probe::place`'s own (its sniff's 16 bytes and
/// enough text to find an SVG's `<`).
const SNIFF_HEAD: u64 = 512;
/// The piece size a resume reads the staged prefix in.
const READ_PIECE: usize = 1 << 20;
/// The largest declared size: what a JS number holds exactly (the contracts' `Count`).
const MAX_BYTES: u64 = 1 << 53;
/// The staging file's name in its session folder.
const DATA: &str = "data";

/// A staged upload between chunks: the live record, the only authority on the session. It
/// changes only after the file operation behind the change succeeded.
struct Staging {
    file: File,
    /// The staging root it was opened under.
    root: FolderId,
    /// The declared size.
    bytes: u64,
    /// The verified, synced length.
    committed: u64,
    /// The BLAKE3 of `[0, committed)`.
    hasher: blake3::Hasher,
    /// A file operation failed (a write, a sync, a cut back, a resume's cut or rehash): the file
    /// no longer answers to `committed`, for good. Only a discard is taken.
    poisoned: bool,
    #[cfg(test)]
    hooks: StagingHooks,
}

/// Test hooks of one staging file: a write reaching past an offset fails there, the next cut
/// back fails.
#[cfg(test)]
#[derive(Default)]
struct StagingHooks {
    fail_after: Option<u64>,
    fail_truncate: bool,
}

enum State {
    Idle(Box<Staging>),
    /// A discard failed with no record to keep (none here, or its handle closed for the delete
    /// on Windows): poisoned, discard-pending, under this root.
    Pending(FolderId),
    /// A chunk, an open, a resume or a discard has it.
    Busy,
}

impl State {
    fn root(&self) -> Option<FolderId> {
        match self {
            State::Idle(st) => Some(st.root),
            State::Pending(root) => Some(*root),
            State::Busy => None,
        }
    }

    fn poisoned(&self) -> bool {
        match self {
            State::Idle(st) => st.poisoned,
            State::Pending(_) => true,
            State::Busy => false,
        }
    }
}

type Map = Arc<Mutex<HashMap<String, State>>>;

/// The staging files open in this process, by session id.
#[derive(Default)]
pub struct Sessions {
    map: Map,
    #[cfg(test)]
    hooks: SessionHooks,
}

/// Test hooks: the next prefix read fails, the next sync of a resume's cut fails; a call between
/// a discard's hold and its deletion.
#[cfg(test)]
#[derive(Default)]
struct SessionHooks {
    fail_read: std::sync::atomic::AtomicBool,
    fail_sync: std::sync::atomic::AtomicBool,
    fail_root: std::sync::atomic::AtomicBool,
    fail_reopen: std::sync::atomic::AtomicBool,
    #[allow(clippy::type_complexity)]
    before_remove: Mutex<Option<Box<dyn FnOnce(&Sessions) + Send>>>,
}

/// A session's committed offset, declared size and the BLAKE3 of what is committed.
#[allow(dead_code)] // `ingestFinish` (plan Task 3) and the native tests read it.
#[derive(Debug)]
pub struct Digest {
    pub offset: u64,
    pub bytes: u64,
    pub hash: blake3::Hash,
}

/// Takes a one-shot failure hook.
#[cfg(test)]
fn injected(hook: &std::sync::atomic::AtomicBool) -> bool {
    hook.swap(false, std::sync::atomic::Ordering::SeqCst)
}

fn lock(map: &Map) -> MutexGuard<'_, HashMap<String, State>> {
    // No call under the map can panic but an allocation.
    map.lock().unwrap_or_else(|p| p.into_inner())
}

/// Ends a `Busy` hold of `session`: back to idle with `staging`, or gone without.
fn settle(map: &Map, session: &str, staging: Option<Box<Staging>>) {
    put(map, session, staging.map(State::Idle));
}

/// Leaves `session` in `state`, or gone without.
fn put(map: &Map, session: &str, state: Option<State>) {
    let mut map = lock(map);
    match state {
        Some(s) => map.insert(session.to_string(), s),
        None => map.remove(session),
    };
}

/// The staging root `dir` (opened without following a link at it, checked owner-only) and its
/// identity.
fn root_of(dir: &Path, session: &str) -> Result<(File, FolderId), Error> {
    let root = os::open_root(dir).map_err(|e| open_error(e, dir, session, true))?;
    let id = folder_id(&root).map_err(|e| io_error("inspect", &e))?;
    Ok((root, id))
}

/// Takes `session` for a call (`Busy`) after `check` passed on what is there; returns what was.
fn hold(
    map: &Map,
    session: &str,
    check: impl FnOnce(Option<&State>) -> Result<(), Error>,
) -> Result<Option<State>, Error> {
    let mut map = lock(map);
    let state = map.get(session);
    if matches!(state, Some(State::Busy)) {
        return Err(busy(session));
    }
    check(state)?;
    Ok(map.insert(session.to_string(), State::Busy))
}

impl Staging {
    fn new(file: File, root: FolderId, bytes: u64, committed: u64, hasher: blake3::Hasher) -> Self {
        Staging {
            file,
            root,
            bytes,
            committed,
            hasher,
            poisoned: false,
            #[cfg(test)]
            hooks: StagingHooks::default(),
        }
    }

    /// Cuts the file back to `committed`; a failure poisons the session.
    fn truncate(&mut self) -> io::Result<()> {
        #[cfg(test)]
        if std::mem::take(&mut self.hooks.fail_truncate) {
            self.poisoned = true;
            return Err(io::Error::other("injected truncate failure"));
        }
        let cut = self.file.set_len(self.committed);
        self.poisoned |= cut.is_err();
        cut
    }

    fn write_at(&mut self, buf: &[u8], at: u64) -> io::Result<()> {
        #[cfg(test)]
        if let Some(limit) = self.hooks.fail_after.filter(|&n| at + buf.len() as u64 > n) {
            self.hooks.fail_after = None;
            let keep = usize::try_from(limit.saturating_sub(at)).unwrap_or(usize::MAX);
            os::write_all_at(&self.file, &buf[..keep.min(buf.len())], at)?;
            return Err(io::Error::other("injected write failure"));
        }
        os::write_all_at(&self.file, buf, at)
    }
}

impl Sessions {
    /// Creates the private staging file `<dir>/<session>/data` for `bytes` bytes (module docs).
    pub fn open(&self, dir: &Path, session: &str, bytes: u64) -> Result<(), Error> {
        check_id(session)?;
        check_bytes(bytes)?;
        let (root, id) = root_of(dir, session)?;
        hold(&self.map, session, |state| {
            match state.and_then(State::root) {
                Some(r) if r != id => Err(other_root(dir)),
                Some(_) => Err(exists(dir, session)),
                None => Ok(()),
            }
        })?;
        match os::create(&root, session) {
            Ok(file) => {
                let st = Staging::new(file, id, bytes, 0, blake3::Hasher::new());
                settle(&self.map, session, Some(Box::new(st)));
                Ok(())
            }
            Err(e) => {
                settle(&self.map, session, None);
                Err(open_error(e, dir, session, false))
            }
        }
    }

    /// The session's one chunk `[offset, offset + len)` with the hash `chunk_hash`
    /// (`blake3:<hex>`): `INGEST_NOT_FOUND` for a session not open here, `INGEST_BUSY` while
    /// another call has it, `IO_ERROR {reason: poisoned}` for a poisoned one, `INGEST_OFFSET
    /// {expected}` off the committed offset, `INVALID_REQUEST` for an empty chunk, one past the
    /// declared size or a first chunk shorter than the sniff's head (`firstChunkShort`).
    pub fn write(
        &self,
        session: &str,
        offset: u64,
        len: u64,
        chunk_hash: &str,
    ) -> Result<Chunk, Error> {
        let expected = parse_hash(chunk_hash)?;
        let staging = {
            let mut map = lock(&self.map);
            let state = map.get_mut(session).ok_or_else(|| not_found(session))?;
            if state.poisoned() {
                return Err(poisoned(session));
            }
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
            if offset == 0 && len < SNIFF_HEAD.min(st.bytes) {
                return Err(invalid(
                    "the first chunk holds at least the first 512 bytes (or the whole upload)",
                    json!({ "reason": "firstChunkShort", "len": len, "bytes": st.bytes }),
                ));
            }
            let State::Idle(st) = std::mem::replace(state, State::Busy) else {
                unreachable!("matched above")
            };
            st
        };
        Ok(Chunk::new(
            self.map.clone(),
            session,
            staging,
            offset,
            len,
            expected,
        ))
    }

    /// Sets `session` (open here and idle, or reopened after a restart, checked as above) at the
    /// committed `offset`: the file is cut to `offset`, synced and `[0, offset)` rehashed from it,
    /// and only then do the offset and hasher change, together. `INGEST_OFFSET {expected}` when
    /// less than `offset` is staged (nothing changed), `INGEST_NOT_FOUND` when nothing is; a
    /// failed cut, sync, rehash or reopen (an I/O error) poisons the session (`IO_ERROR`); a
    /// poisoned session's resume is refused (`IO_ERROR {reason: poisoned}`).
    pub fn resume(&self, dir: &Path, session: &str, bytes: u64, offset: u64) -> Result<u64, Error> {
        check_id(session)?;
        check_bytes(bytes)?;
        if offset > bytes {
            return Err(invalid(
                "the offset is past the upload's size",
                json!({ "offset": offset, "bytes": bytes }),
            ));
        }
        let (root, id) = root_of(dir, session)?;
        let held = hold(&self.map, session, |state| match state {
            Some(s) if s.root() != Some(id) => Err(other_root(dir)),
            Some(s) if s.poisoned() => Err(poisoned(session)),
            _ => Ok(()),
        })?;
        let (mut st, live) = match held {
            Some(State::Idle(st)) => (st, true),
            _ => match self.reopen(&root, session) {
                Ok(file) => (
                    Box::new(Staging::new(file, id, bytes, 0, blake3::Hasher::new())),
                    false,
                ),
                Err(e) => {
                    let state = matches!(e, OpenErr::Io(..)).then_some(State::Pending(id));
                    put(&self.map, session, state);
                    return Err(open_error(e, dir, session, false));
                }
            },
        };
        let staged = match st.file.metadata() {
            Ok(m) => m.len(),
            Err(e) => {
                st.poisoned = true;
                settle(&self.map, session, Some(st));
                return Err(io_error("inspect", &e));
            }
        };
        if staged < offset {
            settle(&self.map, session, live.then_some(st));
            return Err(offset_error(staged));
        }
        match self.recut(&mut st, staged, offset) {
            Ok(hasher) => {
                st.committed = offset;
                st.hasher = hasher;
                st.bytes = bytes;
                settle(&self.map, session, Some(st));
                Ok(offset)
            }
            Err(e) => {
                st.poisoned = true;
                settle(&self.map, session, Some(st));
                Err(e)
            }
        }
    }

    /// Cuts `st`'s file from `staged` bytes to `offset`, syncs the cut, and hashes `[0, offset)`
    /// from the file.
    fn recut(&self, st: &mut Staging, staged: u64, offset: u64) -> Result<blake3::Hasher, Error> {
        #[cfg(test)]
        let (fail_cut, fail_sync, fail_read) = (
            std::mem::take(&mut st.hooks.fail_truncate),
            injected(&self.hooks.fail_sync),
            injected(&self.hooks.fail_read),
        );
        #[cfg(not(test))]
        let (fail_cut, fail_sync, fail_read) = (false, false, false);
        let fail = |what: &str| io::Error::other(format!("injected {what} failure"));
        if staged > offset {
            let cut = if fail_cut {
                Err(fail("truncate"))
            } else {
                st.file.set_len(offset)
            };
            cut.map_err(|e| truncate_error(&e, None))?;
            let synced = if fail_sync {
                Err(fail("sync"))
            } else {
                fin_store::fsio::sync_file(&st.file)
            };
            synced.map_err(|e| io_error("sync", &e))?;
        }
        let mut hasher = blake3::Hasher::new();
        let mut buf = vec![0u8; READ_PIECE];
        let mut at = 0u64;
        while at < offset {
            let n = usize::try_from(offset - at).map_or(READ_PIECE, |left| left.min(READ_PIECE));
            let read = if fail_read && at == 0 {
                Err(fail("read"))
            } else {
                os::read_exact_at(&st.file, &mut buf[..n], at)
            };
            read.map_err(|e| io_error("read", &e))?;
            hasher.update(&buf[..n]);
            at += n as u64;
        }
        Ok(hasher)
    }

    /// Ends `session` here and removes `data` and its folder by name, never following a link
    /// (module docs); done already when nothing is there, the root included. The session is held
    /// from before the root's open through the deletion; a failure leaves it poisoned and
    /// discard-pending, and a retry repeats it until the folder is gone. `INGEST_BUSY` while
    /// another call has it.
    pub fn discard(&self, dir: &Path, session: &str) -> Result<(), Error> {
        check_id(session)?;
        let mut held = hold(&self.map, session, |_| Ok(()))?;
        let (root, id) = match self.discard_root(dir, session) {
            Err(e) if e.code == "INGEST_NOT_FOUND" => {
                settle(&self.map, session, None);
                return Ok(());
            }
            Err(e) => {
                if let Some(State::Idle(st)) = &mut held {
                    st.poisoned = true;
                }
                put(&self.map, session, held);
                return Err(e);
            }
            Ok(r) => r,
        };
        if held.as_ref().and_then(State::root).is_some_and(|r| r != id) {
            put(&self.map, session, held);
            return Err(other_root(dir));
        }
        let mut held = match held {
            Some(State::Idle(st)) => Some(st),
            _ => None,
        };
        // Windows deletes a file once its last handle closes: the record's goes first there (a
        // failed discard leaves the session poisoned, never resumable, so it needs none).
        if cfg!(windows) {
            held = None;
        }
        #[cfg(test)]
        if let Some(f) = self.hooks.before_remove.lock().unwrap().take() {
            f(self);
        }
        match os::remove(&root, session) {
            Ok(()) => {
                drop(held);
                settle(&self.map, session, None);
                Ok(())
            }
            Err(e) => {
                let state = match held {
                    Some(mut st) => {
                        st.poisoned = true;
                        State::Idle(st)
                    }
                    None => State::Pending(id),
                };
                lock(&self.map).insert(session.to_string(), state);
                Err(open_error(e, dir, session, false))
            }
        }
    }

    /// A discard's open of the staging root (with its test hook).
    fn discard_root(&self, dir: &Path, session: &str) -> Result<(File, FolderId), Error> {
        #[cfg(test)]
        if injected(&self.hooks.fail_root) {
            return Err(io_error("open", &io::Error::other("injected open failure")));
        }
        root_of(dir, session)
    }

    /// A resume's reopen of `session`'s file after a restart (with its test hook).
    fn reopen(&self, root: &File, session: &str) -> Result<File, OpenErr> {
        #[cfg(test)]
        if injected(&self.hooks.fail_reopen) {
            return Err(OpenErr::Io(
                "open",
                io::Error::other("injected open failure"),
            ));
        }
        os::reopen(root, session)
    }

    /// The committed offset, declared size and BLAKE3 of what is committed of `session`;
    /// `IO_ERROR {reason: poisoned}` once a file operation on it failed.
    #[allow(dead_code)] // `ingestFinish` (plan Task 3) and the native tests call it.
    pub fn digest(&self, session: &str) -> Result<Digest, Error> {
        match lock(&self.map).get(session) {
            Some(s) if s.poisoned() => Err(poisoned(session)),
            Some(State::Idle(st)) => Ok(Digest {
                offset: st.committed,
                bytes: st.bytes,
                hash: st.hasher.finalize(),
            }),
            Some(_) => Err(busy(session)),
            None => Err(not_found(session)),
        }
    }
}

#[cfg(test)]
#[allow(dead_code)] // the native tests' hooks
impl Sessions {
    /// The next write of `session` reaching past `offset` fails there.
    pub fn fail_writes_after_for_test(&self, session: &str, offset: u64) {
        if let Some(State::Idle(st)) = lock(&self.map).get_mut(session) {
            st.hooks.fail_after = Some(offset);
        }
    }

    /// The next cut back of `session` fails.
    pub fn fail_truncate_for_test(&self, session: &str) {
        if let Some(State::Idle(st)) = lock(&self.map).get_mut(session) {
            st.hooks.fail_truncate = true;
        }
    }

    /// The next read of a staged prefix fails.
    pub fn fail_next_read_for_test(&self) {
        self.hooks
            .fail_read
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    /// The next sync of a resume's cut fails.
    pub fn fail_next_sync_for_test(&self) {
        self.hooks
            .fail_sync
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    /// The next discard's open of the staging root fails.
    pub fn fail_next_root_open_for_test(&self) {
        self.hooks
            .fail_root
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    /// The next resume's reopen of a staging file fails (an I/O error).
    pub fn fail_next_reopen_for_test(&self) {
        self.hooks
            .fail_reopen
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    /// `f` runs in the next discard, between its hold of the session and the deletion.
    pub fn before_remove_for_test(&self, f: impl FnOnce(&Sessions) + Send + 'static) {
        *self.hooks.before_remove.lock().unwrap() = Some(Box::new(f));
    }
}

/// The next session folder made fails before its `data` (process-wide: `ingest_staging_serial`).
#[cfg(test)]
#[allow(dead_code)]
pub fn fail_next_data_create_for_test() {
    os::FAIL_DATA_FOR_TEST.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// `f` runs once in the next create whose umask left its folder unopenable, before its chmod
/// (process-wide: `ingest_staging_serial`).
#[cfg(all(test, unix))]
#[allow(dead_code)]
pub fn before_folder_chmod_for_test(f: impl FnOnce() + Send + 'static) {
    *os::BEFORE_CHMOD_FOR_TEST.lock().unwrap() = Some(Box::new(f));
}
