//! The sent transaction's prediction by the server's own function (#321, arch D50, Task 4;
//! #585), for [`crate::core::pending`]: from the state at its `baseRev` over the records since,
//! exactly the store's inputs (`fin_store` `commit.rs`), so
//! [`crate::core::pending::Pending::sent_prediction`] equals what the store commits, modulo
//! allocated ids.
//!
//! - **What is drawn.** The queue is drawn as one transaction from its frame
//!   ([`crate::core::pending_rebase`]). Once the frame moved past the sent tx's `baseRev` (a
//!   propose while it is sent), its form there is its rebased part, and a second rebase from that
//!   frame may differ from the server's one rebase (or conflict where the server commits). When
//!   the concat's head part is not the exact prediction's, the head is drawn from the exact
//!   prediction and the rest are rebased past it ([`Pending::draw_over_exact`]), as they will be
//!   when its record arrives ([`crate::core::pending_resolve`]).
//! - **Held.** When the exact prediction fails the queue is held. Past
//!   [`crate::core::pending::PREDICTION_WINDOW`] records since its `baseRev` it is no longer
//!   computed (a sent tx held then stays held until its answer), and past as many since the
//!   frame of a held queue, which cannot move, the txs held behind the sent one are dropped
//!   (`PENDING_FULL {what: "records"}`), so the records kept stay bounded (#586).

use std::collections::{BTreeMap, HashSet};

use fin_core::rebase::Step;
use fin_core::record::resolve_ops;
use fin_core::{
    Applied, ApplyEnv, CoreError, IdAlloc, IdKind, MemIds, Op, Project, Shift, TextMeasurer, Tx,
    rebase_tx_env,
};

use crate::core::pending::{Pending, State, full};
use crate::core::pending_names::{ns, ns_ops, replace};
use crate::core::pending_rebase::{Blamed, Frame, op_index, rebase_tail};

/// The sent tx's prediction by the server's function.
#[derive(Debug)]
pub(crate) struct Exact {
    /// The state at its `baseRev`; `None` once more records than the window arrived.
    pub(crate) base: Option<Project>,
    pub(crate) prediction: Option<Prediction>,
    /// The window passed while the queue was held: it stays held until the sent tx's answer.
    lapsed: bool,
}

/// The sent tx rebased to the head: its ops (positions mapped, its own placeholders) and their
/// result there (its bindings by its own placeholder names).
#[derive(Debug)]
pub(crate) struct Prediction {
    pub(crate) tx: Tx,
    pub(crate) applied: Applied,
}

impl Exact {
    pub(crate) fn at(base: &Project) -> Exact {
        Exact {
            base: Some(base.clone()),
            prediction: None,
            lapsed: false,
        }
    }
}

impl Pending {
    /// The sent tx's exact prediction, while it has one.
    pub(crate) fn prediction(&self) -> Option<&Prediction> {
        self.entries.first().filter(|e| e.frozen.is_some())?;
        self.exact.as_ref()?.prediction.as_ref()
    }

    /// The sent tx predicted alone, as the server will rebase it.
    pub(crate) fn predict_exact(&mut self, committed: &Project, m: Option<&dyn TextMeasurer>) {
        let Some(tx) = self.entries.first().and_then(|e| e.frozen.clone()) else {
            return;
        };
        let Some(x) = &self.exact else { return };
        let Some(base) = &x.base else { return };
        // Past every id the frame and the base hold too: a record that deleted the newest entity
        // would otherwise hand its id out again, and replaying the head in the older frame (where
        // it still exists) would then bind another id than the one the tail was rewritten to.
        let mut taken: HashSet<String> = base.entity_ids().into_iter().map(str::to_owned).collect();
        if let Some(f) = &self.frame {
            taken.extend(f.project.entity_ids().into_iter().map(str::to_owned));
        }
        let mut ids = Fresh {
            ids: MemIds::after(committed),
            taken,
        };
        let env = ApplyEnv::measuring(m);
        let p = rebase_tx_env(base, committed, &tx, &self.records, &mut ids, env)
            .ok()
            .map(|r| Prediction {
                tx: r.tx,
                applied: r.applied,
            });
        if let Some(x) = &mut self.exact {
            x.prediction = p;
        }
    }

    /// Whether the sent tx's prediction by the server's function failed.
    pub(crate) fn exact_failed(&self) -> bool {
        self.exact
            .as_ref()
            .is_some_and(|x| x.lapsed || (x.base.is_some() && x.prediction.is_none()))
    }

