//! The range ops of the 4C generator (schema 11, #724), kept apart for the file size limit:
//! `track.closeRange` and its internal inverse `track.openRange`.

use fin_core::{Op, TrackCloseRange, TrackOpenRange};

use super::{TRACKS, World, frames};

impl World {
    /// From item `k`'s start on track `t` plus `off` frames (or the track's end), `len` frames:
    /// a close of that range, or (`open`) an open of that much empty time there.
    pub(super) fn range_op(
        &self,
        t: usize,
        k: Option<usize>,
        off: i64,
        len: i64,
        open: bool,
    ) -> Option<Op> {
        let base = match k.and_then(|k| self.item(t, k)) {
            Some(c) => c.start,
            None => self.end_of(t)?,
        };
        let from = (base + frames(off)).ok()?;
        let track = TRACKS[t % 4].to_string();
        Some(if open {
            TrackOpenRange {
                track,
                at: from,
                duration: frames(len),
            }
            .into()
        } else {
            TrackCloseRange {
                track,
                from,
                to: (from + frames(len)).ok()?,
            }
            .into()
        })
    }
}
