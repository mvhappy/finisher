//! What a hostile file may make `fin-container` do (spec §6.1): every box size is checked
//! against the bytes left and `max_box_bytes`, and every declared count against its box's
//! size, before anything is allocated or handed to `mp4-atom`.
//!
//! WebM/Matroska reads the same limits: an EBML element is a box (its size checked against
//! the bytes its parent has left, nesting against `max_depth`, a body read whole only within
//! `max_box_bytes`), every element outside clusters counts against `max_boxes`, and the blocks
//! inside clusters count as samples instead: `max_samples` frames per track (laced audio
//! frames each), and `maxPresentedFrames` as MP4. Unknown sizes are accepted only for
//! `Segment` and `Cluster`.

/// Container limits; exceeding one is `MEDIA_LIMIT`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Boxes visited in the whole file.
    pub max_boxes: u32,
    /// Samples in one track (all fragments together).
    pub max_samples: u32,
    /// The largest box read into memory (`mdat` is never read whole).
    pub max_box_bytes: u64,
    /// Box nesting depth.
    pub max_depth: u8,
}

/// The default [`Limits::max_samples`] (16 Mi, #224): every worker's that reads a media file's
/// tables (the cold `media.probe` and `media.exportCheck`, the library scan, every decoder), so
/// a file one of them reads, the others read too. A process that must stay small (`finisherd`)
/// passes a lower limit of its own.
pub const DEFAULT_MAX_SAMPLES: u32 = 1 << 24;

impl Default for Limits {
    /// 1 M boxes, 16 Mi samples, 64 MiB, depth 16.
    fn default() -> Self {
        Limits {
            max_boxes: 1 << 20,
            max_samples: DEFAULT_MAX_SAMPLES,
            max_box_bytes: 64 << 20,
            max_depth: 16,
        }
    }
}

/// The most samples any one track's list grew to in this process, each counted after its
/// `max_samples` check and before the list is extended (MEDIAIO-2 part 2: tests prove a parse
/// never expands past its limit; [`samples_peak`]).
static SAMPLES_PEAK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A track's sample list is about to hold `n` samples.
pub(crate) fn note_samples(n: u64) {
    SAMPLES_PEAK.fetch_max(n, std::sync::atomic::Ordering::Relaxed);
}

/// The most samples one track's list held in this process (MP4 tables and fragments, WebM
/// blocks). For tests.
#[doc(hidden)]
pub fn samples_peak() -> u64 {
    SAMPLES_PEAK.load(std::sync::atomic::Ordering::Relaxed)
}
