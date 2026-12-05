//! The rebase of pending transactions over foreign commits (#321, arch D50, Task 4), for
//! [`crate::core::pending`]. The construction is the concat of the step 4.0 spike (#321):
//!
//! - **The frame.** The entries' forms are written over one state, the frame (the committed
//!   state at some rev): entry `k` over the frame with the entries before it applied. The queue
//!   is predicted as one transaction, their ops concatenated (each tx's placeholders under its
//!   ordinal, [`crate::core::pending_names`]), with the server's own `rebase_tx_env` from the
//!   frame over the records since, under the session's measurer: the engine pairs a later op with
//!   the earlier ones of the same transaction, which steps across transactions cannot (a group
//!   move whose link another author removed, then an edit inside the moved clip). A conflict's
//!   `opIndex` names the tx it falls in.
//! - **Moving the frame.** A proposal is written over what is drawn, so before one (and before a
//!   send) the frame moves to the head: each form becomes its part of the last prediction
//!   (positions mapped, placeholders kept). It moves too past
//!   [`crate::core::pending::PREDICTION_WINDOW`] records.
//! - **The sent tx** is also predicted alone from the state at its `baseRev` over the records
//!   since ([`crate::core::pending_exact`]); its part of what is drawn is that prediction. When
//!   that fails the queue is held.
//! - **Its record** at rev `h` ([`crate::core::pending_resolve`]): when the head as drawn (its
//!   exact prediction when drawn so, else the head of the concat predicted alone over the records
//!   before `h`) equals the record's result (modulo ids), the
//!   rest continue from their parts of the last prediction, the record's real ids written for
//!   the placeholders they name, over the frame at `h`. Otherwise (a difference only the server
//!   makes, or a held queue) they are rebased as when it is refused, with its record among the
//!   records (its record mirroring the inverse whenever the head applied under its ids, #599).
//! - **A refusal** of the sent tx (`reject`, [`crate::core::pending_resolve`]): the rest are
//!   rebased with `rebase_apply` over `[its form inverted, unmirrored; the records since]`, with
//!   the base-frame preparation (`places`, `anchors`) on their own frame; a tx that then
//!   conflicts is dropped too.
//! - **A removal** inside the queue (a conflict, a withdraw): the txs after it are rebased over
//!   its inverse in the frame, latest removal first.

use std::collections::BTreeMap;

use fin_core::rebase::anchors::anchors;
use fin_core::rebase::places::places;
use fin_core::rebase::{Rebase, Rebased, Step, rebase_apply};
use fin_core::record::resolve_ops;
use fin_core::{
    Applied, ApplyEnv, ApplyMode, Conflicts, CoreError, MemIds, Op, Project, TextMeasurer, Tx,
    apply_tx_env, apply_tx_mode, canonicalize, rebase_tx_env,
};

use crate::core::pending::{Event, Pending, State};
use crate::core::pending_names::{bindings_of, localize, own_minted, replace};
use crate::core::pending_refs::not_found;

/// The state the entries' forms are written over.
#[derive(Debug)]
pub(crate) struct Frame {
    pub(crate) project: Project,
    pub(crate) rev: u64,
}

/// A failure of the concat: the error, the concat's txId and the offset of the tx it falls in
/// (boxed: the error is large).
pub(crate) type Failed = Box<(CoreError, String, usize)>;

/// A failure of a rebase of the queue: the error, the entry it falls in, that entry's offset and
/// the concat's txId (boxed: the error is large).
pub(crate) type Blamed = Box<(CoreError, usize, usize, String)>;

/// The client's apply in `frame`, ids after it.
pub(crate) fn apply_in(frame: &Project, tx: &Tx, env: ApplyEnv<'_>) -> Result<Applied, CoreError> {
    apply_tx_env(frame, tx, &mut MemIds::after(frame), ApplyMode::Client, env)
}

