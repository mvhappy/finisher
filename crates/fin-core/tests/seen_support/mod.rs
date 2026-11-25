//! The seen-rev judgment's test harness (`rebase::seen`): a branch's records by several
//! authors, with the state after each, and a write judged over its window.
#![allow(dead_code)]

use crate::common::*;
use fin_core::rebase::{Conflict, Judge, Since, Window, rewind};
use fin_core::{
    Applied, ApplyMode, ChangeKind, CommittedTx, DeleteMode, Edge, EffectAdd, InsertMode, Interp,
    ItemBody, ItemDelete, ItemInsert, ItemTrim, KeyframeSet, Link, MemIds, Op, ParamSet,
    ParamValue, Project, Rational, TrimMode, Tx, apply_tx_mode,
};

/// A branch's records, the state after each (`states[rev]`) and each record's inverse. Ids are
/// allocated as a store does, never reused: an item removed and a new one never share an id.
pub struct Log {
    pub states: Vec<Project>,
    pub records: Vec<CommittedTx>,
    pub inverses: Vec<Vec<Op>>,
    pub ids: MemIds,
    /// Per record, whether it is a copy of its author's own judged edit (#760: the store's
    /// provenance fact, `Window::own_copies`).
    pub own_copies: Vec<bool>,
}

/// The mode a tx is applied in: internal when an op is (an undo's `track.restore`).
pub fn mode_of(t: &Tx) -> ApplyMode {
    if t.ops.iter().any(Op::is_internal) {
        ApplyMode::Internal
    } else {
        ApplyMode::Client
    }
}

impl Log {
    pub fn new(p: Project) -> Log {
        Log {
            ids: MemIds::after(&p),
            states: vec![p],
            records: Vec::new(),
            inverses: Vec::new(),
            own_copies: Vec::new(),
        }
    }

    pub fn head(&self) -> &Project {
        self.states.last().unwrap()
    }

    /// Commits `ops` by `author` at the head ([`mode_of`] them); panics when they do not
    /// apply.
    pub fn commit(&mut self, author: &str, tx_id: &str, ops: Vec<Op>) {
        let mode = mode_of(&mine(author, tx_id, 0, ops.clone()));
        self.commit_in(author, tx_id, ops, mode);
    }

    /// [`Log::commit`] in `mode`: an undo or redo is an internal apply, as the history plans
    /// it (#703, #729), whatever its ops. A record the judge checked carries `seenRev` (its
    /// base, as stored: only its presence is read, #746); an undo (`u…`) or an internal apply,
    /// which the judge never checks, carries none.
    pub fn commit_in(&mut self, author: &str, tx_id: &str, ops: Vec<Op>, mode: ApplyMode) {
        let rev = self.records.len() as u64 + 1;
        let p = self.states.last().unwrap();
        // Stored canonical, as a store does: time-form keys in their key form.
        let mut t = mine(author, tx_id, rev - 1, ops);
        let judged = mode == ApplyMode::Client && !tx_id.starts_with('u');
        t.seen_rev = judged.then_some(rev - 1);
        let t = fin_core::canonicalize(p, &t).unwrap_or(t);
        let a =
            apply_tx_mode(p, &t, &mut self.ids, mode).unwrap_or_else(|e| panic!("{tx_id}: {e}"));
        self.push(t, a, None);
    }

    /// Appends `t`, already applied at the head as `a` (a planned record: its ids allocated
    /// from [`Log::ids`]), with `link`.
    pub fn push(&mut self, t: Tx, a: Applied, link: Option<Link>) {
        self.records.push(CommittedTx {
            min_schema_version: None,
            rev: self.records.len() as u64 + 1,
            tx: t,
            diff: a.diff,
            bindings: a.bindings,
            link: link.map(Box::new),
        });
        self.inverses.push(a.inverse);
        self.states.push(a.project);
        self.own_copies.push(false);
    }

