//! `createBeneath(root, path, bytes)` (the write twin of `readBeneath`, arch D52, #324): a new
//! small file created beneath a canonical root, its folder reached without a symlink and the
//! name created exclusively (`fin_probe::create::create_beneath`), on the libuv pool. `finisherd`
//! writes a session's notes through it (plan 7G Task 7), and makes their folder with
//! `mkdirBeneath` (`fin_probe::create::mkdir_beneath`, #396).

use std::path::PathBuf;

use napi::bindgen_prelude::{AsyncTask, Buffer};
use napi::{Env, Result, Task};
use napi_derive::napi;

use super::{guarded, reject};

pub struct CreateBeneathTask {
    root: PathBuf,
    path: PathBuf,
    bytes: Vec<u8>,
}

impl Task for CreateBeneathTask {
    type Output = ();
    type JsValue = ();

    fn compute(&mut self) -> Result<()> {
        let (root, path, bytes) = (&self.root, &self.path, &self.bytes);
        guarded(
            || fin_probe::create::create_beneath(root, path, bytes).map_err(reject),
            || {},
        )
    }

    fn resolve(&mut self, _env: Env, _output: ()) -> Result<()> {
        Ok(())
    }
}

/// Creates `path` (inside the canonical `root`, its folder reached without a symlink) holding
/// `bytes`: otherwise rejects with `ALREADY_EXISTS` (a file or link at the name, left as it is),
/// `PATH_NOT_ALLOWED` or the I/O error.
#[napi(catch_unwind)]
pub fn create_beneath(root: String, path: String, bytes: Buffer) -> AsyncTask<CreateBeneathTask> {
    AsyncTask::new(CreateBeneathTask {
        root: root.into(),
        path: path.into(),
        bytes: bytes.to_vec(),
    })
}

pub struct MkdirBeneathTask {
    root: PathBuf,
    path: PathBuf,
}

impl Task for MkdirBeneathTask {
    type Output = ();
    type JsValue = ();

    fn compute(&mut self) -> Result<()> {
        let (root, path) = (&self.root, &self.path);
        guarded(
            || fin_probe::create::mkdir_beneath(root, path).map_err(reject),
            || {},
        )
    }

    fn resolve(&mut self, _env: Env, _output: ()) -> Result<()> {
        Ok(())
    }
}

/// Makes the folder `path` (inside the canonical `root`) and those on the way, each relative to
/// its parent's open handle, never through a link: otherwise rejects with `PATH_NOT_ALLOWED` or
/// the I/O error.
#[napi(catch_unwind)]
pub fn mkdir_beneath(root: String, path: String) -> AsyncTask<MkdirBeneathTask> {
    AsyncTask::new(MkdirBeneathTask {
        root: root.into(),
        path: path.into(),
    })
}
