//! Remote ingest (plan 2026-11-28-remote-ingest, arch §20): the staging file a device's upload
//! lands in and its resumable hash ([`staging`], Task 2), as `ingestOpen`, `ingestWrite` (one
//! [`IngestChunk`] at a time per session), `ingestResume` and `ingestDiscard`; its placement
//! beneath the project's `sources/` ([`finish`], Task 3) as `ingestFinish`, with
//! `ingestPlacedName` and `ingestSweepTemps`. Every call runs on the libuv pool; the sessions open
//! in this process are one table, keyed by session id.

mod cleanup;
mod finish;
mod staging;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};

use fin_core::CoreError;
use napi::bindgen_prelude::{AsyncTask, Buffer};
use napi::{Env, Result, Task};
use napi_derive::napi;
use serde_json::json;

use self::cleanup::Cleanup;
use self::staging::{Chunk, MAX_PIECE, Sessions, piece_too_large};
use super::{guarded, reject};
use crate::create_beneath::{RootIdentity, folder_id};
use fin_probe::create::FolderId;

static SESSIONS: LazyLock<Sessions> = LazyLock::new(Sessions::default);
/// Unended chunks the JS side dropped, cut back on one worker, never on the JS thread.
static DROPPED: Cleanup<Chunk> = Cleanup::new("ingest-cleanup");

type Call<T> = Box<dyn FnOnce() -> std::result::Result<T, CoreError> + Send>;

fn run<T>(call: Option<Call<T>>) -> Result<T> {
    guarded(
        || match call {
            Some(call) => {
                // On the pool: a chunk parked when no cleanup worker could start is cut back here.
                DROPPED.here();
                call().map_err(reject)
            }
            None => Err(reject(CoreError::new("INTERNAL", "the call already ran"))),
        },
        || {},
    )
}

/// A call on the libuv pool for each answer type (napi's blanket `TypeName` for tasks rules out
/// one generic task).
macro_rules! ingest_task {
    ($name:ident, $make:ident, $t:ty) => {
        pub struct $name {
            call: Option<Call<$t>>,
        }

        fn $make(
            call: impl FnOnce() -> std::result::Result<$t, CoreError> + Send + 'static,
        ) -> AsyncTask<$name> {
            AsyncTask::new($name {
                call: Some(Box::new(call)),
            })
        }

        impl Task for $name {
            type Output = $t;
            type JsValue = $t;

            fn compute(&mut self) -> Result<$t> {
                run(self.call.take())
            }

            fn resolve(&mut self, _env: Env, output: $t) -> Result<$t> {
                Ok(output)
            }
        }
    };
}

ingest_task!(IngestUnitTask, unit_task, ());
ingest_task!(IngestOffsetTask, offset_task, f64);
ingest_task!(IngestChunkTask, chunk_task, IngestChunk);
ingest_task!(IngestFinishTask, finish_task, IngestPlaced);
ingest_task!(IngestNamesTask, names_task, Vec<String>);

/// A byte count or offset from JS: an integer from 0 to 2^53.
fn count(value: f64, field: &str) -> std::result::Result<u64, CoreError> {
    if value.is_finite() && value >= 0.0 && value.fract() == 0.0 && value <= (1u64 << 53) as f64 {
        return Ok(value as u64);
    }
    Err(CoreError::new(
        "INVALID_REQUEST",
        format!("{field} is an integer from 0 to 2^53"),
    )
    .with_details(json!({ "field": field })))
}

/// Creates the private staging file `<dir>/<sessionId>/data` for an upload of `bytes` bytes.
#[napi(catch_unwind)]
pub fn ingest_open(dir: String, session_id: String, bytes: f64) -> AsyncTask<IngestUnitTask> {
    unit_task(move || SESSIONS.open(dir.as_ref(), &session_id, count(bytes, "bytes")?))
}

/// The session's one chunk `[offset, offset + len)`, hashing to `chunkHash`.
#[napi(catch_unwind)]
pub fn ingest_write(
    session_id: String,
    offset: f64,
    len: f64,
    chunk_hash: String,
) -> AsyncTask<IngestChunkTask> {
    chunk_task(move || {
        let (offset, len) = (count(offset, "offset")?, count(len, "len")?);
        let chunk = SESSIONS.write(&session_id, offset, len, &chunk_hash)?;
        Ok(IngestChunk {
            session: session_id,
            held: Arc::new(Held {
                busy: AtomicBool::new(false),
                chunk: Mutex::new(Some(chunk)),
            }),
        })
    })
}

