//! The analysis frame feed's pure parts (plan 6B-2 Task 15, Decisions 13 and 16; sub-project 6
//! spec §3.3 `media.frames`, §7.2 `frames` recipe): the feed's size ([`feed_size`]), which
//! original frames it holds ([`sample_count`], [`sample_frames`]), how they are laid out in
//! chunks ([`ChunkLayout`]) and the frame index ([`index_bin`]). The wire types are
//! [`crate::jobs::frames`].
//!
//! **An entry of the `frames` recipe v1** holds:
//! - `frames-<k>.bin` ([`chunk_name`]): whole frames back to back, tight rows (`rgb8`: R G B per
//!   pixel; `gray8`: one byte), at most [`CHUNK_BYTES`] a chunk and at least one frame; every
//!   chunk but the last holds [`ChunkLayout::per_chunk`] frames;
//! - `index.bin` ([`index_bin`], magic `FINFRIX\0`): per frame its original index, its pts in
//!   seconds, its chunk and its byte offset there;
//! - `feed.json` ([`crate::jobs::FeedMeta`]): the size, format, colour, rotation, tone mapping,
//!   decoder and GPU of the feed (**deviation from Decision 16**, which put these in
//!   `meta.json`: `EntryMeta` is the cache's shared, closed record, so the feed's own facts sit
//!   in a payload file it lists and hashes);
//! - `meta.json`: the cache's [`crate::cache::EntryMeta`] with the source's `MediaInfo`.
//!
//! **Limits:** `maxSide` [`MIN_FEED_SIDE`]…[`MAX_FEED_SIDE`], at most [`MAX_FEED_FRAMES`] frames
//! and [`MAX_FEED_BYTES`] of frames an entry (`MEDIA_LIMIT {limit: frameFeedFrames |
//! frameFeedBytes}`); a source with a display side under 16 makes no feed
//! (`MEDIA_LIMIT {limit: frameFeedSize}`).

pub mod gpu;
pub mod index_bin;
mod sample;
mod size;

pub use sample::{FeedSample, out_of_range, sample_count, sample_frames};
pub use size::feed_size;

use fin_core::CoreError;
use serde_json::json;

use crate::info::Size;
use crate::jobs::FeedFormat;

/// The feed's own version, in the key params (`feedVersion`): bumped with any change to the
/// pixels a feed holds that `RENDER_VERSION` does not cover.
pub const FEED_VERSION: u32 = 1;
/// The longest side a request may ask for, and the default.
pub const MIN_FEED_SIDE: u16 = 16;
pub const MAX_FEED_SIDE: u16 = 1024;
pub const DEFAULT_FEED_SIDE: u16 = 256;
/// The most times one request may list.
pub const MAX_FEED_TIMES: usize = 4096;
/// The highest sampling rate, frames per second.
pub const MAX_FEED_FPS: i64 = 60;
/// The most frames one entry holds.
pub const MAX_FEED_FRAMES: u32 = 200_000;
/// The most bytes of frames one entry holds (4 GiB).
pub const MAX_FEED_BYTES: u64 = 4 << 30;
/// The largest chunk (16 MiB), unless one frame is larger (never at [`MAX_FEED_SIDE`]).
pub const CHUNK_BYTES: u64 = 16 << 20;
/// The frame index's file in the entry.
pub const INDEX_FILE: &str = "index.bin";
/// The feed's facts in the entry ([`crate::jobs::FeedMeta`]).
pub const FEED_FILE: &str = "feed.json";

/// The `MEDIA_LIMIT` reasons a feed is refused with (`details.limit`): too many bytes, too many
/// frames, a source too small (a display side under [`MIN_FEED_SIDE`], review S3).
pub const FEED_LIMITS: [&str; 3] = ["frameFeedBytes", "frameFeedFrames", "frameFeedSize"];

/// `frames-<k>.bin`, the name of chunk `k`.
pub fn chunk_name(k: u16) -> String {
    format!("frames-{k}.bin")
}

/// `MEDIA_LIMIT {limit, value, max}`.
pub(crate) fn limit(what: &str, message: String, value: u64, max: u64) -> CoreError {
    CoreError::new("MEDIA_LIMIT", message)
        .with_details(json!({ "limit": what, "value": value, "max": max }))
        .with_fix(
            "ask for fewer frames (a longer stride, a lower rate, a range) or a smaller maxSide",
        )
}

/// Where a feed's frames go: `per_chunk` frames of `frame_bytes` each per chunk, in `chunks`
/// chunks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkLayout {
    pub frame_bytes: u64,
    pub per_chunk: u32,
    pub frames: u32,
    pub chunks: u16,
}

impl ChunkLayout {
    /// The layout of `frames` frames of `size` in `format`; `MEDIA_LIMIT {limit:
    /// frameFeedFrames | frameFeedBytes}` past the entry's limits.
    pub fn of(size: Size, format: FeedFormat, frames: u32) -> Result<ChunkLayout, CoreError> {
        if frames > MAX_FEED_FRAMES {
            return Err(limit(
                "frameFeedFrames",
                format!("a frame feed holds at most {MAX_FEED_FRAMES} frames, not {frames}"),
                frames as u64,
                MAX_FEED_FRAMES as u64,
            ));
        }
        let frame_bytes = size.width as u64 * size.height as u64 * format.bytes_per_pixel() as u64;
        let total = frame_bytes * frames as u64;
        if total > MAX_FEED_BYTES {
            return Err(limit(
                "frameFeedBytes",
                format!("a frame feed holds at most {MAX_FEED_BYTES} bytes, not {total}"),
                total,
                MAX_FEED_BYTES,
            ));
        }
        let per_chunk = (CHUNK_BYTES / frame_bytes.max(1)).max(1) as u32;
        // ≤ 4 GiB / (16 MiB − one frame) chunks: a few hundred at most.
        let chunks = frames.div_ceil(per_chunk) as u16;
        Ok(ChunkLayout {
            frame_bytes,
            per_chunk,
            frames,
            chunks,
        })
    }

    /// Frame `i`'s chunk and byte offset in it.
    pub fn place(&self, i: u32) -> (u16, u32) {
        let chunk = (i / self.per_chunk) as u16;
        let offset = (i % self.per_chunk) as u64 * self.frame_bytes;
        (chunk, offset as u32)
    }

    /// The frames chunk `k` holds.
    pub fn chunk_frames(&self, k: u16) -> u32 {
        let start = k as u32 * self.per_chunk;
        self.frames.saturating_sub(start).min(self.per_chunk)
    }

    /// The frame indices chunk `k` holds.
    pub fn chunk_range(&self, k: u16) -> std::ops::Range<u32> {
        let start = (k as u32 * self.per_chunk).min(self.frames);
        start..start + self.chunk_frames(k)
    }
}
