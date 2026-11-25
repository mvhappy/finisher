//! Walking the record tree (model and rules in [`super`]).
//!
//! 1. **The DB line.** Follow `Known::head` up to the branch start. If the folder does not
//!    hold `head`, wait (for `last_hash`) and decide nothing. Then extend the line with tail
//!    records the folder already holds in order (an export that renamed its file but crashed
//!    before marking): those go to `mark_exported`. The rest of the tail, if any, is a virtual
//!    line at the end, with `tail_epoch`.
//! 2. **Down the DB line**, every record with siblings is a competition between the DB's line
//!    and each sibling line:
//!    - the DB's line wins → the siblings are quarantined;
//!    - a sibling wins above or at `head` → `AppliedLineLost` fork (the walk un-applies
//!      nothing; import may rewind the DB and resolve again, `import::rewind`);
//!    - a sibling wins inside the exported part of the tail → the tail diverged; continue on
//!      the winner;
//!    - a tie (or any two lines on sync storage) → fork.
//! 3. **At the end of the DB line**, the unexported tail competes with the folder's children
//!    the same way. Losing sets `local_tail_diverged`. Without the lease the tail does not
//!    compete: it is set aside (and the folder's children are decided among themselves), or
//!    on sync storage the branch forks with the tail as one side. A tail that starts with a
//!    valid transfer always competes, as a transfer ([`Known::tail_auth`]).
//!
//! An invalid transfer is never a candidate: it is `MALFORMED` with its subtree, as a
//! malformed segment is, and its siblings are decided without it.
//! 4. **New records**: follow the unique child, or the epoch-rule winner, quarantining losers,
//!    until a leaf, a fork, or a record whose `txId` the DB already holds with other bytes
//!    (or that repeats on the chain): `TxIdReused` fork.
//!
//! Each step moves one record deeper in a finite tree, so the walk ends.

use std::collections::{BTreeSet, HashMap, HashSet};

use super::graph::{Graph, ROOT, short};
use super::transfer::Transfers;
use super::{ForkInfo, ForkReason, ForkSide, Known, QuarantineReason, Resolution};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Cand {
    Node(usize),
    Tail,
}

#[derive(Clone, Copy)]
enum Cause<'a> {
    Reached,
    Waiting,
    /// Descends from this malformed file.
    Malformed(&'a str),
}

enum Decision {
    /// The winner, and whether it won as a transfer (its siblings are `TRANSFERRED`).
    Win(Cand, bool),
    Fork(ForkReason),
}

struct Walk<'g, 'a> {
    g: &'g Graph<'a>,
    known: &'g Known,
    /// Highest epoch in each node's subtree (the tail included where it attaches).
    sub: Vec<u64>,
    applied: Vec<usize>,
    applied_ids: HashSet<&'a str>,
    marked: Vec<usize>,
    lost: Vec<usize>,
    /// Records on lines that lost to a transfer (`TRANSFERRED`).
    transferred: Vec<usize>,
    /// Invalid transfers reached, with their subtrees (`MALFORMED`).
    bad: Vec<(usize, String)>,
    transfers: Transfers,
    /// Tail txIds that are being set aside, so importing the same txId is not a reuse.
    dropped: HashSet<&'g str>,
    /// The `txHash` of the tail's first unexported record when it is a valid transfer.
    tail_transfer: Option<&'g str>,
    fork: Option<ForkInfo>,
    diverged: bool,
    waiting: Vec<String>,
}

pub(super) fn run(g: &Graph<'_>, known: &Known) -> Resolution {
    let mut w = Walk {
        g,
        known,
        sub: vec![],
        applied: vec![],
        applied_ids: HashSet::new(),
        marked: vec![],
        lost: vec![],
        transferred: vec![],
        bad: vec![],
        transfers: Transfers::of(g, known),
        dropped: HashSet::new(),
        tail_transfer: None,
        fork: None,
        diverged: false,
        waiting: vec![],
    };
    w.walk();
    w.finish()
}

impl<'g, 'a> Walk<'g, 'a> {
    fn parent(&self, n: usize) -> usize {
        self.g.nodes[n].parent.unwrap_or(ROOT)
    }

