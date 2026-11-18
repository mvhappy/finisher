//! The output queue: frames shown, in presentation order, as surfaces until their download
//! (`pending`), then as CPU frames (`ready`) when the queue had to free surfaces early.

use std::collections::VecDeque;
use std::time::Duration;

use fin_core::CoreError;

use super::surfaces::SurfacePool;
use super::{StatelessBackend, SurfaceId};
use crate::frame::DecodedFrame;

#[derive(Debug, Default)]
pub(super) struct OutputQueue {
    /// Downloaded frames, older than every `pending` one.
    ready: VecDeque<DecodedFrame>,
    /// Shown surfaces (each held once in the pool) and their pts.
    pending: VecDeque<(SurfaceId, i64)>,
}

impl OutputQueue {
    pub fn push(&mut self, pool: &mut SurfacePool, s: SurfaceId, pts: i64) {
        pool.retain(s);
        self.pending.push_back((s, pts));
    }

    pub fn pending(&self) -> usize {
        self.pending.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ready.is_empty() && self.pending.is_empty()
    }

    pub fn held(&self) -> impl Iterator<Item = SurfaceId> + '_ {
        self.pending.iter().map(|&(s, _)| s)
    }

    /// Downloads the oldest pending surface into `ready` (frees its hold).
    pub fn download_one(
        &mut self,
        backend: &mut dyn StatelessBackend,
        pool: &mut SurfacePool,
        deadline: Duration,
    ) -> Result<bool, CoreError> {
        let Some(&(s, pts)) = self.pending.front() else {
            return Ok(false);
        };
        let r = backend.download(s, deadline);
        self.pending.pop_front();
        pool.release(s);
        let mut f = r?;
        f.pts = pts;
        self.ready.push_back(f);
        Ok(true)
    }

    /// The oldest frame, downloading it when it is still a surface.
    pub fn next(
        &mut self,
        backend: &mut dyn StatelessBackend,
        pool: &mut SurfacePool,
        deadline: Duration,
    ) -> Result<Option<DecodedFrame>, CoreError> {
        if self.ready.is_empty() {
            self.download_one(backend, pool, deadline)?;
        }
        Ok(self.ready.pop_front())
    }

    /// Drops every frame (a flush); the caller resets the pool.
    pub fn clear(&mut self) {
        self.ready.clear();
        self.pending.clear();
    }
}