/// The op index an error names (`details.opIndex`).
pub(crate) fn op_index(e: &CoreError) -> Option<usize> {
    e.details["opIndex"]
        .as_u64()
        .and_then(|k| usize::try_from(k).ok())
}

/// `tx`'s inverse as an unmirrored step: its ops resolved by `applied`'s bindings.
pub(crate) fn inverse_step(tx: &Tx, applied: &Applied) -> Result<Step, CoreError> {
    Ok(Step {
        tx_id: tx.tx_id.clone(),
        ops: resolve_ops(&tx.ops, &applied.bindings)?,
        diff: applied.diff.clone(),
        mirror_of: None,
        invert: true,
    })
}

/// `tail` (written over `mid`) rebased over `steps` onto `onto` under `env`, with the base-frame
/// preparation on `mid`: its ops (positions mapped, placeholders kept) and their result. An error
/// names the op (`details.opIndex`).
pub(crate) fn rebase_tail(
    mid: &Project,
    tail: &Tx,
    steps: &[Step],
    onto: &Project,
    env: ApplyEnv<'_>,
) -> Result<Rebased, CoreError> {
    let own = apply_tx_mode(mid, tail, &mut MemIds::after(mid), ApplyMode::Client)?;
    let places = places(mid, tail, ApplyMode::Client)?;
    let anchors = anchors(mid, tail, ApplyMode::Client)?;
    let r = Rebase::new(tail, &own.diff, steps)
        .with_env(env)
        .with_places(&places)
        .with_anchors(&anchors);
    rebase_apply(onto, &r, &mut MemIds::after(onto), ApplyMode::Client)
        .map_err(|c| Conflicts::one(c).into())
}

impl Pending {
    pub(crate) fn frame(&self) -> &Frame {
        self.frame.as_ref().expect("a frame while txs are pending")
    }

    /// Whether records newer than the frame were applied.
    pub(crate) fn moved(&self) -> bool {
        let rev = self.frame().rev;
        self.records.iter().any(|c| c.rev > rev)
    }

    /// The entries `range` as one tx at `base_rev` (txId: the first one's), and each one's op
    /// offset in it.
    pub(crate) fn concat(&self, range: std::ops::Range<usize>, base_rev: u64) -> (Tx, Vec<usize>) {
        let mut ops = Vec::new();
        let mut offs = Vec::new();
        for e in &self.entries[range.clone()] {
            offs.push(ops.len());
            ops.extend(e.form.iter().cloned());
        }
        let first = &self.entries[range.start];
        (first.tx(base_rev, ops), offs)
    }

    /// The entry of `range` op `k` of their concat falls in, with its offset.
    pub(crate) fn blame(
        &self,
        range: std::ops::Range<usize>,
        offs: &[usize],
        k: Option<usize>,
    ) -> (usize, usize) {
        let mut at = (range.start, 0);
        if let Some(k) = k {
            for (j, off) in offs.iter().enumerate() {
                if *off <= k {
                    at = (range.start + j, *off);
                }
            }
        }
        at
    }

    /// Prepares the queue for an edit written over what is drawn: the frame moves to the head
    /// (or is the head, for the first one).
    pub(crate) fn write_over_head(&mut self, committed: &Project, rev: u64) {
        if self.entries.is_empty() {
            self.frame = Some(Frame {
                project: committed.clone(),
                rev,
            });
            self.records.clear();
        } else if self.moved() {
            self.move_frame(committed, rev);
        }
    }

    /// Each form becomes its part of the last prediction, over the frame at the head. Every
    /// entry is drawn ([`Pending::predict`] ran at this head and the queue is not held).
    fn move_frame(&mut self, committed: &Project, rev: u64) {
        for e in &mut self.entries {
            if let Some(ops) = &e.current {
                e.form.clone_from(ops);
            }
        }
        self.frame = Some(Frame {
            project: committed.clone(),
            rev,
        });
        self.prune();
    }

