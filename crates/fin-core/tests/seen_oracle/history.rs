//! The histories [`super::mixed`] writes (#745): a [`Log`] with a shadow [`MemLog`] of the
//! same records, so that an undo (or redo) is planned as the store plans it
//! (`history::plan_undo`, `plan_redo`): its author's top unit's stored inverses, rebased over
//! the records since and applied at the head in an internal apply. Each author has a stack of
//! her own (in the shadow, `agent:<author>`: a person's would be the owner's, shared, arch
//! D44), so an undo takes back her own last record, or redoes it when that record is an undo.

use crate::common::memlog::MemLog;
use crate::common::moves::move_to;
use crate::common::*;
use crate::seen_support::*;
use fin_core::history::{StackKey, plan_redo, plan_undo};
use fin_core::{
    Applied, ApplyMode, CoreError, DeleteMode, InsertMode, ItemDelete, Link, Op, Project,
};

const BRANCH: &str = "main";

/// A [`Log`] and its shadow [`MemLog`] (module docs).
pub struct History {
    log: Log,
    mem: MemLog,
}

/// The shadow's author (and stack) for `author`'s records.
fn stack(author: &str) -> String {
    format!("agent:{author}")
}

impl History {
    pub fn new(base: &Project) -> History {
        History {
            log: Log::new(base.clone()),
            mem: MemLog::new(base.clone()),
        }
    }

    /// The history so far. Read only: a write past [`History::commit`] or [`History::undo`]
    /// would leave the shadow behind.
    pub fn log(&self) -> &Log {
        &self.log
    }

    pub fn into_log(self) -> Log {
        self.log
    }

    /// `author`'s edit `ops`, committed as [`Log::commit`] does.
    pub fn commit(&mut self, author: &str, tx_id: &str, ops: Vec<Op>) {
        self.log.commit(author, tx_id, ops);
        let c = self.log.records.last().unwrap();
        let applied = Applied {
            project: self.log.head().clone(),
            diff: c.diff.clone(),
            inverse: self.log.inverses.last().unwrap().clone(),
            bindings: c.bindings.clone(),
        };
        let tx = fin_core::Tx {
            author: stack(author),
            ..c.tx.clone()
        };
        self.mem.push(BRANCH, Link::Edit, tx, applied);
    }

    /// `author`'s own copy `ops` (#760): committed as her judged edit, then stored as a merge
    /// copy of it from another branch (no `seenRev`, `Link::Merge`, flagged in
    /// `Log::own_copies`, as the store finds its origin). The shadow keeps it as an edit, so
    /// her undo takes it back as her top unit.
    pub fn copy(&mut self, author: &str, tx_id: &str, ops: Vec<Op>) {
        self.commit(author, tx_id, ops);
        let c = self.log.records.last_mut().unwrap();
        c.tx.seen_rev = None;
        c.link = Some(Box::new(Link::Merge {
            merge_id: tx_id.into(),
            from: "side".into(),
            origin: format!("{tx_id}-origin"),
            source_at: None,
        }));
        *self.log.own_copies.last_mut().unwrap() = true;
    }

    /// The undo of `author`'s last own record `tx_id` names, planned and committed: a redo
    /// when that record is an undo, else an undo of her top unit (that record). `Err` with
    /// the planner's `CONFLICT` when it cannot carry the inverses to the head (nothing is
    /// committed); panics on any other error, or when she has no record.
    pub fn undo(&mut self, author: &str, tx_id: &str) -> Result<(), CoreError> {
        let own = self
            .log
            .records
            .iter()
            .rev()
            .find(|c| c.tx.author == author);
        let redo = matches!(
            own.expect("a record to undo").link.as_deref(),
            Some(Link::Undo { .. })
        );
        assert_eq!(
            self.mem.head_seq(BRANCH) as usize,
            self.log.records.len(),
            "{tx_id}: the shadow log holds the history's records"
        );
        let plan = if redo { plan_redo } else { plan_undo };
        let (who, mut ids) = (stack(author), self.log.ids.clone());
        let key = StackKey::Own(who.clone());
        let p = match plan(&self.mem, BRANCH, &key, &who, tx_id, &mut ids) {
            Ok(p) => p,
            Err(e) if e.code == "CONFLICT" => return Err(e),
            Err(e) => panic!("{tx_id}: the undo planner failed: {e:?}"),
        };
        self.log.ids = ids;
        let tx = fin_core::Tx {
            author: author.into(),
            ..p.intent.clone()
        };
        assert!(
            tx.seen_rev.is_none(),
            "{tx_id}: a planned record carries no seenRev"
        );
        self.log.push(tx, p.applied.clone(), Some(p.link.clone()));
        self.mem.push(BRANCH, p.link, p.intent, p.applied);
        Ok(())
    }
}

