//! `readBeneath(root, path, maxBytes)` (arch D52, #324): a small file's bytes, read beneath a
//! canonical root without following a symlink and without blocking on a FIFO
//! (`fin_probe::read::read_beneath`), on the libuv pool. The built-in agent loop reads the
//! frames it shows a model through it.

use std::path::PathBuf;

use napi::bindgen_prelude::{AsyncTask, Buffer};
use napi::{Env, Result, Task};
use napi_derive::napi;

use super::{guarded, reject};

pub struct ReadBeneathTask {
    root: PathBuf,
    path: PathBuf,
    max: u64,
}

impl Task for ReadBeneathTask {
    type Output = Vec<u8>;
    type JsValue = Buffer;

    fn compute(&mut self) -> Result<Vec<u8>> {
        let (root, path, max) = (&self.root, &self.path, self.max);
        guarded(
            || fin_probe::read::read_beneath(root, path, max).map_err(reject),
            || {},
        )
    }

    fn resolve(&mut self, _env: Env, output: Vec<u8>) -> Result<Buffer> {
        Ok(Buffer::from(output))
    }
}

/// The bytes of `path` (a regular file inside the canonical `root`, reached without a symlink),
/// at most `max_bytes`: otherwise rejects with `PATH_NOT_ALLOWED`, `ASSET_UNREADABLE` or
/// `FILE_TOO_LARGE`.
#[napi(catch_unwind)]
pub fn read_beneath(root: String, path: String, max_bytes: u32) -> AsyncTask<ReadBeneathTask> {
    AsyncTask::new(ReadBeneathTask {
        root: root.into(),
        path: path.into(),
        max: u64::from(max_bytes),
    })
}
