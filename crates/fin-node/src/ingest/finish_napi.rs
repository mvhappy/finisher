//! The placement's bindings (plan 2026-11-28-remote-ingest Task 3): `ingestFinish`,
//! `ingestPlacedName`, `ingestSweepTemps`, `ingestFinishFromTemp` and `ingestRemovePlaced`
//! (Task 7) over
//! [`super::finish`], on the libuv pool.

use fin_core::CoreError;
use fin_probe::create::FolderId;
use napi::bindgen_prelude::AsyncTask;
use napi::{Env, Result, Task};
use napi_derive::napi;
use serde_json::json;

use super::{Call, SESSIONS, finish, reject, run};
use crate::create_beneath::{RootIdentity, folder_id};

ingest_task!(IngestFinishTask, finish_task, IngestPlaced);
ingest_task!(IngestNamesTask, names_task, Vec<String>);
ingest_task!(IngestRemovedTask, removed_task, bool);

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
    /// The placed file's mtime (ns since the epoch), device and file id, decimal, read from the
    /// handle it was placed through.
    pub mtime_ns: String,
    pub dev: String,
    pub ino: String,
}

fn answer(placed: fin_probe::ingest_place::Placed) -> IngestPlaced {
    IngestPlaced {
        name: placed.name,
        created: placed.created,
        fingerprint: placed.fingerprint,
        content_hash: placed.content_hash,
        bytes: placed.bytes as f64,
        moved: placed.moved,
        mtime_ns: placed.mtime_ns.to_string(),
        dev: placed.id.dev.to_string(),
        ino: placed.id.ino.to_string(),
    }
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
        Ok(answer(placed))
    })
}

/// What `ingestFinishFromTemp` asks for: a placing session's row after a restart.
#[napi(object)]
pub struct IngestLeftRequest {
    /// The project folder, canonical, and its identity recorded at begin.
    pub project_root: String,
    pub root_identity: RootIdentity,
    /// The declared `blake3:` content hash.
    pub expected: String,
    /// The client's file name.
    pub name: String,
    /// The temporary's name recorded in the session row.
    pub temp_name: String,
}

/// Places what a finish cut off after its same-volume move left in the project's `sources/`.
#[napi(catch_unwind)]
pub fn ingest_finish_from_temp(request: IngestLeftRequest) -> AsyncTask<IngestFinishTask> {
    let IngestLeftRequest {
        project_root,
        root_identity,
        expected,
        name,
        temp_name,
    } = request;
    let expect = identity(root_identity);
    finish_task(move || {
        let placed = finish::recover(
            project_root.as_ref(),
            expect()?,
            &expected,
            &name,
            &temp_name,
        )?;
        Ok(answer(placed))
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

/// Removes `name` from the project's `sources/` only while it is the file `placed` (its identity
/// from `ingestFinish`): a finish whose session ended meanwhile takes back what it created.
#[napi(catch_unwind)]
pub fn ingest_remove_placed(
    project_root: String,
    root_identity: RootIdentity,
    name: String,
    placed: RootIdentity,
) -> AsyncTask<IngestRemovedTask> {
    let expect = identity(root_identity);
    let id = identity(placed);
    removed_task(move || finish::remove_placed(project_root.as_ref(), expect()?, &name, id()?))
}