    /// Drops the records neither the frame nor the sent tx's prediction needs.
    pub(crate) fn prune(&mut self) {
        let mut keep = self.frame.as_ref().map_or(u64::MAX, |f| f.rev);
        if let (Some(e), Some(x)) = (self.entries.first(), &self.exact)
            && let (Some(tx), Some(_)) = (&e.frozen, &x.base)
        {
            keep = keep.min(tx.base_rev);
        }
        self.records.retain(|c| c.rev > keep);
    }

    /// Draws the queue with its last entry just proposed (over the frame at the head): its
    /// time-form keyframe ops take their key form and the whole queue is applied. On an error
    /// nothing is changed but the new entry's form.
    pub(crate) fn draw_proposed(&mut self, m: Option<&dyn TextMeasurer>) -> Result<(), Failed> {
        let n = self.entries.len();
        let (tx, offs) = self.concat(0..n, self.frame().rev);
        let off = offs[n - 1];
        let failed = |e: CoreError| Box::new((e, tx.tx_id.clone(), off));
        let canonical = canonicalize(&self.frame().project, &tx).map_err(failed)?;
        let last = &mut self.entries[n - 1];
        last.form = canonical.ops[off..].to_vec();
        own_minted(&mut last.form, last.ord, off);
        self.track_bound(n - 1);
        let (tx, _) = self.concat(0..n, self.frame().rev);
        let applied =
            apply_in(&self.frame().project, &tx, ApplyEnv::measuring(m)).map_err(failed)?;
        self.distribute(&applied.bindings, None);
        self.draw(Some(applied.project), &applied.diff.shifts);
        self.offer(self.entries[n - 1].ord, false);
        Ok(())
    }

    /// Each entry's bindings and part of the prediction (`ops`: the rebased concat; `None`: the
    /// forms as they are).
    fn distribute(&mut self, bindings: &BTreeMap<String, String>, ops: Option<&[Op]>) {
        let mut at = 0;
        let mut parts = Vec::with_capacity(self.entries.len());
        for e in &self.entries {
            let len = e.form.len();
            parts.push(ops.map_or_else(|| e.form.clone(), |o| o[at..at + len].to_vec()));
            at += len;
        }
        self.set_drawn(bindings, parts);
    }

    /// Each entry is drawn: `parts` its part of the prediction, its bindings from `bindings`
    /// (the concat's names).
    pub(crate) fn set_drawn(&mut self, bindings: &BTreeMap<String, String>, parts: Vec<Vec<Op>>) {
        for (e, part) in self.entries.iter_mut().zip(parts) {
            e.current = Some(part);
            e.bindings = Some(bindings_of(bindings, e.ord));
            if e.state == State::SentUnpredicted {
                e.state = State::Sent;
            }
        }
    }

    /// Recomputes what is drawn at the head `committed` (`rev`): the sent tx alone, then the
    /// whole queue, its head drawn as the sent tx's exact prediction; a tx whose part conflicts
    /// is removed (the sent one holds the queue instead, nothing drawn). Each survivor from index
    /// `rebased_from` on is reported `rebased`, unless the queue is held.
    pub(crate) fn predict(
        &mut self,
        committed: &Project,
        rev: u64,
        m: Option<&dyn TextMeasurer>,
        rebased_from: usize,
    ) {
        self.predict_exact(committed, m);
        let held = loop {
            if self.entries.is_empty() {
                self.draw(None, &[]);
                self.frame = None;
                self.records.clear();
                self.exact = None;
                return;
            }
            if self.entries[0].frozen.is_some() && self.exact_failed() {
                break true;
            }
            let mut out = self.predict_concat(committed, m);
            // A moved frame: its head part may not be what the server commits (#585).
            if self.prediction().is_some()
                && self.moved()
                && (out.is_err() || !self.head_is_exact())
            {
                out = self.draw_over_exact(m);
            }
            match out {
                Ok(()) => break false,
                Err(failed) => {
                    let (e, j, off, concat_id) = *failed;
                    if j == 0 && self.entries[0].frozen.is_some() {
                        break true;
                    }
                    let tx_id = self.entries[j].tx_id.clone();
                    self.remove(j, Some((localize(e, &concat_id, &tx_id, off), None)));
                }
            }
        };
        if held {
            self.hold();
            return;
        }
        for e in self.entries.iter().skip(rebased_from) {
            self.events.push(Event::Rebased {
                tx_id: e.tx_id.clone(),
            });
        }
        if self.entries.iter().all(|e| e.current.is_some()) {
            let since = self
                .records
                .iter()
                .filter(|c| c.rev > self.frame().rev)
                .count();
            if since > self.window {
                self.move_frame(committed, rev);
            }
        }
    }