    /// Past the window, the sent tx is no longer predicted by the server's function; a held
    /// queue drops the txs behind it and moves its frame to the head (`committed`, `rev`).
    pub(crate) fn check_window(&mut self, committed: &Project, rev: u64) {
        let Some(base_rev) = self
            .entries
            .first()
            .and_then(|e| e.frozen.as_ref())
            .map(|t| t.base_rev)
        else {
            return;
        };
        let held = self.entries[0].state == State::SentUnpredicted;
        let n = self.records.iter().filter(|c| c.rev > base_rev).count();
        if n > self.window
            && let Some(x) = &mut self.exact
        {
            x.base = None;
            x.prediction = None;
            x.lapsed |= held;
            self.prune();
        }
        let since = self.records.iter().filter(|c| c.rev > self.frame().rev);
        let n = since.count();
        // Moving the frame without rebasing the head's form is safe only because it leaves the
        // head alone, held (`lapsed`), and `propose` is refused while it is `sentUnpredicted`.
        if held && n > self.window {
            let because = Some(self.entries[0].tx_id.clone());
            for t in (1..self.entries.len()).rev() {
                let error = full(self.window, n, "records");
                self.remove(t, Some((error, because.clone())));
            }
            if let Some(x) = &mut self.exact {
                x.lapsed = true;
            }
            self.frame = Some(Frame {
                project: committed.clone(),
                rev,
            });
            self.records.clear();
        }
    }

    /// The exact prediction's ops as the head's form at the head (its placeholders namespaced),
    /// and its bindings by those names.
    fn exact_form(&self) -> Option<(Vec<Op>, BTreeMap<String, String>)> {
        let x = self.prediction()?;
        let ord = self.entries[0].ord;
        let mut ops = x.tx.ops.clone();
        ns_ops(&mut ops, ord);
        let named = x
            .applied
            .bindings
            .iter()
            .map(|(k, v)| (ns(ord, k), v.clone()))
            .collect();
        Some((ops, named))
    }

    /// Whether the head is drawn as its exact prediction: its part of the concat is the exact
    /// prediction's ops (or there is no exact prediction to draw).
    pub(crate) fn head_is_exact(&self) -> bool {
        self.exact_form()
            .is_none_or(|(ops, _)| self.entries[0].current.as_ref() == Some(&ops))
    }

    /// Draws the head as its exact prediction and the rest rebased past it: over
    /// `[the head's form inverted; the records since the frame; the prediction]`, as when its
    /// record arrives. An error names the entry it falls in (`j`, its offset, the concat's txId);
    /// a head that cannot be drawn so names the head.
    pub(crate) fn draw_over_exact(&mut self, m: Option<&dyn TextMeasurer>) -> Result<(), Blamed> {
        let n = self.entries.len();
        let (form, named) = self.exact_form().expect("an exact prediction");
        let x = self.prediction().expect("an exact prediction");
        let head_err = |e: CoreError| Box::new((e, 0, 0, self.entries[0].tx_id.clone()));
        let step = Step {
            tx_id: x.tx.tx_id.clone(),
            ops: resolve_ops(&x.tx.ops, &x.applied.bindings).map_err(head_err)?,
            diff: x.applied.diff.clone(),
            mirror_of: None,
            invert: false,
        };
        let mut parts = vec![form];
        let mut bindings = named.clone();
        let mut shifts = x.applied.diff.shifts.clone();
        let project = if n == 1 {
            x.applied.project.clone()
        } else {
            let (mid, steps) = self.past_head(Some(&named), Some(step)).map_err(head_err)?;
            let (mut tail, offs) = self.concat(1..n, self.frame().rev);
            for (ph, id) in &named {
                replace(&mut tail.ops, ph, id);
            }
            let env = ApplyEnv::measuring(m);
            let r =
                rebase_tail(&mid.project, &tail, &steps, &x.applied.project, env).map_err(|e| {
                    let (j, off) = self.blame(1..n, &offs, op_index(&e));
                    Box::new((e, j, off, tail.tx_id.clone()))
                })?;
            let mut ops = r.tx.ops;
            for (ph, id) in &named {
                replace(&mut ops, id, ph);
            }
            let mut at = 0;
            for e in &self.entries[1..] {
                parts.push(ops[at..at + e.form.len()].to_vec());
                at += e.form.len();
            }
            bindings.extend(r.applied.bindings);
            // The tail's ops follow the head's in the queue's concat.
            let head = u32::try_from(self.entries[0].form.len()).unwrap_or(u32::MAX);
            shifts.extend(r.applied.diff.shifts.into_iter().map(|s| Shift {
                op: s.op.saturating_add(head),
                ..s
            }));
            r.applied.project
        };
        self.set_drawn(&bindings, parts);
        self.draw(Some(project), &shifts);
        Ok(())
    }
}

/// Ids past `committed` that none of `taken` holds (the store never reuses an id).
pub(crate) struct Fresh {
    pub(crate) ids: MemIds,
    pub(crate) taken: HashSet<String>,
}

impl IdAlloc for Fresh {
    fn next(&mut self, kind: IdKind) -> String {
        loop {
            let id = self.ids.next(kind);
            if !self.taken.contains(&id) {
                return id;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_skips_ids_an_older_frame_still_holds() {
        let mut ids = Fresh {
            ids: MemIds::new(),
            taken: ["c1", "c2"].map(String::from).into(),
        };
        assert_eq!(ids.next(IdKind::Clip), "c3");
        assert_eq!(ids.next(IdKind::Clip), "c4");
    }
}
