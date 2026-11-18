//! The packets a session keeps to resume after a hang (6B-2 Decision 9): every packet since
//! the last sync sample, up to [`MAX_PACKETS`] and [`MAX_BYTES`]; past either cap nothing is
//! kept until the next sync sample, and a hang answers `Restart` from that sample's pts. With
//! them, the pts of the frames handed out since that sample, which a replay must not hand out
//! again.

use std::collections::{HashSet, VecDeque};
use std::sync::Arc;

/// The most packets kept.
pub const MAX_PACKETS: usize = 600;
/// The most bytes kept.
pub const MAX_BYTES: usize = 64 << 20;

/// A kept packet and its pts.
pub(super) type Packet = (Arc<[u8]>, i64);

#[derive(Debug, Default)]
pub(super) struct Replay {
    packets: VecDeque<Packet>,
    bytes: usize,
    /// The pts of the sync sample the packets start at (`None` before the first packet).
    key: Option<i64>,
    /// A cap was passed since `key`: the packets are gone.
    overflow: bool,
    /// Frames handed out since `key`.
    handed: HashSet<i64>,
}

impl Replay {
    /// Keeps `data`: `sync` starts a new run (so does the first packet after a reset, which a
    /// caller always starts at a sync sample; `None` when the caller did not say).
    pub fn push(&mut self, data: Arc<[u8]>, pts: i64, sync: Option<bool>) {
        if sync == Some(true) || self.key.is_none() {
            self.reset();
            self.key = Some(pts);
        }
        if self.overflow {
            return;
        }
        self.bytes += data.len();
        self.packets.push_back((data, pts));
        if self.packets.len() > MAX_PACKETS || self.bytes > MAX_BYTES {
            self.packets.clear();
            self.bytes = 0;
            self.overflow = true;
        }
    }

    /// Forgets everything (a flush, a restart).
    pub fn reset(&mut self) {
        *self = Replay::default();
    }

    /// The packets to replay, or `Err(pts)` of the sync sample to restart from.
    pub fn packets(&self) -> Result<Vec<Packet>, i64> {
        match (self.overflow, self.key) {
            (true, Some(key)) => Err(key),
            _ => Ok(self.packets.iter().cloned().collect()),
        }
    }

    pub fn hand(&mut self, pts: i64) {
        self.handed.insert(pts);
    }

    pub fn handed(&self, pts: i64) -> bool {
        self.handed.contains(&pts)
    }
}