fn span(p: &Project, id: &str) -> (fin_core::Rational, fin_core::Rational) {
    let i = super::item_in(p, id).unwrap();
    (i.start, i.start.checked_add(i.duration).unwrap())
}

/// `raw` (an inverse) applied internally on `log`'s state at `rev`.
fn raw_at(log: &Log, rev: usize, raw: Vec<Op>) -> Result<Project, CoreError> {
    let p = &log.states[rev];
    let t = mine("alice", "raw", rev as u64, raw);
    fin_core::apply_tx_mode(p, &t, &mut fin_core::MemIds::after(p), ApplyMode::Internal)
        .map(|a| a.project)
}

/// c1 [0,10), c2 [10,20) on t1; alice moves c2 to 40.
fn moved_away() -> History {
    let mut h = History::new(&with_sourced(&[(10, 0), (10, 10)]));
    let away = move_to("c2", "t1", secs(40), InsertMode::Overwrite);
    h.commit("alice", "r0", vec![away]);
    h
}

/// Alice moves c2 away; bob (another author) ripple-deletes c1, closing [0,10); alice undoes
/// her move. Her raw inverse still applies after bob's delete, as `mixed` committed it before
/// #745, but puts c2 back at 10, behind a gap bob closed; the planned undo carries c2's old
/// place through bob's shift, to 0. Undone again, it is a redo: c2 back where the undo took
/// it from (40, at 30 after bob's shift).
#[test]
fn an_undo_that_applies_raw_is_planned_over_the_other_authors_records() {
    let mut h = moved_away();
    let delete = ItemDelete {
        item: "c1".into(),
        mode: DeleteMode::Ripple,
    };
    h.commit("bob", "r1", vec![delete.into()]);
    let raw = raw_at(&h.log, 2, h.log.inverses[0].clone()).unwrap();
    assert_eq!(span(&raw, "c2"), (secs(10), secs(20)));
    h.undo("alice", "u2").unwrap();
    assert_eq!(span(h.log.head(), "c2"), (secs(0), secs(10)));
    let undoes = Link::Undo {
        undoes: vec!["r0".into()],
    };
    assert_eq!(h.log.records[2].link.as_deref(), Some(&undoes));
    assert!(h.log.records[2].tx.seen_rev.is_none());
    h.undo("alice", "u3").unwrap();
    assert_eq!(span(h.log.head(), "c2"), (secs(30), secs(40)));
    let redoes = Link::Redo {
        redoes: "u2".into(),
    };
    assert_eq!(h.log.records[3].link.as_deref(), Some(&redoes));
}

/// Alice moves c2 away; bob ripple-inserts 5 s at 0, moving c1 to [5,15); alice undoes her
/// move. Her raw inverse no longer applies (c2 at 10 overlaps c1), so `mixed` dropped the
/// undo before #745; the planned one carries c2's place through bob's shift, to 15.
#[test]
fn an_undo_whose_raw_inverse_fails_is_planned_over_the_other_authors_records() {
    let mut h = moved_away();
    h.commit("bob", "r1", vec![ins("$x", 0, 5)]);
    let raw = raw_at(&h.log, 2, h.log.inverses[0].clone());
    assert_eq!(raw.unwrap_err().code, "CLIP_OVERLAP");
    h.undo("alice", "u2").unwrap();
    assert_eq!(span(h.log.head(), "c2"), (secs(15), secs(25)));
    assert_eq!(span(h.log.head(), "c1"), (secs(5), secs(15)));
}
