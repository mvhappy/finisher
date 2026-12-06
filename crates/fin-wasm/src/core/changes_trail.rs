//! What the pending queue leaves for [`crate::core::changes`] when it draws another state: the
//! state it drew before, moved out and never copied, and the shifts that may explain the moves.
//!
//! - **The state before.** Every assignment of the queue's state goes through [`Pending::draw`],
//!   which keeps the state it replaces until the session compares ([`Session::redrawn`],
//!   [`Session::recorded`]). The first one replaced since the last comparison is kept: it is the
//!   state the tracker saw last, whatever was drawn in between.
//! - **The shifts drawn.** The queue is drawn as one transaction, so its diff's shifts are kept
//!   with the tx whose op recorded each. A tx just proposed offers its own; one that is
//!   withdrawn, refused or dropped offers its own undone (each inverted, the last first): what
//!   moved for it moves back.
//! - **Offered only.** The comparison uses the offered shifts when they explain the moves and
//!   names the items otherwise ([`crate::core::changes_compare`]), so a shift that is stale or
//!   of another frame costs nothing but the reads it would have saved.

use fin_core::{Project, Shift};

use crate::core::changes::TrackShift;
use crate::core::pending::Pending;
use crate::core::session::Session;

/// What the queue's redraws since the last comparison leave for it.
#[derive(Debug, Default)]
pub(super) struct Trail {
    /// The state drawn before the first redraw since (`Some(None)`: nothing, the committed
    /// state); `None` when nothing was redrawn.
    was: Option<Option<Project>>,
    /// The shifts of the diff that made what is drawn, each with its tx's ordinal.
    drawn: Vec<(u64, TrackShift)>,
    /// The shifts that may explain the changes since.
    offered: Vec<TrackShift>,
}

impl Pending {
    /// The queue draws `state` from now on (`None`: nothing, the committed state is shown),
    /// made by a diff with `shifts`: the diff of the entries' concat, `op` counting its ops.
    pub(super) fn draw(&mut self, state: Option<Project>, shifts: &[Shift]) {
        let was = std::mem::replace(&mut self.speculative, state);
        self.trail.was.get_or_insert(was);
        let mut end = 0;
        let ends: Vec<(usize, u64)> = self
            .entries
            .iter()
            .map(|e| {
                end += e.form.len();
                (end, e.ord)
            })
            .collect();
        let tx = |op: u32| ends.iter().find(|(end, _)| (op as usize) < *end);
        self.trail.drawn = shifts
            .iter()
            .filter_map(|s| {
                let shift = TrackShift {
                    track: s.track.clone(),
                    from: s.from,
                    by: s.by,
                };
                Some((tx(s.op)?.1, shift))
            })
            .collect();
    }

    /// Offers the comparison the shifts the entry of ordinal `ord` is drawn with: as they are
    /// (it was just proposed), or `undone` (it is being removed). Entries removed together
    /// offer theirs the latest first, as their moves are undone.
    pub(super) fn offer(&mut self, ord: u64, undone: bool) {
        let Trail { drawn, offered, .. } = &mut self.trail;
        let own = drawn.iter().filter(|(of, _)| *of == ord).map(|(_, s)| s);
        if !undone {
            offered.extend(own.cloned());
            return;
        }
        // Items at or after `from` moved by `by`: they are at or after `from + by` now.
        offered.extend(own.rev().filter_map(|s| {
            Some(TrackShift {
                track: s.track.clone(),
                from: s.from.checked_add(s.by).ok()?,
                by: s.by.checked_neg().ok()?,
            })
        }));
    }
}

impl Session {
    /// [`Session::redraw`] after a change of the queue over the same committed state, and the
    /// tracker's note of it.
    pub(super) fn redrawn(&mut self) {
        self.redraw();
        let offered = std::mem::take(&mut self.pending.trail.offered);
        let Some(was) = self.pending.trail.was.take() else {
            return;
        };
        let old = was.as_ref().unwrap_or(&self.project);
        let new = self.pending.speculative().unwrap_or(&self.project);
        self.reads.note(old, new, &offered);
    }

    /// The tracker's note of a record whose diff has `shifts`: the committed state was `before`.
    /// The record's shifts are offered first, then those the queue left.
    pub(super) fn recorded(&mut self, before: &Project, shifts: &[Shift]) {
        let was = self.pending.trail.was.take();
        let left = std::mem::take(&mut self.pending.trail.offered);
        let old = match &was {
            Some(was) => was.as_ref().unwrap_or(before),
            // The queue draws the state it drew: nothing a read gives changed.
            None if self.pending.speculative().is_some() => return,
            None => before,
        };
        let record = shifts.iter().map(|s| TrackShift {
            track: s.track.clone(),
            from: s.from,
            by: s.by,
        });
        let offered: Vec<TrackShift> = record.chain(left).collect();
        let new = self.pending.speculative().unwrap_or(&self.project);
        self.reads.note(old, new, &offered);
    }
}
