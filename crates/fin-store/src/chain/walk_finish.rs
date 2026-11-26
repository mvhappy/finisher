//! The walk's answer ([`super::Walk::finish`]): every record with a usable copy placed exactly
//! once (imported, marked, set aside, on the DB line already, or pending), and the segments
//! still waited for.

use std::collections::{BTreeSet, HashSet};

use super::super::graph::short;
use super::super::{QuarantineReason, Resolution};
use super::{Cause, Walk};

impl Walk<'_, '_> {
    pub(super) fn finish(self) -> Resolution {
        let g = self.g;
        let apply = self.slices(self.applied.iter().map(|&n| self.occ(n)));

        // Every record with a usable copy ends up in exactly one place: imported, marked,
        // set aside, on the DB line already, or pending (behind a fork, a gap or a missing
        // head). Records only in malformed files are covered by those files' entries.
        let mut placed = vec![false; g.nodes.len()];
        let bad: Vec<usize> = self.bad.iter().map(|b| b.0).collect();
        for &n in self
            .applied
            .iter()
            .chain(&self.marked)
            .chain(&self.lost)
            .chain(&self.transferred)
            .chain(&bad)
        {
            debug_assert!(!placed[n], "record placed twice");
            placed[n] = true;
        }
        let tail_ids: HashSet<&str> = self.known.tail.iter().map(|(i, _)| i.as_str()).collect();
        let causes = self.causes();
        let mut pending = vec![];
        let mut descends: Vec<(&str, (usize, usize))> = vec![];
        for (n, node) in g.nodes.iter().enumerate() {
            let m = node.meta;
            let on_db_line = !tail_ids.contains(m.tx_id.as_str())
                && self.known.known_tx.get(&m.tx_id) == Some(&m.tx_hash);
            if placed[n] || node.occ.is_empty() || on_db_line {
                continue;
            }
            match causes[n] {
                Cause::Malformed(h) => descends.push((h, self.occ(n))),
                Cause::Reached | Cause::Waiting => pending.push(self.occ(n)),
            }
        }
        pending.sort_unstable();
        let pending = self.slices(pending);

        let mut lost: Vec<(usize, usize)> = self.lost.iter().map(|&n| self.occ(n)).collect();
        lost.sort_unstable();
        lost.dedup();
        let mut moved: Vec<(usize, usize)> =
            self.transferred.iter().map(|&n| self.occ(n)).collect();
        moved.sort_unstable();
        moved.dedup();
        let mut quarantine: Vec<_> = self
            .slices(lost)
            .into_iter()
            .map(|s| (s, QuarantineReason::StaleEpoch))
            .chain(
                self.slices(moved)
                    .into_iter()
                    .map(|s| (s, QuarantineReason::Transferred)),
            )
            .chain(
                g.malformed
                    .iter()
                    .map(|(s, why)| (s.clone(), QuarantineReason::Malformed(why.clone()))),
            )
            .collect();
        let mut bad = self.bad.clone();
        bad.sort_unstable();
        for (n, why) in bad {
            for s in self.slices([self.occ(n)]) {
                quarantine.push((s, QuarantineReason::Malformed(why.clone())));
            }
        }
        descends.sort_unstable();
        for group in descends.chunk_by(|a, b| a.0 == b.0) {
            let why = format!("descends from malformed segment {}", short(group[0].0));
            for s in self.slices(group.iter().map(|&(_, o)| o)) {
                quarantine.push((s, QuarantineReason::Malformed(why.clone())));
            }
        }
        quarantine.sort_by(|(a, _), (b, _)| {
            (a.hash(), a.range().start).cmp(&(b.hash(), b.range().start))
        });

        let mark_exported = self
            .marked
            .iter()
            .map(|&n| {
                let m = g.nodes[n].meta;
                (m.tx_id.clone(), self.seg_of(n).0.to_string())
            })
            .collect();
        let mut waiting: BTreeSet<String> = self.waiting.iter().cloned().collect();
        for &(n, q) in &g.gaps {
            if !g.reachable[n] && !g.malformed_hashes.contains(q) {
                waiting.insert(q.to_string());
            }
        }
        Resolution {
            apply,
            mark_exported,
            quarantine,
            fork: self.fork,
            waiting: waiting.into_iter().collect(),
            pending,
            local_tail_diverged: self.diverged,
        }
    }
}
