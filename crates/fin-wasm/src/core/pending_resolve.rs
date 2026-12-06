//! The answers to the sent transaction (#321, arch D50, Task 4), for
//! [`crate::core::pending`]: its own record (the rest continue from their parts of the last
//! prediction when it predicted the record, else they are rebased past it) and its refusal
//! (the rest are rebased without it). The construction is described in
//! [`crate::core::pending_rebase`].
//!
//! Past its own record, the head's inverse in the frame is mirrored by that record whenever the
//! head applied there under the record's ids, whatever the record's ops (#599): a held or
//! mispredicted head's record is the same edit redone past the records, so what the rest do
//! inside its range, or to an edge it moved, is kept as the server's serial commit keeps it. A
//! genuinely different record (shifts of other sizes or another number of them, or the
//! `apply_in` fallback, mirrored only by equal ops) still drops what it removes (`REMOVED`).
//! Accepted degradation (fin-core's `Mapping`): an own record removing a range another author
//! moved since the frame drops a later tx whose position the move carried that range over
//! (`REMOVED` against the record), though the store commits it: a mirror recovers only what its
//! earlier step removed, not what its later one does.

use std::collections::BTreeMap;

use fin_core::rebase::{Step, steps_from};
use fin_core::{
    Applied, ApplyEnv, CommittedTx, CoreError, MemIds, Project, TextMeasurer, apply_committed,
    rebase_tx_env,
};
use serde_json::Value;

use crate::core::pending::{Event, Pending, wrong_state};
use crate::core::pending_names::{bindings_of, localize, ns, rename, replace};
use crate::core::pending_rebase::{Frame, apply_in, inverse_step, op_index, rebase_tail};
use crate::core::pending_refs::{Target, not_found};

/// Whether `predicted` (the concat's bindings `spec`, entry ordinal `ord`) is `real` once its
/// ids are the record's (`real_b`, keyed by the tx's own placeholders).
fn same_modulo_ids(
    predicted: &Project,
    spec: &BTreeMap<String, String>,
    ord: u64,
    real: &Project,
    real_b: &BTreeMap<String, String>,
) -> bool {
    let pairs: Vec<(String, &String)> = bindings_of(spec, ord)
        .into_iter()
        .filter_map(|(ph, id)| Some((id, real_b.get(&ph)?)))
        .collect();
    let renames: BTreeMap<&str, &str> = pairs
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    let (Ok(p), Ok(r)) = (serde_json::to_value(predicted), serde_json::to_value(real)) else {
        return false;
    };
    rename(p, &renames) == r
}

/// Whether a conflict `e` found past the answered head `head` follows from it (the drop's
/// `because`), judged by its first conflict (the one its message names; the error's whole
/// `details` when it lists none). Past a committed head (`real`, its record's ids): when that
/// conflict names the head (`againstTx`) or one of its entities. Past a refused one (`real`
/// `None`, the rest rebased as if it had never been): unless it is against another record, as
/// it is `REMOVED` against the head's inverse, or a conflict with the state with nothing else
/// to blame. A conflict with another author's record never follows from the head, nor, past a
/// committed head, one with the state there.
pub(crate) fn follows_from(
    e: &CoreError,
    head: &str,
    real: Option<&BTreeMap<String, String>>,
) -> bool {
    fn names(v: &Value, hit: &dyn Fn(&str) -> bool) -> bool {
        match v {
            Value::String(s) => hit(s),
            Value::Array(a) => a.iter().any(|x| names(x, hit)),
            Value::Object(m) => m.values().any(|x| names(x, hit)),
            _ => false,
        }
    }
    let first = e.details["conflicts"].get(0).unwrap_or(&e.details);
    let Some(real) = real else {
        return first["againstTx"].as_str().is_none_or(|t| t == head);
    };
    names(first, &|s| s == head || real.values().any(|id| id == s))
}

impl Pending {
    /// The server refused the sent tx `tx_id` with `error` (definitively): it is dropped with
    /// what names its entities, and the rest are rebased without it.
    pub fn reject(
        &mut self,
        tx_id: &str,
        error: CoreError,
        committed: &Project,
        rev: u64,
        m: Option<&dyn TextMeasurer>,
    ) -> Result<(), CoreError> {
        let i = self
            .find(tx_id)
            .ok_or_else(|| not_found(tx_id, None, "is not pending"))?;
        let e = &self.entries[i];
        if e.frozen.is_none() {
            return Err(wrong_state(tx_id, e.state, "a sent tx"));
        }
        let ord = e.ord;
        let from = self.events.len();
        self.events.push(Event::Dropped {
            tx_id: tx_id.to_string(),
            error,
            because: None,
        });
        self.drop_dependants(0);
        self.offer(ord, true);
        self.replace_head(committed, rev, None);
        self.exact = None;
        self.predict(committed, rev, m, 0);
        self.judge_seen(committed, rev, m, from);
        Ok(())
    }