    /// [`Pending::predict`] from the first entry, but `rebased` only for an entry whose drawn
    /// part or bindings changed: the committed state under the queue did not.
    pub(crate) fn predict_changed(
        &mut self,
        committed: &Project,
        rev: u64,
        m: Option<&dyn TextMeasurer>,
    ) {
        type Was = (Option<Vec<Op>>, Option<BTreeMap<String, String>>);
        let was: BTreeMap<String, Was> = self
            .entries
            .iter()
            .map(|e| (e.tx_id.clone(), (e.current.clone(), e.bindings.clone())))
            .collect();
        let from = self.events.len();
        self.predict(committed, rev, m, 0);
        let new = self.events.split_off(from);
        for ev in new {
            if let Event::Rebased { tx_id } = &ev
                && let Some(e) = self.find(tx_id).map(|i| &self.entries[i])
                && was.get(tx_id) == Some(&(e.current.clone(), e.bindings.clone()))
            {
                continue;
            }
            self.events.push(ev);
        }
    }

    /// The sent tx is unpredicted: nothing is drawn, the rest are held.
    fn hold(&mut self) {
        for e in &mut self.entries {
            e.current = None;
            e.bindings = None;
        }
        self.entries[0].state = State::SentUnpredicted;
        self.draw(None, &[]);
    }

    /// The concat from the frame to the head: the state drawn and each entry's part. An error
    /// names the entry it falls in (`j`, with its offset and the concat's txId).
    fn predict_concat(
        &mut self,
        committed: &Project,
        m: Option<&dyn TextMeasurer>,
    ) -> Result<(), Blamed> {
        let n = self.entries.len();
        let (tx, offs) = self.concat(0..n, self.frame().rev);
        let env = ApplyEnv::measuring(m);
        let out = if self.moved() {
            let mut ids = MemIds::after(committed);
            let frame = &self.frame().project;
            rebase_tx_env(frame, committed, &tx, &self.records, &mut ids, env)
                .map(|r| (r.applied, Some(r.tx.ops)))
        } else {
            apply_in(&self.frame().project, &tx, env).map(|a| (a, None))
        };
        match out {
            Ok((applied, ops)) => {
                self.distribute(&applied.bindings, ops.as_deref());
                self.draw(Some(applied.project), &applied.diff.shifts);
                Ok(())
            }
            Err(e) => {
                let (j, off) = self.blame(0..n, &offs, op_index(&e));
                Err(Box::new((e, j, off, tx.tx_id)))
            }
        }
    }

    /// Removes entry `i` (reported `dropped` with `why`; a withdraw has none) and every entry
    /// that names an entity of a removed one, and rebases the rest as if they had never been.
    pub(crate) fn remove(&mut self, i: usize, why: Option<(CoreError, Option<String>)>) {
        let (tx_id, ord) = (self.entries[i].tx_id.clone(), self.entries[i].ord);
        if let Some((error, because)) = why {
            self.events.push(Event::Dropped {
                tx_id: tx_id.clone(),
                error,
                because,
            });
        }
        self.drop_dependants(i);
        self.offer(ord, true);
        self.excise(&tx_id);
    }