    fn walk(&mut self) {
        let g = self.g;
        // 1. The DB line.
        let mut line = vec![];
        if let Some(head) = &self.known.head {
            let Some(&n) = g.by_hash.get(head.as_str()).filter(|&&n| g.reachable[n]) else {
                if let Some(l) = &self.known.last_hash
                    && !g.seg_idx.contains_key(l.as_str())
                {
                    self.waiting.push(l.clone());
                }
                return;
            };
            let mut at = n;
            // Reachable nodes lead to ROOT; the bound only guards the loop.
            for _ in 0..=g.nodes.len() {
                line.push(at);
                match self.parent(at) {
                    ROOT => break,
                    p => at = p,
                }
            }
            line.reverse();
        }
        let n_known = line.len();
        let mut at = line.last().copied().unwrap_or(ROOT);
        for (_, hash) in &self.known.tail {
            match g.by_hash.get(hash.as_str()) {
                Some(&n) if g.reachable[n] && self.parent(n) == at => {
                    line.push(n);
                    at = n;
                }
                _ => break,
            }
        }
        let tail_left = self.known.tail.len() > line.len() - n_known;
        self.subtree_epochs((tail_left && self.known.holds_lease).then_some(at));
        if let Some((_, hash)) = self.known.tail.get(line.len() - n_known)
            && self
                .transfers
                .tail(g, at, self.known.tail_auth.get(hash.as_str()))
        {
            self.tail_transfer = Some(hash.as_str());
        }

        // 2. Down the DB line.
        let mut parent = ROOT;
        for (i, &d) in line.iter().enumerate() {
            let kids = self.screen(g.kids(parent), Some(d));
            let kids = kids.as_slice();
            if kids.len() > 1 {
                let cands: Vec<Cand> = kids.iter().map(|&k| Cand::Node(k)).collect();
                match self.decide(&cands) {
                    Decision::Win(Cand::Node(win), t) if win == d => self.lose_all(kids, d, t),
                    Decision::Win(Cand::Node(win), t) if i >= n_known => {
                        self.marked.extend_from_slice(&line[n_known..i]);
                        self.diverge();
                        self.lose_all(kids, win, t);
                        self.forward(parent, Some(win));
                        return;
                    }
                    Decision::Win(_, t) => {
                        let reason = if t {
                            ForkReason::Transferred
                        } else {
                            ForkReason::AppliedLineLost
                        };
                        return self.set_fork(reason, parent, &cands);
                    }
                    Decision::Fork(reason) => {
                        if i >= n_known {
                            self.marked.extend_from_slice(&line[n_known..i]);
                        }
                        return self.set_fork(reason, parent, &cands);
                    }
                }
            }
            parent = d;
        }
        self.marked.extend_from_slice(&line[n_known..]);

        // 3. The unexported tail against the folder.
        if tail_left {
            let kids = self.screen(g.kids(at), None);
            let kids = kids.as_slice();
            if kids.is_empty() {
                return;
            }
            let mut cands: Vec<Cand> = kids.iter().map(|&k| Cand::Node(k)).collect();
            let transfer = self.tail_transfer.is_some();
            if !self.known.holds_lease
                && !transfer
                && self.known.kind.is_sync()
                && !kids.iter().any(|&k| self.transfers.valid[k])
            {
                // Spec §3.5: on sync storage the lease is advisory and two offline writers
                // can both have committed; the user chooses.
                cands.push(Cand::Tail);
                return self.set_fork(ForkReason::SyncFolder, at, &cands);
            }
            if !self.known.holds_lease && !transfer {
                // Spec §3.6 step 7: without the lease the tail never wins once the folder
                // has moved on from where it starts.
                self.diverge();
                return match kids {
                    [only] => self.forward(at, Some(*only)),
                    _ => match self.decide(&cands) {
                        Decision::Win(Cand::Node(win), t) => {
                            self.lose_all(kids, win, t);
                            self.forward(at, Some(win));
                        }
                        Decision::Win(Cand::Tail, _) => {
                            unreachable!("the tail is not a candidate")
                        }
                        Decision::Fork(reason) => self.set_fork(reason, at, &cands),
                    },
                };
            }
            cands.push(Cand::Tail);
            match self.decide(&cands) {
                Decision::Win(Cand::Tail, t) => self.lose_all(kids, usize::MAX, t),
                Decision::Win(Cand::Node(win), t) => {
                    self.diverge();
                    self.lose_all(kids, win, t);
                    self.forward(at, Some(win));
                }
                Decision::Fork(reason) => self.set_fork(reason, at, &cands),
            }
            return;
        }
        // 4. New records.
        self.forward(at, None);
    }

