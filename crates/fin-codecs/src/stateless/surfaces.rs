//! The surface pool (6B-2 Decision 8): one allocation per format and size, reference counts
//! held by the machine's slots, the picture being decoded and the output queue.

use fin_core::CoreError;
use serde_json::json;

use super::{StatelessBackend, SurfaceFormat, SurfaceId};

/// Reference slots of VP9 and AV1.
pub const REF_SLOTS: usize = 8;
/// Frames shown and not yet downloaded that the queue holds (`send` downloads past it).
pub const OUTPUT_DEPTH: usize = 4;
/// The most surfaces at or below 4096 × 2304, and above it.
pub const MAX_SURFACES: usize = 24;
pub const MAX_SURFACES_LARGE: usize = 16;
/// The picture being decoded, and the previous decoded picture VP9 holds until the next one
/// begins (`use_prev_frame_mvs`). With at most 8 slots, the previous picture and a full output
/// queue held, a target is always free: `send` downloads past [`OUTPUT_DEPTH`] before the next
/// picture takes one.
const SPARE: usize = 2;
const LARGE_PIXELS: u64 = 4096 * 2304;

#[derive(Debug, Default)]
pub(super) struct SurfacePool {
    ids: Vec<SurfaceId>,
    refs: Vec<u32>,
    format: Option<SurfaceFormat>,
    size: (u32, u32),
}

/// `MEDIA_LIMIT {limit: surfaces}`.
fn too_many(count: usize, max: usize, size: (u32, u32)) -> CoreError {
    CoreError::new("MEDIA_LIMIT", "the stream needs more decoder surfaces than allowed").with_details(
        json!({ "limit": "surfaces", "count": count, "max": max, "width": size.0, "height": size.1 }),
    )
}

impl SurfacePool {
    /// The allocation serves `format` at `size` with `extra` surfaces (Decision 8, revision 5):
    /// the same format, a size no larger in either dimension (a smaller frame decodes into the
    /// surfaces it has, its references kept), and enough surfaces.
    pub fn matches(&self, format: SurfaceFormat, size: (u32, u32), extra: usize) -> bool {
        self.format == Some(format)
            && size.0 <= self.size.0
            && size.1 <= self.size.1
            && self.ids.len() >= count(extra)
    }

    /// Replaces the allocation (every surface must be free).
    pub fn alloc(
        &mut self,
        backend: &mut dyn StatelessBackend,
        format: SurfaceFormat,
        size: (u32, u32),
        extra: usize,
    ) -> Result<(), CoreError> {
        let n = count(extra);
        let max = if u64::from(size.0) * u64::from(size.1) > LARGE_PIXELS {
            MAX_SURFACES_LARGE
        } else {
            MAX_SURFACES
        };
        if n > max {
            return Err(too_many(n, max, size));
        }
        debug_assert_eq!(self.in_use(), 0);
        self.ids.clear();
        self.refs.clear();
        self.format = None;
        let ids = backend.alloc_surfaces(format, size, n)?;
        if ids.len() != n {
            return Err(CoreError::new(
                "DECODE_FAILED",
                "the decoder gave another number of surfaces",
            )
            .with_details(json!({ "asked": n, "got": ids.len() })));
        }
        self.refs = vec![0; n];
        self.ids = ids;
        self.format = Some(format);
        self.size = size;
        Ok(())
    }

    pub fn format(&self) -> Option<SurfaceFormat> {
        self.format
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }

    fn at(&self, s: SurfaceId) -> Option<usize> {
        self.ids.iter().position(|&i| i == s)
    }

    /// A free surface, held once; `None` when every one is held.
    pub fn acquire(&mut self) -> Option<SurfaceId> {
        let k = self.refs.iter().position(|&r| r == 0)?;
        self.refs[k] = 1;
        Some(self.ids[k])
    }

    pub fn retain(&mut self, s: SurfaceId) {
        if let Some(k) = self.at(s) {
            self.refs[k] += 1;
        }
    }

    pub fn release(&mut self, s: SurfaceId) {
        if let Some(k) = self.at(s) {
            self.refs[k] = self.refs[k].saturating_sub(1);
        }
    }

    /// Surfaces held by anything.
    pub fn in_use(&self) -> usize {
        self.refs.iter().filter(|&&r| r > 0).count()
    }

    /// Drops every hold but the output queue's (`held`, one entry per queued frame): a
    /// poisoned machine's slots, or a flush's.
    pub fn reset(&mut self, held: impl Iterator<Item = SurfaceId>) {
        self.refs.iter_mut().for_each(|r| *r = 0);
        for s in held {
            self.retain(s);
        }
    }
}

/// Surfaces for `extra` beyond the slots, the output queue and the spare ones.
fn count(extra: usize) -> usize {
    REF_SLOTS + OUTPUT_DEPTH + SPARE + extra
}