    /// Drops (and excises, latest first) every entry after `i` that names an entity of entry
    /// `i` or of another one dropped so. Each offers its shifts undone as it goes
    /// ([`Pending::offer`]); the caller offers entry `i`'s after them.
    pub(crate) fn drop_dependants(&mut self, i: usize) {
        let mut gone = vec![(self.entries[i].tx_id.clone(), self.entries[i].ord)];
        for e in &self.entries[i + 1..] {
            let dropped = |tx_id: &str| gone.iter().any(|(t, _)| t == tx_id);
            if let Some(r) = e.refs.iter().find(|r| dropped(&r.tx_id)) {
                self.events.push(Event::Dropped {
                    tx_id: e.tx_id.clone(),
                    error: not_found(&r.tx_id, Some(&r.placeholder), "is gone"),
                    because: Some(r.tx_id.clone()),
                });
                gone.push((e.tx_id.clone(), e.ord));
            }
        }
        for (tx_id, ord) in gone.into_iter().skip(1).rev() {
            self.offer(ord, true);
            self.excise(&tx_id);
        }
    }

    /// Takes `tx_id` out of the queue, the entries after it rebased over its inverse in the
    /// frame; one of them that then conflicts is removed first (`because` it).
    fn excise(&mut self, tx_id: &str) {
        while let Some(g) = self.find(tx_id) {
            match self.excise_at(g) {
                Ok(()) => return,
                Err(blamed) => {
                    let (t, e) = *blamed;
                    self.remove(t, Some((e, Some(tx_id.to_string()))));
                }
            }
        }
    }

    /// [`Pending::excise`] of entry `g`: the error, boxed (`CoreError` is large), is
    /// `(t, error)` for the later entry `t` that conflicts.
    fn excise_at(&mut self, g: usize) -> Result<(), Box<(usize, CoreError)>> {
        let n = self.entries.len();
        if g + 1 == n {
            self.entries.remove(g);
            return Ok(());
        }
        let rev = self.frame().rev;
        let frame = &self.frame().project;
        let none = ApplyEnv::default();
        // The entries before it, applied: what it and the ones after it name of theirs is
        // written as those ids here, and as their placeholders again after.
        let before = if g == 0 {
            Ok((frame.clone(), BTreeMap::new()))
        } else {
            apply_in(frame, &self.concat(0..g, rev).0, none).map(|a| (a.project, a.bindings))
        };
        let mut removed = self.entries[g].tx(rev, self.entries[g].form.clone());
        let (mut tail, offs) = self.concat(g + 1..n, rev);
        let applied = before.and_then(|(b, names)| {
            for (ph, id) in &names {
                replace(&mut removed.ops, ph, id);
                replace(&mut tail.ops, ph, id);
            }
            Ok((apply_in(&b, &removed, none)?, b, names))
        });
        let Ok((applied, before, names)) = applied else {
            // It does not apply in the frame (it never drew): nothing after it moves.
            self.entries.remove(g);
            return Ok(());
        };
        let out = inverse_step(&removed, &applied).and_then(|step| {
            rebase_tail(&applied.project, &tail, &[step], &before, none).map(|r| r.tx.ops)
        });
        match out {
            Ok(mut ops) => {
                for (ph, id) in &names {
                    replace(&mut ops, id, ph);
                }
                self.set_forms(g + 1, &ops);
                self.entries.remove(g);
                Ok(())
            }
            Err(e) => {
                let (t, off) = self.blame(g + 1..n, &offs, op_index(&e));
                let tx_id = self.entries[t].tx_id.clone();
                Err(Box::new((t, localize(e, &tail.tx_id, &tx_id, off))))
            }
        }
    }

    /// The entries from `from` on take `ops` (their concat, rebased) as their forms.
    pub(crate) fn set_forms(&mut self, from: usize, ops: &[Op]) {
        let mut at = 0;
        for e in &mut self.entries[from..] {
            let len = e.form.len();
            e.form = ops[at..at + len].to_vec();
            e.current = None;
            at += len;
        }
    }
}