/// Reopens the session's staging file at the committed `offset` (after a restart), cutting what
/// lies past it and rebuilding its hash; resolves to `offset`.
#[napi(catch_unwind)]
pub fn ingest_resume(
    dir: String,
    session_id: String,
    bytes: f64,
    offset: f64,
) -> AsyncTask<IngestOffsetTask> {
    offset_task(move || {
        let (bytes, offset) = (count(bytes, "bytes")?, count(offset, "offset")?);
        SESSIONS
            .resume(dir.as_ref(), &session_id, bytes, offset)
            .map(|o| o as f64)
    })
}

/// Ends the session here and removes its staging folder.
#[napi(catch_unwind)]
pub fn ingest_discard(dir: String, session_id: String) -> AsyncTask<IngestUnitTask> {
    unit_task(move || SESSIONS.discard(dir.as_ref(), &session_id))
}

/// What `ingestFinish` asks for.
#[napi(object)]
pub struct IngestFinishRequest {
    /// The staging root the session was opened under.
    pub dir: String,
    pub session_id: String,
    /// The declared `blake3:` content hash.
    pub expected: String,
    /// The project folder, canonical, and its identity recorded at begin.
    pub project_root: String,
    pub root_identity: RootIdentity,
    /// The client's file name.
    pub name: String,
    /// `.~fin-<ulid>.tmp`, recorded in the session row before the call.
    pub temp_name: String,
}

/// What `ingestFinish` placed.
#[napi(object)]
pub struct IngestPlaced {
    /// The file's name in `sources/`, as on disk.
    pub name: String,
    pub created: bool,
    pub fingerprint: String,
    pub content_hash: String,
    pub bytes: f64,
    /// The staging file was moved (same volume), not copied.
    pub moved: bool,
}

/// A root identity from JS, checked on the pool (a bad one rejects the promise).
fn identity(id: RootIdentity) -> impl FnOnce() -> std::result::Result<FolderId, CoreError> {
    let expect = folder_id(Some(id));
    move || {
        expect.ok().flatten().ok_or_else(|| {
            CoreError::new(
                "INVALID_REQUEST",
                "a root identity is two unsigned 64-bit integers",
            )
            .with_details(json!({ "field": "rootIdentity" }))
        })
    }
}

/// Places the session's whole, verified upload write-once beneath the project's `sources/`.
#[napi(catch_unwind)]
pub fn ingest_finish(request: IngestFinishRequest) -> AsyncTask<IngestFinishTask> {
    let IngestFinishRequest {
        dir,
        session_id,
        expected,
        project_root,
        root_identity,
        name,
        temp_name,
    } = request;
    let expect = identity(root_identity);
    finish_task(move || {
        let placed = finish::finish(
            &SESSIONS,
            &finish::Finish {
                dir: dir.as_ref(),
                session: &session_id,
                expected: &expected,
                project_root: project_root.as_ref(),
                expect: expect()?,
                name: &name,
                temp: &temp_name,
            },
        )?;
        Ok(IngestPlaced {
            name: placed.name,
            created: placed.created,
            fingerprint: placed.fingerprint,
            content_hash: placed.content_hash,
            bytes: placed.bytes as f64,
            moved: placed.moved,
        })
    })
}

/// The name a file of `contentHash` sent as `name` places under first.
#[napi(catch_unwind)]
pub fn ingest_placed_name(name: String, content_hash: String) -> Result<String> {
    finish::placed_name(&name, &content_hash).map_err(reject)
}

/// Removes the stale temporaries in the project's `sources/` not in `keep`; resolves to the
/// names removed.
#[napi(catch_unwind)]
pub fn ingest_sweep_temps(
    project_root: String,
    root_identity: RootIdentity,
    keep: Vec<String>,
) -> AsyncTask<IngestNamesTask> {
    let expect = identity(root_identity);
    names_task(move || finish::sweep_temps(project_root.as_ref(), expect()?, &keep))
}

/// One chunk being written ([`ingest_write`]). One call on it at a time, reserved on the JS
/// thread before anything is copied, so unawaited pushes never pile up copies (a second call is
/// `INGEST_BUSY`); a piece is at most 1 MiB (`INVALID_REQUEST {reason: pieceTooLarge}`, refused
/// uncopied, ending the chunk). An unended chunk the JS side drops is cut back off the JS thread
/// ([`cleanup`]).
#[napi]
pub struct IngestChunk {
    session: String,
    held: Arc<Held>,
}

/// The chunk and its one reservation.
struct Held {
    busy: AtomicBool,
    chunk: Mutex<Option<Chunk>>,
}

