//! What a Media Foundation decoder keeps for a replay after a lost device, and what it reads
//! from the track's sample table (plan 6B-1 Task 6): the runs from a keyframe whose pictures may
//! still be needed, the sync samples by composition time and the reorder depth.

use std::collections::{BTreeSet, HashSet, VecDeque};

use fin_container::VideoTrack;

/// Packets kept for a replay after a lost device; beyond either bound there is none.
const REPLAY_PACKETS: usize = 600;
const REPLAY_BYTES: usize = 256 << 20;

/// The deepest reorder queue (H.264 and HEVC hold at most 16 pictures).
pub(super) const MAX_DEPTH: usize = 16;

/// The runs a replay may need: each from a keyframe, oldest first. A run is kept while any of
/// its pictures is still inside the MFT (a B-frame or a delayed frame of the GOP before a new
/// keyframe), so a lost device can make every outstanding picture again.
#[derive(Default)]
pub(super) struct History {
    pub(super) runs: VecDeque<Vec<(Vec<u8>, i64, bool)>>,
    bytes: usize,
    /// The first run kept starts at a keyframe and nothing was dropped since.
    pub(super) whole: bool,
}

impl History {
    /// Adds a packet; a keyframe starts a run, and runs before it with nothing outstanding
    /// (`pending`) are dropped (their pts leave `given` too). Past the bounds the history is
    /// dropped (no replay until the next keyframe); what was outstanding stays so.
    pub(super) fn push(
        &mut self,
        data: &[u8],
        pts: i64,
        key: bool,
        pending: &BTreeSet<i64>,
        given: &mut HashSet<i64>,
    ) {
        if key {
            if !self.whole {
                *self = History::default();
            }
            while self
                .runs
                .front()
                .is_some_and(|r| !r.iter().any(|p| pending.contains(&p.1)))
            {
                let run = self.runs.pop_front().expect("checked");
                self.bytes -= run.iter().map(|p| p.0.len()).sum::<usize>();
                for p in &run {
                    given.remove(&p.1);
                }
            }
            self.runs.push_back(Vec::new());
            self.whole = true;
        }
        if !self.whole {
            return;
        }
        self.bytes += data.len();
        self.runs
            .back_mut()
            .expect("a run")
            .push((data.to_vec(), pts, key));
        let packets: usize = self.runs.iter().map(Vec::len).sum();
        if packets > REPLAY_PACKETS || self.bytes > REPLAY_BYTES {
            // Pictures still inside the MFT stay outstanding: a replay that cannot make them
            // again is refused (`covers`) until they come out.
            *self = History::default();
            given.clear();
        }
    }

    /// Whether a replay makes every outstanding picture again.
    pub(super) fn covers(&self, pending: &BTreeSet<i64>) -> bool {
        self.whole && pending.iter().all(|t| self.packets().any(|p| p.1 == *t))
    }

    pub(super) fn packets(&self) -> impl Iterator<Item = &(Vec<u8>, i64, bool)> {
        self.runs.iter().flatten()
    }
}

/// The track's sync samples by composition time.
pub(super) struct SyncTable(Vec<(i64, bool)>);

impl SyncTable {
    pub(super) fn key(&self, pts: i64) -> Option<bool> {
        let i = self.0.binary_search_by_key(&pts, |e| e.0).ok()?;
        Some(self.0[i].1)
    }
}

/// The reorder depth and the sync table, from one pass in presentation order.
pub(super) fn samples(t: &VideoTrack) -> (usize, SyncTable) {
    let mut order: Vec<(i64, u32, bool)> = (0..t.sample_count())
        .filter_map(|d| t.sample(d).map(|s| (s.cts, d as u32, s.keyframe)))
        .collect();
    order.sort_unstable();
    let (mut furthest, mut depth) = (0usize, 0usize);
    for (p, &(_, d, _)) in order.iter().enumerate() {
        furthest = furthest.max(d as usize);
        depth = depth.max(furthest.saturating_sub(p));
    }
    let sync = SyncTable(order.into_iter().map(|(c, _, k)| (c, k)).collect());
    (depth.min(MAX_DEPTH), sync)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_keeps_runs_with_pictures_outstanding() {
        let (mut pending, mut given) = (BTreeSet::new(), HashSet::new());
        let mut h = History::default();
        let push = |h: &mut History, p: &mut BTreeSet<i64>, g: &mut HashSet<i64>, pts, key| {
            h.push(b"x", pts, key, p, g);
            p.insert(pts);
        };
        push(&mut h, &mut pending, &mut given, 0, false);
        assert!(
            !h.whole && h.packets().count() == 0,
            "no keyframe yet: nothing to replay"
        );
        pending.clear();
        push(&mut h, &mut pending, &mut given, 1, true);
        push(&mut h, &mut pending, &mut given, 3, false);
        // Frame 3 is still inside the MFT when the next keyframe comes: the run before is kept.
        pending.remove(&1);
        given.insert(1);
        push(&mut h, &mut pending, &mut given, 4, true);
        assert_eq!(h.packets().map(|p| p.1).collect::<Vec<_>>(), [1, 3, 4]);
        assert!(h.covers(&pending) && given.contains(&1));
        // Once everything before it is out, the next keyframe drops the old run (and its given).
        pending.retain(|&t| t >= 4);
        push(&mut h, &mut pending, &mut given, 5, true);
        assert_eq!(h.packets().map(|p| p.1).collect::<Vec<_>>(), [4, 5]);
        assert!(!given.contains(&1));
        // A picture the history does not hold cannot be made again.
        pending.insert(-7);
        assert!(!h.covers(&pending));
        // Past the bounds there is no replay; an older picture still inside the MFT stays
        // outstanding, so a later run does not cover a loss until it comes out.
        pending.clear();
        pending.insert(5);
        for i in 0..REPLAY_PACKETS as i64 {
            push(&mut h, &mut pending, &mut given, 10 + i, false);
        }
        assert!(!h.whole && h.packets().count() == 0);
        pending.retain(|&t| t == 5);
        push(&mut h, &mut pending, &mut given, 5_000, true);
        assert!(
            !h.covers(&pending),
            "picture 5 is outstanding and not in the history"
        );
        pending.remove(&5);
        assert!(h.covers(&pending));
    }

    #[test]
    fn the_sample_tables_sync_flag_wins() {
        let t = SyncTable(vec![(0, true), (512, false), (1024, true)]);
        assert_eq!(t.key(0), Some(true));
        assert_eq!(t.key(512), Some(false));
        assert_eq!(t.key(7), None);
    }
}