    /// The window of a write planned at `base` by an author who last read `seen`.
    pub fn window(&self, seen: u64, base: u64) -> Window<'_> {
        let (w, b) = (seen.min(base) as usize, base as usize);
        Window {
            base: &self.states[b],
            before: &self.records[w..b],
            after: &self.records[b..],
            mode: None,
            own_copies: &self.own_copies[w..],
        }
    }

    /// Alice's `ops`, planned at `base`, judged with `seen` ([`Log::judged`]).
    pub fn judge(&self, seen: u64, base: u64, ops: Vec<Op>) -> Option<Vec<Conflict>> {
        let t = mine("alice", "tx-mine", base, ops);
        let frame = &self.states[base as usize];
        let own = apply_tx_mode(frame, &t, &mut MemIds::after(frame), mode_of(&t))
            .unwrap()
            .diff;
        self.judged(&t, &own, &self.window(seen, base)).unwrap()
    }

    /// `t` (its diff at the base `own`) judged over `w` with [`Judge`], every state of the
    /// window rebuilt from the head with the records' inverses ([`rewind`]), each checked
    /// against the state the log holds.
    pub fn judged(
        &self,
        t: &Tx,
        own: &fin_core::Diff,
        w: &Window<'_>,
    ) -> Result<Option<Vec<Conflict>>, fin_core::CoreError> {
        let first = self.records.len() - w.before.len() - w.after.len();
        let inverses: Vec<&[Op]> = self.inverses[first..].iter().map(Vec::as_slice).collect();
        let mut judge = Judge::new(t, own, w)?;
        rewind(&t.tx_id, self.head(), &inverses, |i, before, after| {
            assert_eq!(
                (before, after),
                (&self.states[first + i], &self.states[first + i + 1]),
                "rewound states around record {i}"
            );
            judge.step(i, before, after)
        })?;
        Ok(judge.finish()?.map(|c| c.into_vec()))
    }
}

pub fn mine(author: &str, tx_id: &str, base: u64, ops: Vec<Op>) -> Tx {
    let mut t = tx(ops);
    t.tx_id = tx_id.into();
    t.author = author.into();
    t.base_rev = base;
    t
}

/// The one conflict of `all`: its op, reason and the record it names.
pub fn one(all: Option<Vec<Conflict>>) -> (usize, String, Option<String>) {
    let all = all.expect("a conflict");
    assert_eq!(all.len(), 1, "{all:?}");
    let c = &all[0];
    (c.op_index, c.reason.clone(), c.against_tx.clone())
}

pub fn since(c: &Conflict) -> Since {
    let d = c.details.as_ref().expect("details");
    serde_json::from_value(d["since"].clone()).unwrap()
}

/// The one conflict of `all`, as [`one`] with `reason` and record `rec`, and the ids and kinds
/// its `since.changes` name.
pub fn named(all: Option<Vec<Conflict>>, reason: &str, rec: &str) -> Vec<(String, ChangeKind)> {
    let c = all.clone().expect("a conflict")[0].clone();
    assert_eq!(one(all), (0, reason.into(), Some(rec.into())));
    since(&c)
        .changes
        .into_iter()
        .map(|ch| (ch.id, ch.change))
        .collect()
}

pub fn overwrite(id: &str, at: i64, len: i64) -> Op {
    ItemInsert {
        id: id.into(),
        track: "t1".into(),
        at: secs(at),
        duration: secs(len),
        mode: InsertMode::Overwrite,
        body: ItemBody::Clip {
            asset: "a1".into(),
            source_in: Rational::zero(),
            speed: secs(1),
        },
    }
    .into()
}

pub fn ins(id: &str, at: i64, len: i64) -> Op {
    insert(id, "t1", secs(at), "a1", Rational::zero(), secs(len))
}

pub fn opacity(item: &str, v: f64) -> Op {
    ParamSet {
        item: item.into(),
        path: "opacity".into(),
        value: Some(ParamValue::Number(v)),
    }
    .into()
}

pub fn lift(item: &str) -> Op {
    ItemDelete {
        item: item.into(),
        mode: DeleteMode::Lift,
    }
    .into()
}

pub fn strict_trim(item: &str, edge: Edge, by: i64) -> Op {
    ItemTrim {
        item: item.into(),
        edge,
        delta: secs(by),
        mode: TrimMode::Overwrite,
        alone: false,
    }
    .into()
}

pub const RADIUS: &str = "effects.fx1.radius";

pub fn blur(item: &str, id: &str) -> Op {
    EffectAdd {
        item: item.into(),
        id: id.into(),
        kind: "blur".into(),
        at: None,
        params: Default::default(),
    }
    .into()
}

/// c1 [0,10) from source 10 with blur `fx1`, c2 [10,20); `keys`: radius keys at these
/// item-relative times.
pub fn with_fx(keys: &[i64]) -> Project {
    let mut ops: Vec<Op> = vec![blur("c1", "$b")];
    ops.extend(keys.iter().map(|at| key("c1", RADIUS, secs(*at), 1.0)));
    apply(&with_sourced(&[(10, 10), (10, 0)]), ops).project
}

pub fn key(item: &str, path: &str, at: Rational, v: f64) -> Op {
    KeyframeSet::timed(item, path, at, ParamValue::Number(v), Interp::Linear).into()
}
