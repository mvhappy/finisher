//! The remote-ingest staging file and its resumable hash (plan 2026-11-28-remote-ingest Task 2,
//! arch §20): the bytes a device uploads land in `<dir>/<sessionId>/data` (`dir`: the server's
//! `<server-data>/ingest`, made private by `finisherd`), one verified chunk at a time. No napi
//! here: `ingest/mod.rs` runs each call on the libuv pool; `tests/ingest_staging*.rs` include it.
//!
//! - **Created private and confined:** `dir` is opened without following a link at it, the
//!   session folder is made in it and `data` in that folder, each relative to its parent's open
//!   handle (`mkdirat`/`openat` with `O_NOFOLLOW`; Windows `NtCreateFile` with `RootDirectory`
//!   and an owner-only protected DACL in the call), with their modes set on the handles whatever
//!   the umask, and each handle checked: this user's, no group or other bit (the DACL, read from
//!   the handle, on Windows), one link, no link or reparse point. A link or file already at either
//!   name is never followed or taken over (`SERVER_DATA_UNSAFE`, `ALREADY_EXISTS`); a session
//!   folder whose `data` could not be made is removed again.
//! - **Bound to its root:** a session open here belongs to the root it was opened under (its
//!   folder identity): a resume, discard or open naming another is `INVALID_REQUEST {reason:
//!   otherStagingRoot}`. Ids are the server's canonical `[a-z0-9_-]{1,64}`, one name in the
//!   table and on a case-insensitive volume alike.
//! - **One holder at a time:** a chunk ([`Sessions::write`]), an open, a resume or a discard holds
//!   the session for its whole run (a discard through the deletion, also of a session not open
//!   here); anything else meanwhile is `INGEST_BUSY`. The chunk's rules are in `staging_chunk.rs`.
//! - **Resumable:** after a restart, [`Sessions::resume`] reopens the file (checked as above),
//!   reads and hashes the committed prefix, and only then cuts anything past it (a crash between
//!   the `fsync` and the caller's record), so a failing read changes nothing.
//! - **Rollback reported:** a cut back that fails is the call's error (`IO_ERROR {op:
//!   truncate}`) and leaves the session dirty: [`Sessions::digest`] refuses it until the next
//!   chunk or resume cuts the tail.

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

/// A staged upload between chunks.
struct Staging {
    /// `None` once a discard closed it and then failed: the session stays dirty until a resume
    /// reopens it.
    file: Option<File>,
    /// The staging root it was opened under.
    root: FolderId,
    /// The declared size.
    bytes: u64,
    /// The verified, synced length.
    committed: u64,
    /// The BLAKE3 of `[0, committed)`.
    hasher: blake3::Hasher,
    /// A cut back failed: the file may hold bytes past `committed`, cut before the next chunk.
    dirty: bool,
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
    /// A chunk, an open, a resume or a discard has it.
    Busy,
}

type Map = Arc<Mutex<HashMap<String, State>>>;

/// The staging files open in this process, by session id.
#[derive(Default)]
pub struct Sessions {
    map: Map,
    #[cfg(test)]
    hooks: SessionHooks,
}

/// Test hooks: the next prefix read fails; a call between a discard's hold and its deletion.
#[cfg(test)]
#[derive(Default)]
struct SessionHooks {
    fail_read: std::sync::atomic::AtomicBool,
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

fn lock(map: &Map) -> MutexGuard<'_, HashMap<String, State>> {
    // No call under the map can panic but an allocation.
    map.lock().unwrap_or_else(|p| p.into_inner())
}

/// Ends a `Busy` hold of `session`: back to idle with `staging`, or gone without.
fn settle(map: &Map, session: &str, staging: Option<Box<Staging>>) {
    let mut map = lock(map);
    match staging {
        Some(st) => map.insert(session.to_string(), State::Idle(st)),
        None => map.remove(session),
    };
}

/// The staging root `dir`, opened without following a link at it, and its identity.
fn root_of(dir: &Path, session: &str) -> Result<(File, FolderId), Error> {
    let root = os::open_root(dir).map_err(|e| open_error(e, dir, session, true))?;
    let id = folder_id(&root).map_err(|e| io_error("inspect", &e))?;
    Ok((root, id))
}

impl Staging {
    fn new(file: File, root: FolderId, bytes: u64, committed: u64, hasher: blake3::Hasher) -> Self {
        Staging {
            file: Some(file),
            root,
            bytes,
            committed,
            hasher,
            dirty: false,
            #[cfg(test)]
            hooks: StagingHooks::default(),
        }
    }