    /// Highest epoch per subtree: children before parents (reverse breadth-first order).
    fn subtree_epochs(&mut self, tail_at: Option<usize>) {
        let g = self.g;
        self.sub = g.nodes.iter().map(|n| n.epoch).collect();
        if let Some(a) = tail_at.filter(|&a| a != ROOT) {
            self.sub[a] = self.sub[a].max(self.known.tail_epoch);
        }
        for &n in g.order.iter().rev() {
            let p = self.parent(n);
            if p != ROOT {
                self.sub[p] = self.sub[p].max(self.sub[n]);
            }
        }
    }

    fn epoch(&self, c: Cand) -> u64 {
        match c {
            Cand::Node(n) => self.sub[n],
            Cand::Tail => self.known.tail_epoch,
        }
    }

    fn decide(&self, cands: &[Cand]) -> Decision {
        // A valid transfer beats every other sibling, the lowest txHash among transfers
        // (`super::transfer`); before the epoch rule, on any storage. The tail is one when it
        // starts with a valid transfer.
        let transfer = cands
            .iter()
            .filter_map(|&c| match c {
                Cand::Node(n) if self.transfers.valid[n] => {
                    Some((c, self.g.nodes[n].meta.tx_hash.as_str()))
                }
                Cand::Tail => self.tail_transfer.map(|h| (c, h)),
                Cand::Node(_) => None,
            })
            .min_by(|a, b| a.1.cmp(b.1));
        if let Some((c, _)) = transfer {
            return Decision::Win(c, true);
        }
        if cands.len() > 1 && self.known.kind.is_sync() {
            return Decision::Fork(ForkReason::SyncFolder);
        }
        let top = cands.iter().map(|&c| self.epoch(c)).max().unwrap_or(0);
        let mut best = cands.iter().filter(|&&c| self.epoch(c) == top);
        match (best.next(), best.next()) {
            (Some(&c), None) => Decision::Win(c, false),
            _ => Decision::Fork(ForkReason::EqualEpoch),
        }
    }

    /// `kids` without the invalid transfers (but `keep`), whose subtrees are `MALFORMED`:
    /// they are no candidates (module docs).
    fn screen(&mut self, kids: &[usize], keep: Option<usize>) -> Vec<usize> {
        let mut out = vec![];
        for &k in kids {
            match self.transfers.invalid[k].clone() {
                Some(why) if Some(k) != keep => self.malformed(k, &why),
                _ => out.push(k),
            }
        }
        out
    }

    /// `n` and its subtree are `MALFORMED` (`why`).
    fn malformed(&mut self, n: usize, why: &str) {
        let mut stack = vec![n];
        while let Some(m) = stack.pop() {
            self.bad.push((m, why.to_string()));
            stack.extend_from_slice(self.g.kids(m));
        }
    }

    /// Quarantines the subtrees of `kids` other than `keep` (`TRANSFERRED` when `keep` won as a
    /// transfer).
    fn lose_all(&mut self, kids: &[usize], keep: usize, transfer: bool) {
        for &k in kids.iter().filter(|&&k| k != keep) {
            let mut stack = vec![k];
            while let Some(n) = stack.pop() {
                if transfer {
                    self.transferred.push(n);
                } else {
                    self.lost.push(n);
                }
                stack.extend_from_slice(self.g.kids(n));
            }
        }
    }

    fn diverge(&mut self) {
        self.diverged = true;
        let marked: HashSet<&str> = self
            .marked
            .iter()
            .map(|&n| self.g.nodes[n].meta.tx_id.as_str())
            .collect();
        self.dropped = self
            .known
            .tail
            .iter()
            .map(|(id, _)| id.as_str())
            .filter(|id| !marked.contains(id))
            .collect();
    }

    /// Imports from `at` downwards, entering `enter` first when given.
    fn forward(&mut self, mut at: usize, enter: Option<usize>) {
        let g = self.g;
        if let Some(e) = enter {
            if !self.apply(at, e) {
                return;
            }
            at = e;
        }
        loop {
            let kids = self.screen(g.kids(at), None);
            let next = match kids.as_slice() {
                [] => return,
                [only] => *only,
                kids => {
                    let cands: Vec<Cand> = kids.iter().map(|&k| Cand::Node(k)).collect();
                    match self.decide(&cands) {
                        Decision::Win(Cand::Node(win), t) => {
                            self.lose_all(kids, win, t);
                            win
                        }
                        Decision::Win(Cand::Tail, _) => {
                            unreachable!("no tail among folder kids")
                        }
                        Decision::Fork(reason) => return self.set_fork(reason, at, &cands),
                    }
                }
            };
            if !self.apply(at, next) {
                return;
            }
            at = next;
        }
    }