/// A call's hold of the chunk, given back when its task ends or is dropped unrun.
struct Reserved(Arc<Held>);

impl Drop for Reserved {
    fn drop(&mut self) {
        self.0.busy.store(false, Ordering::Release);
    }
}

impl Reserved {
    /// The chunk (`None` once it ended). A call that panicked mid-chunk ends it (cut back by its
    /// drop).
    fn chunk(&self) -> std::result::Result<MutexGuard<'_, Option<Chunk>>, CoreError> {
        self.0.chunk.lock().map_err(|p| {
            p.into_inner().take();
            CoreError::new("INTERNAL", "the chunk failed")
        })
    }
}

impl IngestChunk {
    fn reserve(&self) -> std::result::Result<Reserved, CoreError> {
        if self.held.busy.swap(true, Ordering::AcqRel) {
            return Err(
                CoreError::new("INGEST_BUSY", "another call on this chunk is running")
                    .with_details(json!({ "session": self.session })),
            );
        }
        Ok(Reserved(self.held.clone()))
    }
}

fn ended() -> CoreError {
    CoreError::new("INVALID_REQUEST", "the chunk already ended").with_details(json!({}))
}

#[napi]
impl IngestChunk {
    /// Writes the next piece of the body. A call while another runs throws `INGEST_BUSY` here,
    /// on the JS thread, with no pool task (so it never waits for a pool thread the other holds).
    #[napi(catch_unwind)]
    pub fn push(&self, piece: Buffer) -> Result<AsyncTask<IngestUnitTask>> {
        let reserved = self.reserve().map_err(reject)?;
        let too_large = piece.len() > MAX_PIECE;
        let piece = if too_large {
            Vec::new()
        } else {
            piece.to_vec()
        };
        Ok(unit_task(move || {
            #[cfg(feature = "test-hooks")]
            gate::wait();
            let mut chunk = reserved.chunk()?;
            let chunk = chunk.as_mut().ok_or_else(ended)?;
            if too_large {
                return Err(chunk.refuse(piece_too_large()));
            }
            chunk.push(&piece)
        }))
    }

    /// Ends the chunk; resolves to the new committed offset (`INGEST_BUSY` as [`Self::push`]).
    #[napi(catch_unwind)]
    pub fn end(&self) -> Result<AsyncTask<IngestOffsetTask>> {
        let reserved = self.reserve().map_err(reject)?;
        Ok(offset_task(move || {
            let chunk = reserved.chunk()?.take().ok_or_else(ended)?;
            chunk.end().map(|o| o as f64)
        }))
    }

    /// Ends the chunk without committing it (nothing when it ended already); rejects with
    /// `IO_ERROR {op: truncate}` when the cut back fails (`INGEST_BUSY` as [`Self::push`]).
    #[napi(catch_unwind)]
    pub fn abort(&self) -> Result<AsyncTask<IngestUnitTask>> {
        let reserved = self.reserve().map_err(reject)?;
        Ok(unit_task(move || {
            let chunk = reserved.chunk()?.take();
            chunk.map_or(Ok(()), Chunk::abort)
        }))
    }
}

impl Drop for IngestChunk {
    fn drop(&mut self) {
        // The JS object was collected (a finalizer, on the JS thread): an unended chunk goes to
        // the cleanup worker, cut back there. A call in flight holds the chunk; its task drops it.
        let Ok(mut held) = self.held.chunk.try_lock() else {
            return;
        };
        if let Some(chunk) = held.take() {
            DROPPED.later(chunk);
        }
    }
}

/// Test hooks only: while closed, a push's task waits (at most 10 s) with its reservation held,
/// before it touches the chunk, so a test's second call meets it deterministically.
#[cfg(feature = "test-hooks")]
mod gate {
    use std::sync::{Condvar, Mutex};
    use std::time::Duration;

    static CLOSED: Mutex<bool> = Mutex::new(false);
    static CHANGED: Condvar = Condvar::new();

    pub(super) fn set(closed: bool) {
        *CLOSED.lock().unwrap_or_else(|p| p.into_inner()) = closed;
        CHANGED.notify_all();
    }

    pub(super) fn wait() {
        let closed = CLOSED.lock().unwrap_or_else(|p| p.into_inner());
        let _ = CHANGED.wait_timeout_while(closed, Duration::from_secs(10), |closed| *closed);
    }
}

/// Closes or opens the push gate ([`gate`]). Test hooks only.
#[cfg(feature = "test-hooks")]
#[napi(catch_unwind)]
pub fn ingest_push_gate_for_test(closed: bool) {
    gate::set(closed);
}