    /// The open staging file (`NotFound` once a failed discard closed it).
    fn handle(&self) -> io::Result<&File> {
        self.file
            .as_ref()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "the staging file is closed"))
    }

    /// Cuts the file back to `committed`; a failure leaves it dirty.
    fn truncate(&mut self) -> io::Result<()> {
        #[cfg(test)]
        if std::mem::take(&mut self.hooks.fail_truncate) {
            self.dirty = true;
            return Err(io::Error::other("injected truncate failure"));
        }
        let cut = self.handle().and_then(|f| f.set_len(self.committed));
        self.dirty = cut.is_err();
        cut
    }

    fn write_at(&mut self, buf: &[u8], at: u64) -> io::Result<()> {
        #[cfg(test)]
        if let Some(limit) = self.hooks.fail_after.filter(|&n| at + buf.len() as u64 > n) {
            self.hooks.fail_after = None;
            let keep = usize::try_from(limit.saturating_sub(at)).unwrap_or(usize::MAX);
            os::write_all_at(self.handle()?, &buf[..keep.min(buf.len())], at)?;
            return Err(io::Error::other("injected write failure"));
        }
        os::write_all_at(self.handle()?, buf, at)
    }
}

impl Sessions {
    /// Creates the private staging file `<dir>/<session>/data` for `bytes` bytes (module docs).
    pub fn open(&self, dir: &Path, session: &str, bytes: u64) -> Result<(), Error> {
        check_id(session)?;
        check_bytes(bytes)?;
        let (root, id) = root_of(dir, session)?;
        {
            let mut map = lock(&self.map);
            match map.get(session) {
                Some(State::Busy) => return Err(busy(session)),
                Some(State::Idle(st)) if st.root != id => return Err(other_root(dir)),
                Some(State::Idle(_)) => return Err(exists(dir, session)),
                None => map.insert(session.to_string(), State::Busy),
            };
        }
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
    /// another call has it, `INGEST_OFFSET {expected}` off the committed offset, `INVALID_REQUEST`
    /// for an empty chunk, one past the declared size or a first chunk shorter than the sniff's
    /// head (`firstChunkShort`), `IO_ERROR {op: truncate}` when a dirty tail cannot be cut.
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
        if staging.dirty
            && let Err(e) = staging.truncate()
        {
            settle(&self.map, session, Some(staging));
            return Err(truncate_error(&e, None));
        }
        Ok(Chunk::new(
            self.map.clone(),
            session,
            staging,
            offset,
            len,
            expected,
        ))
    }

