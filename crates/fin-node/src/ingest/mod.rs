//! Remote ingest (plan 2026-11-28-remote-ingest, arch §20): the staging file a device's upload
//! lands in and its resumable hash ([`staging`], Task 2), as `ingestOpen`, `ingestWrite` (one
//! [`IngestChunk`] at a time per session), `ingestResume` and `ingestDiscard`. Every call runs on
//! the libuv pool; the sessions open in this process are one table, keyed by session id.

mod staging;

use std::sync::{Arc, LazyLock, Mutex, TryLockError};

use fin_core::CoreError;
use napi::bindgen_prelude::{AsyncTask, Buffer};
use napi::{Env, Result, Task};
use napi_derive::napi;
use serde_json::json;

use self::staging::{Chunk, Sessions};
use super::{guarded, reject};

static SESSIONS: LazyLock<Sessions> = LazyLock::new(Sessions::default);

type Call<T> = Box<dyn FnOnce() -> std::result::Result<T, CoreError> + Send>;

fn run<T>(call: Option<Call<T>>) -> Result<T> {
    guarded(
        || match call {
            Some(call) => call().map_err(reject),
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
            chunk: Arc::new(Mutex::new(Some(chunk))),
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

/// One chunk being written ([`ingest_write`]); one call on it at a time.
#[napi]
pub struct IngestChunk {
    session: String,
    chunk: Arc<Mutex<Option<Chunk>>>,
}

type Held = Arc<Mutex<Option<Chunk>>>;

/// Runs `f` on the chunk, `INGEST_BUSY` while another call on it runs.
fn with_chunk<T>(
    held: &Held,
    session: &str,
    f: impl FnOnce(&mut Option<Chunk>) -> std::result::Result<T, CoreError>,
) -> std::result::Result<T, CoreError> {
    match held.try_lock() {
        Ok(mut chunk) => f(&mut chunk),
        Err(TryLockError::WouldBlock) => Err(CoreError::new(
            "INGEST_BUSY",
            "another call on this chunk is running",
        )
        .with_details(json!({ "session": session }))),
        // A call panicked mid-chunk: the chunk ends (truncated back by its drop).
        Err(TryLockError::Poisoned(p)) => {
            p.into_inner().take();
            Err(CoreError::new("INTERNAL", "the chunk failed")
                .with_details(json!({ "session": session })))
        }
    }
}

fn ended() -> CoreError {
    CoreError::new("INVALID_REQUEST", "the chunk already ended").with_details(json!({}))
}

#[napi]
impl IngestChunk {
    /// Writes the next piece of the body.
    #[napi(catch_unwind)]
    pub fn push(&self, piece: Buffer) -> AsyncTask<IngestUnitTask> {
        let (held, session, piece) = (self.chunk.clone(), self.session.clone(), piece.to_vec());
        unit_task(move || {
            with_chunk(&held, &session, |c| {
                c.as_mut().ok_or_else(ended)?.push(&piece)
            })
        })
    }

    /// Ends the chunk; resolves to the new committed offset.
    #[napi(catch_unwind)]
    pub fn end(&self) -> AsyncTask<IngestOffsetTask> {
        let (held, session) = (self.chunk.clone(), self.session.clone());
        offset_task(move || {
            with_chunk(&held, &session, |c| {
                c.take().ok_or_else(ended)?.end().map(|o| o as f64)
            })
        })
    }

    /// Ends the chunk without committing it (nothing when it ended already).
    #[napi(catch_unwind)]
    pub fn abort(&self) -> AsyncTask<IngestUnitTask> {
        let (held, session) = (self.chunk.clone(), self.session.clone());
        unit_task(move || {
            with_chunk(&held, &session, |c| {
                if let Some(chunk) = c.take() {
                    chunk.abort();
                }
                Ok(())
            })
        })
    }
}