    fn apply(&mut self, parent: usize, n: usize) -> bool {
        if let Some(why) = self.transfers.invalid[n].clone() {
            // An invalid transfer is `MALFORMED`, with what follows it.
            self.malformed(n, &why);
            return false;
        }
        let id = self.g.nodes[n].meta.tx_id.as_str();
        let held = self.known.known_tx.contains_key(id) && !self.dropped.contains(id);
        if held || !self.applied_ids.insert(id) {
            let reason = ForkReason::TxIdReused {
                tx_id: id.to_string(),
            };
            self.set_fork(reason, parent, &[Cand::Node(n)]);
            return false;
        }
        self.applied.push(n);
        true
    }

    fn set_fork(&mut self, reason: ForkReason, at: usize, cands: &[Cand]) {
        let mut sides: Vec<ForkSide> = cands
            .iter()
            .map(|&c| match c {
                Cand::Node(n) => ForkSide::Segment {
                    segment: self.seg_of(n).0.to_string(),
                    tx_hash: self.g.nodes[n].meta.tx_hash.clone(),
                    epoch: self.sub[n],
                },
                Cand::Tail => ForkSide::LocalTail {
                    epoch: self.known.tail_epoch,
                },
            })
            .collect();
        sides.sort_by(|a, b| match (a, b) {
            (ForkSide::Segment { tx_hash: x, .. }, ForkSide::Segment { tx_hash: y, .. }) => {
                x.cmp(y)
            }
            (ForkSide::LocalTail { .. }, _) => std::cmp::Ordering::Greater,
            (_, ForkSide::LocalTail { .. }) => std::cmp::Ordering::Less,
        });
        self.fork = Some(ForkInfo {
            reason,
            after: (at != ROOT).then(|| self.g.nodes[at].meta.tx_hash.clone()),
            sides,
        });
    }

    /// The canonical copy of a record: from a pack first, else the smallest segment hash.
    fn occ(&self, n: usize) -> (usize, usize) {
        let occ = &self.g.nodes[n].occ;
        occ.iter()
            .copied()
            .find(|&(s, _)| self.g.segs[s].header().pack)
            .unwrap_or(occ[0])
    }

    fn seg_of(&self, n: usize) -> (&'a str, usize) {
        let (s, r) = self.occ(n);
        (self.g.segs[s].hash(), r)
    }

    /// Consecutive records of one segment, as slices.
    fn slices(&self, occs: impl IntoIterator<Item = (usize, usize)>) -> Vec<super::SegRef> {
        let mut runs: Vec<(usize, usize, usize)> = vec![];
        for (s, r) in occs {
            match runs.last_mut() {
                Some((ls, _, end)) if *ls == s && *end == r => *end = r + 1,
                _ => runs.push((s, r, r + 1)),
            }
        }
        runs.into_iter()
            .map(|(s, a, b)| self.g.segs[s].slice(a..b))
            .collect()
    }

    /// Why each record that no decision reached was not reached.
    fn causes(&self) -> Vec<Cause<'a>> {
        let g = self.g;
        let mut gap: HashMap<usize, &'a str> = HashMap::new();
        for &(n, q) in &g.gaps {
            let e = gap.entry(n).or_insert(q);
            *e = (*e).min(q);
        }
        let mut cause: Vec<Option<Cause<'a>>> = vec![None; g.nodes.len()];
        for start in 0..g.nodes.len() {
            let mut chain = vec![];
            let mut at = start;
            // Each step goes to a parent; the length bound only guards the loop.
            let found = loop {
                if let Some(c) = cause[at] {
                    break c;
                }
                if g.reachable[at] {
                    break Cause::Reached;
                }
                chain.push(at);
                if g.nodes[at].occ.is_empty() {
                    // Held only by malformed files.
                    break g.all_occ[at]
                        .first()
                        .map_or(Cause::Waiting, |&s| Cause::Malformed(g.segs[s].hash()));
                }
                match g.nodes[at].parent {
                    Some(p) if p != ROOT && chain.len() <= g.nodes.len() => at = p,
                    _ => {
                        break match gap.get(&at) {
                            Some(q) if g.malformed_hashes.contains(q) => Cause::Malformed(q),
                            _ => Cause::Waiting,
                        };
                    }
                }
            };
            for c in chain {
                cause[c] = Some(found);
            }
        }
        cause
            .into_iter()
            .map(|c| c.unwrap_or(Cause::Reached))
            .collect()
    }

    fn finish(self) -> Resolution {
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