    /// Reopens the staging file of `session` (after a restart, or open here and idle) at the
    /// committed `offset`: the hasher is rebuilt from `[0, offset)` and only then is anything past
    /// it cut. `INGEST_OFFSET {expected}` when less than `offset` is staged (for a session open
    /// here, committed: a dirty one's tail is not), `INGEST_NOT_FOUND` when nothing is; a refusal
    /// or failure before the cut changes nothing.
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
        let held = {
            let mut map = lock(&self.map);
            match map.get(session) {
                Some(State::Busy) => return Err(busy(session)),
                Some(State::Idle(st)) if st.root != id => return Err(other_root(dir)),
                _ => {}
            }
            match map.insert(session.to_string(), State::Busy) {
                Some(State::Idle(st)) => Some(st),
                _ => None,
            }
        };
        // A session open here knows what it committed; past it (bytes a failed cut back left)
        // nothing was verified.
        if let Some(committed) = held.as_ref().map(|st| st.committed).filter(|&c| offset > c) {
            settle(&self.map, session, held);
            return Err(offset_error(committed));
        }
        // A failure from here on never drops or downgrades a live record: it goes back idle,
        // its committed offset unchanged (dirty when the file may have changed).
        let restore = |held: Option<Box<Staging>>, changed: bool| {
            settle(
                &self.map,
                session,
                held.map(|mut st| {
                    st.dirty |= changed;
                    st
                }),
            );
        };
        let mut held = held;
        let reopened = match held.as_mut().and_then(|st| st.file.take()) {
            Some(f) => Ok(f),
            None => os::reopen(&root, session),
        };
        let file = match reopened {
            Ok(f) => f,
            Err(e) => {
                restore(held, false);
                return Err(open_error(e, dir, session, false));
            }
        };
        #[cfg(test)]
        let fail_cut = held
            .as_mut()
            .is_some_and(|st| std::mem::take(&mut st.hooks.fail_truncate));
        #[cfg(not(test))]
        let fail_cut = false;
        match self.rebuild(&file, offset, fail_cut) {
            Ok(hasher) => {
                let st = Staging::new(file, id, bytes, offset, hasher);
                settle(&self.map, session, Some(Box::new(st)));
                Ok(offset)
            }
            Err((e, changed)) => {
                if let Some(st) = held.as_mut() {
                    st.file = Some(file);
                }
                restore(held, changed);
                Err(*e)
            }
        }
    }

    /// The BLAKE3 of `[0, offset)` of `file`, read and hashed before anything past `offset` is
    /// cut; the error says whether the file changed.
    fn rebuild(
        &self,
        file: &File,
        offset: u64,
        fail_cut: bool,
    ) -> Result<blake3::Hasher, (Box<Error>, bool)> {
        let staged = file
            .metadata()
            .map_err(|e| (Box::new(io_error("inspect", &e)), false))?
            .len();
        if staged < offset {
            return Err((Box::new(offset_error(staged)), false));
        }
        let mut hasher = blake3::Hasher::new();
        let mut buf = vec![0u8; READ_PIECE];
        let mut at = 0u64;
        while at < offset {
            let n = usize::try_from(offset - at).map_or(READ_PIECE, |left| left.min(READ_PIECE));
            #[cfg(test)]
            if self
                .hooks
                .fail_read
                .swap(false, std::sync::atomic::Ordering::SeqCst)
            {
                let e = io::Error::other("injected read failure");
                return Err((Box::new(io_error("read", &e)), false));
            }
            os::read_exact_at(file, &mut buf[..n], at)
                .map_err(|e| (Box::new(io_error("read", &e)), false))?;
            hasher.update(&buf[..n]);
            at += n as u64;
        }
        if staged > offset {
            if fail_cut {
                let e = io::Error::other("injected truncate failure");
                return Err((Box::new(truncate_error(&e, None)), true));
            }
            file.set_len(offset)
                .map_err(|e| (Box::new(truncate_error(&e, None)), true))?;
            fin_store::fsio::sync_file(file).map_err(|e| (Box::new(io_error("sync", &e)), true))?;
        }
        Ok(hasher)
    }

    /// Ends `session` here and removes its staging folder (a link there is removed, never
    /// followed; the folder and its `data` are checked as a resume checks them before anything
    /// goes, `SERVER_DATA_UNSAFE` else); done already when nothing is there. The session is held until the folder is
    /// gone, so nothing reopens it meanwhile: `INGEST_BUSY` while another call has it.
    pub fn discard(&self, dir: &Path, session: &str) -> Result<(), Error> {
        check_id(session)?;
        let (root, id) = match root_of(dir, session) {
            Err(e) if e.code == "INGEST_NOT_FOUND" => return Ok(()),
            r => r?,
        };
        let held = {
            let mut map = lock(&self.map);
            match map.get(session) {
                Some(State::Busy) => return Err(busy(session)),
                Some(State::Idle(st)) if st.root != id => return Err(other_root(dir)),
                _ => {}
            }
            match map.insert(session.to_string(), State::Busy) {
                Some(State::Idle(st)) => Some(st),
                _ => None,
            }
        };
        // The handle closes first (Windows deletes a file once its last handle is gone); the
        // record stays until the folder is gone.
        let mut held = held;
        if let Some(st) = held.as_mut() {
            st.file = None;
        }
        #[cfg(test)]
        if let Some(f) = self.hooks.before_remove.lock().unwrap().take() {
            f(self);
        }
        match os::remove(&root, session) {
            Ok(()) => {
                settle(&self.map, session, None);
                Ok(())
            }
            // A failed discard keeps a live record, idle and dirty with its committed offset.
            Err(e) => {
                settle(
                    &self.map,
                    session,
                    held.map(|mut st| {
                        st.dirty = true;
                        st
                    }),
                );
                Err(open_error(e, dir, session, false))
            }
        }
    }

    /// The committed offset, declared size and BLAKE3 of what is committed of `session`;
    /// `IO_ERROR {reason: dirty}` while a failed cut back left bytes past the offset.
    #[allow(dead_code)] // `ingestFinish` (plan Task 3) and the native tests call it.
    pub fn digest(&self, session: &str) -> Result<Digest, Error> {
        match lock(&self.map).get(session) {
            Some(State::Idle(st)) if st.dirty => Err(dirty()),
            Some(State::Idle(st)) => Ok(Digest {
                offset: st.committed,
                bytes: st.bytes,
                hash: st.hasher.finalize(),
            }),
            Some(State::Busy) => Err(busy(session)),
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

    /// `f` runs in the next discard, between its hold of the session and the deletion.
    pub fn before_remove_for_test(&self, f: impl FnOnce(&Sessions) + Send + 'static) {
        *self.hooks.before_remove.lock().unwrap() = Some(Box::new(f));
    }
}

/// The next session folder made fails before its `data` (process-wide: `ingest_staging_serial`).
#[cfg(all(test, unix))]
#[allow(dead_code)]
pub fn fail_next_data_create_for_test() {
    os::FAIL_DATA_FOR_TEST.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// `f` runs once at `at` in the next create or discard (process-wide: `ingest_staging_serial`).
#[cfg(all(test, unix))]
#[allow(dead_code)]
pub fn at_stage_for_test(at: Stage, f: impl FnOnce() + Send + 'static) {
    *os::HOOK_FOR_TEST.lock().unwrap() = Some((at, Box::new(f)));
}

#[cfg(all(test, unix))]
#[allow(unused_imports)]
pub use self::os::Stage;
