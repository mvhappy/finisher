//! `createBeneath(root, path, bytes, expect?)` (the write twin of `readBeneath`, arch D52, #324): a
//! new small file created beneath a canonical root, its folder reached without a symlink and the
//! name created exclusively (`fin_probe::create::create_beneath`), on the libuv pool. `finisherd`
//! writes a session's notes through it (plan 7G Task 7), and makes their folder with
//! `mkdirBeneath` (`fin_probe::create::mkdir_beneath`, #396). Both take the root's identity as
//! the caller recorded it (`expect`, #620), compared on the open root handle.

use std::path::PathBuf;

use fin_core::CoreError;
use fin_probe::create::FolderId;
use napi::bindgen_prelude::{AsyncTask, BigInt, Buffer};
use napi::{Env, Result, Task};
use napi_derive::napi;

use super::{guarded, reject};

/// A folder's identity as a bigint `stat` reports it (`{dev, ino}` of `fs.stat(…, {bigint: true})`).
#[napi(object)]
pub struct RootIdentity {
    pub dev: BigInt,
    pub ino: BigInt,
}

fn folder_id(expect: Option<RootIdentity>) -> Result<Option<FolderId>> {
    let Some(id) = expect else { return Ok(None) };
    let word = |b: &BigInt| match b.get_u64() {
        (false, v, true) => Ok(v),
        _ => Err(reject(CoreError::new(
            "INVALID_REQUEST",
            "a root identity is two unsigned 64-bit integers",
        ))),
    };
    Ok(Some(FolderId {
        dev: word(&id.dev)?,
        ino: word(&id.ino)?,
    }))
}

pub struct CreateBeneathTask {
    root: PathBuf,
    path: PathBuf,
    bytes: Vec<u8>,
    expect: Option<FolderId>,
}

impl Task for CreateBeneathTask {
    type Output = ();
    type JsValue = ();

    fn compute(&mut self) -> Result<()> {
        let (root, path, bytes, expect) = (&self.root, &self.path, &self.bytes, self.expect);
        guarded(
            || fin_probe::create::create_beneath(root, path, bytes, expect).map_err(reject),
            || {},
        )
    }

    fn resolve(&mut self, _env: Env, _output: ()) -> Result<()> {
        Ok(())
    }
}

/// Creates `path` (inside the canonical `root`, its folder reached without a symlink) holding
/// `bytes`; with `expect`, `root` must still be that folder: otherwise rejects with
/// `ALREADY_EXISTS` (a file or link at the name, left as it is), `PATH_NOT_ALLOWED` or the I/O
/// error.
#[napi(catch_unwind)]
pub fn create_beneath(
    root: String,
    path: String,
    bytes: Buffer,
    expect: Option<RootIdentity>,
) -> Result<AsyncTask<CreateBeneathTask>> {
    Ok(AsyncTask::new(CreateBeneathTask {
        root: root.into(),
        path: path.into(),
        bytes: bytes.to_vec(),
        expect: folder_id(expect)?,
    }))
}

pub struct MkdirBeneathTask {
    root: PathBuf,
    path: PathBuf,
    expect: Option<FolderId>,
}

impl Task for MkdirBeneathTask {
    type Output = ();
    type JsValue = ();

    fn compute(&mut self) -> Result<()> {
        let (root, path, expect) = (&self.root, &self.path, self.expect);
        guarded(
            || fin_probe::create::mkdir_beneath(root, path, expect).map_err(reject),
            || {},
        )
    }

    fn resolve(&mut self, _env: Env, _output: ()) -> Result<()> {
        Ok(())
    }
}

/// Makes the folder `path` (inside the canonical `root`) and those on the way, each relative to
/// its parent's open handle, never through a link; with `expect`, `root` must still be that
/// folder: otherwise rejects with `PATH_NOT_ALLOWED` or the I/O error.
#[napi(catch_unwind)]
pub fn mkdir_beneath(
    root: String,
    path: String,
    expect: Option<RootIdentity>,
) -> Result<AsyncTask<MkdirBeneathTask>> {
    Ok(AsyncTask::new(MkdirBeneathTask {
        root: root.into(),
        path: path.into(),
        expect: folder_id(expect)?,
    }))
}