    /// The head applied in the frame (its entities named by `named`, the concat's names, when
    /// given: its record's ids or its exact prediction's), and the steps from there past it:
    /// `[its form inverted; the records since the frame; extra]`. When the head applied under
    /// those ids, the step of its own txId (its record, or its exact prediction) mirrors the
    /// inverse whatever its ops (#599): it is the same edit, redone past the records, as the
    /// server's serial commit has it, so a later tx inside its range, or of an edge it moved, is
    /// not judged against it. Positions are recovered through the pair when the two have the
    /// same number of shifts, the paired ones of one size on the same track (fin-core's
    /// `Mapping::recover`); otherwise (a genuinely different record) one the inverse removed is
    /// still `REMOVED`. A head that applied only under fresh ids (the fallback) is
    /// mirrored only by a step holding the inverse's ops; a refused one (`named` `None`), never.
    pub(crate) fn past_head(
        &self,
        named: Option<&BTreeMap<String, String>>,
        extra: Option<Step>,
    ) -> Result<(Applied, Vec<Step>), CoreError> {
        let head = &self.entries[0];
        let frame = self.frame();
        let stx = head.tx(frame.rev, head.form.clone());
        let under_ids = named.and_then(|nb| apply_committed(&frame.project, &stx, nb).ok());
        let mirrored = under_ids.is_some();
        let a = match under_ids {
            Some(a) => a,
            None => apply_in(&frame.project, &stx, ApplyEnv::default())?,
        };
        let newer: Vec<&CommittedTx> = self.records.iter().filter(|c| c.rev > frame.rev).collect();
        let mut steps = vec![inverse_step(&stx, &a)?];
        let mut rest = steps_from(&newer)?;
        for s in &mut rest {
            s.mirror_of = s.mirror_of.map(|j| j + 1);
        }
        rest.extend(extra);
        let mut pair = named.is_some();
        for mut s in rest {
            if pair && s.tx_id == stx.tx_id && (mirrored || s.ops == steps[0].ops) {
                s.mirror_of = Some(0);
                pair = false;
            }
            steps.push(s);
        }
        Ok((a, steps))
    }

    /// Takes the head (the sent tx) out of the queue and rebases the rest onto `onto` (`rev`)
    /// over [`Pending::past_head`]; the frame moves to `onto`. `real`: its record's bindings
    /// when it was committed (its entities keep their real ids), `None` when it was refused. A
    /// head that does not apply in the frame (it never drew) is only taken out: the rest stay
    /// over the frame, the records since it to be rebased over.
    pub(crate) fn replace_head(
        &mut self,
        onto: &Project,
        rev: u64,
        real: Option<&BTreeMap<String, String>>,
    ) {
        let ord = self.entries[0].ord;
        let named: Option<BTreeMap<String, String>> =
            real.map(|b| b.iter().map(|(k, v)| (ns(ord, k), v.clone())).collect());
        loop {
            let n = self.entries.len();
            let Ok((a, steps)) = self.past_head(named.as_ref(), None) else {
                self.entries.remove(0);
                self.exact = None;
                self.prune();
                return;
            };
            let result = if n == 1 {
                Ok(Vec::new())
            } else {
                let (tail, offs) = self.concat(1..n, self.frame().rev);
                rebase_tail(&a.project, &tail, &steps, onto, ApplyEnv::default())
                    .map(|r| r.tx.ops)
                    .map_err(|e| {
                        let (t, off) = self.blame(1..n, &offs, op_index(&e));
                        (t, off, e, tail.tx_id.clone())
                    })
            };
            match result {
                Ok(ops) => {
                    if n > 1 {
                        self.set_forms(1, &ops);
                    }
                    self.entries.remove(0);
                    self.frame = Some(Frame {
                        project: onto.clone(),
                        rev,
                    });
                    self.exact = None;
                    self.prune();
                    return;
                }
                Err((t, off, e, concat_id)) => {
                    let tx_id = self.entries[t].tx_id.clone();
                    let head = &self.entries[0].tx_id;
                    let because = follows_from(&e, head, real).then(|| head.clone());
                    self.remove(t, Some((localize(e, &concat_id, &tx_id, off), because)));
                }
            }
        }
    }

