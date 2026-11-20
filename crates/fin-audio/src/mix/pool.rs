//! The stretch buffer pool (6F Task 7 review S1): a prepared mixer reserves one set of stretch
//! buffers per stretched item that can sound at once, not per stretched item still to come.
//!
//! [`crate::Mixer::prepare`] fills the pool with as many sets as the most stretched items of a
//! layout one block can reach (the read cursors' rule, over every source), each sized for the
//! largest of them. A stretched item borrows a set when it first renders or primes and gives
//! it back when it ends, so a plan of hundreds of stretched clips reserves a handful of sets.
//! An item that finds the pool empty (an unprepared mixer: the export) grows its own buffers,
//! as before; a set given back past the pool's reserved length is dropped, so giving back
//! never allocates.

use crate::Stereo;
use crate::channels::Canonical;
use crate::mix::SourceLayout;

/// The frames one stretched item's buffers must hold: its source reads (`feed`), one WSOLA
/// call's input (`chunk`), its unplayed output (`pending`) and each of WSOLA's three history
/// buffers (`history`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Sizes {
    pub feed: usize,
    pub chunk: usize,
    pub pending: usize,
    pub history: usize,
}

impl Sizes {
    /// The larger of each.
    pub fn max(self, o: Sizes) -> Sizes {
        Sizes {
            feed: self.feed.max(o.feed),
            chunk: self.chunk.max(o.chunk),
            pending: self.pending.max(o.pending),
            history: self.history.max(o.history),
        }
    }
}

/// One stretched item's buffers, as the pool lends them.
pub(crate) struct StretchBufs {
    pub feed: Canonical,
    pub feed_st: Stereo,
    pub pending: Stereo,
    pub history: [Vec<f32>; 3],
}

impl StretchBufs {
    /// No buffers (nothing allocated).
    pub fn empty(layout: SourceLayout) -> StretchBufs {
        StretchBufs {
            feed: match layout {
                SourceLayout::Mono => Canonical::Mono(Vec::new()),
                SourceLayout::Stereo => Canonical::Stereo(Stereo::default()),
            },
            feed_st: Stereo::default(),
            pending: Stereo::default(),
            history: [Vec::new(), Vec::new(), Vec::new()],
        }
    }

    /// Empty buffers with room for `s`.
    fn reserved(layout: SourceLayout, s: Sizes) -> StretchBufs {
        let st = |n: usize| Stereo {
            l: Vec::with_capacity(n),
            r: Vec::with_capacity(n),
        };
        StretchBufs {
            feed: match layout {
                SourceLayout::Mono => Canonical::Mono(Vec::with_capacity(s.feed)),
                SourceLayout::Stereo => Canonical::Stereo(st(s.feed)),
            },
            feed_st: st(s.chunk),
            pending: st(s.pending),
            history: std::array::from_fn(|_| Vec::with_capacity(s.history)),
        }
    }

    /// Forgets the contents, keeping the room.
    fn clear(&mut self) {
        match &mut self.feed {
            Canonical::Mono(m) => m.clear(),
            Canonical::Stereo(s) => s.clear(),
        }
        self.feed_st.clear();
        self.pending.clear();
        for h in &mut self.history {
            h.clear();
        }
    }
}

/// The sets not lent out, by layout.
#[derive(Default)]
pub(crate) struct Pool {
    mono: Vec<StretchBufs>,
    stereo: Vec<StretchBufs>,
}

impl Pool {
    /// `counts[layout]` sets of `sizes[layout]` each (index 0 mono, 1 stereo).
    pub fn new(counts: [usize; 2], sizes: [Sizes; 2]) -> Pool {
        let fill = |layout, i: usize| {
            let mut v = Vec::with_capacity(counts[i]);
            v.extend((0..counts[i]).map(|_| StretchBufs::reserved(layout, sizes[i])));
            v
        };
        Pool {
            mono: fill(SourceLayout::Mono, 0),
            stereo: fill(SourceLayout::Stereo, 1),
        }
    }

    fn side(&mut self, layout: SourceLayout) -> &mut Vec<StretchBufs> {
        match layout {
            SourceLayout::Mono => &mut self.mono,
            SourceLayout::Stereo => &mut self.stereo,
        }
    }

    /// A set for an item of `layout`, if one is left.
    pub fn take(&mut self, layout: SourceLayout) -> Option<StretchBufs> {
        self.side(layout).pop()
    }

    /// Takes `b` back (emptied) when the pool has room reserved for it; drops it otherwise.
    pub fn give(&mut self, layout: SourceLayout, mut b: StretchBufs) {
        let side = self.side(layout);
        if side.len() < side.capacity() {
            b.clear();
            side.push(b);
        }
    }
}

/// The pool's index of a layout.
pub(crate) fn side_index(layout: SourceLayout) -> usize {
    match layout {
        SourceLayout::Mono => 0,
        SourceLayout::Stereo => 1,
    }
}