    /// Every later entry naming an entity of entry `i` names its real id from `real` (the
    /// record's bindings) now.
    pub(crate) fn retarget_real(&mut self, i: usize, real: &BTreeMap<String, String>) {
        let (tx_id, ord) = (self.entries[i].tx_id.clone(), self.entries[i].ord);
        for e in &mut self.entries[i + 1..] {
            for r in &mut e.refs {
                if r.tx_id != tx_id {
                    continue;
                }
                let from = ns(ord, &r.placeholder);
                r.target = match real.get(&r.placeholder) {
                    Some(id) => {
                        replace(&mut e.form, &from, id);
                        if let Some(c) = &mut e.current {
                            replace(c, &from, id);
                        }
                        Target::Real
                    }
                    None => Target::Gone,
                };
            }
        }
    }

    /// The head's own record `c` arrived (the state was `before`, is `committed` at `rev`).
    pub(crate) fn resolve(
        &mut self,
        c: &CommittedTx,
        before: &Project,
        committed: &Project,
        rev: u64,
        m: Option<&dyn TextMeasurer>,
    ) {
        let sliced = self.entries.iter().all(|e| e.current.is_some())
            && self.head_predicts(c, before, committed, m);
        let tx_id = self.entries[0].tx_id.clone();
        self.remember(&tx_id, rev, &c.bindings);
        if sliced {
            // The rest continue from their parts of the prediction, over the record's state.
            for e in &mut self.entries[1..] {
                if let Some(ops) = e.current.take() {
                    e.form = ops;
                }
            }
            self.retarget_real(0, &c.bindings);
            self.entries.remove(0);
            self.frame = Some(Frame {
                project: committed.clone(),
                rev,
            });
            self.exact = None;
            self.records.clear();
            self.drop_unbound(&tx_id);
        } else {
            self.retarget_real(0, &c.bindings);
            self.drop_unbound(&tx_id);
            self.records.push(c.clone());
            self.replace_head(committed, rev, Some(&c.bindings));
        }
        self.predict(committed, rev, m, 0);
    }

    /// Drops each entry naming an entity the resolved `tx_id` did not bind (its record says
    /// otherwise than its prediction), `because` it.
    fn drop_unbound(&mut self, tx_id: &str) {
        let gone = |e: &crate::core::pending::Entry| {
            e.refs
                .iter()
                .find(|r| r.tx_id == tx_id && matches!(r.target, Target::Gone))
                .map(|r| not_found(&r.tx_id, Some(&r.placeholder), "binds no such placeholder"))
        };
        while let Some((k, error)) = self
            .entries
            .iter()
            .enumerate()
            .find_map(|(k, e)| Some((k, gone(e)?)))
        {
            self.remove(k, Some((error, Some(tx_id.to_string()))));
        }
    }

    /// Whether the head as drawn is `c`'s result (`committed`) modulo ids: its exact prediction
    /// when it is drawn as that (#599; the rest were written past it), else the head of the
    /// concat predicted alone from the frame over the records before `c`.
    pub(crate) fn head_predicts(
        &self,
        c: &CommittedTx,
        before: &Project,
        committed: &Project,
        m: Option<&dyn TextMeasurer>,
    ) -> bool {
        let ord = self.entries[0].ord;
        if let Some(x) = self.prediction()
            && self.head_is_exact()
        {
            let b = &x.applied.bindings;
            let spec = b.iter().map(|(k, v)| (ns(ord, k), v.clone())).collect();
            return same_modulo_ids(&x.applied.project, &spec, ord, committed, &c.bindings);
        }
        let (tx, _) = self.concat(0..1, self.frame().rev);
        let env = ApplyEnv::measuring(m);
        let frame = &self.frame().project;
        let applied = if self.moved() {
            rebase_tx_env(
                frame,
                before,
                &tx,
                &self.records,
                &mut MemIds::after(before),
                env,
            )
            .map(|r| r.applied)
        } else {
            apply_in(frame, &tx, env)
        };
        applied.is_ok_and(|a| same_modulo_ids(&a.project, &a.bindings, ord, committed, &c.bindings))
    }
}
