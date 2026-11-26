//! The seen-rev commutation oracle (`seen_rev_props`): a write the judgment passes, applied
//! below the window's records of another author, then those records replayed, gives the base
//! side ([`commutes`]); what it excuses, each counted ([`Case`]).
#![allow(dead_code)]

mod cases;
mod cases_723;
mod cases_726;
mod cases_746;
mod cases_753;
mod cases_760;
mod cases_767;
mod cases_789;
mod cases_seed96;
mod closes;
mod history;
mod reads;
mod ripple;

pub use history::History;

use crate::common::gen4c::{G, World};
use crate::seen_support::*;
use fin_core::{MemIds, Op, Project, Rational, apply_tx_mode, rebase_tx};
use proptest::prelude::*;

// ---- the commutation oracle ----

/// What one case of [`a_passed_write_commutes_with_the_window`] came to.
#[derive(Debug)]
pub enum Case {
    /// Nothing to judge (no record, no op of ours that applies).
    Skipped,
    /// Refused: by the judgment, or by the identity rule after the base.
    Refused,
    /// Passed, and only commutes modulo an append its position is at or past the end of.
    Appended,
    /// Passed, and checked to commute.
    Checked,
    /// Passed; the sides differ only in the default names of new tracks or timelines, which
    /// count the list they join.
    Renamed,
    /// Passed; a record of bob's that changed nothing ours changes no longer runs after ours.
    Depends,
    /// Passed; the sides differ in list order only, after a record of bob's that names an
    /// absolute index was replayed unrebased.
    Reindexed,
    /// Passed; ours does not apply where its author read, only after bob's records.
    Enabled,
    /// Passed; the two sides differ only on bob's own new entities, copies of what ours
    /// changes.
    Copied,
    /// Passed; ours ripples where bob's records cannot be carried through its ripples, and the
    /// sides differ: a linked move of ours a shift of his meets, a linked move of his whose
    /// members ours' ripples move unequally, a place of his strictly inside a range ours
    /// removed (`ripple::carried`), or ours not applying below his record, or his not
    /// re-applying after it. Never for a write that closes a range, which is checked exactly
    /// (`closes`).
    Rippled,
    /// Passed; ours closes a range and a linked move of bob's met its shifts (its place on the
    /// closed track, or the item's own place there): its other members move by a delta ours
    /// changed, which one op cannot carry, so the sides differ only on the tracks they are on
    /// (`closes::mapped`).
    LinkedMapped,
    /// Passed; a record of bob's, replayed after ours, moved an edge of an entity ours made (a
    /// slide moving the edge of its new neighbour), which did not exist when he wrote it: the
    /// sides differ only on the entities so met (#635, #702).
    Met,
}

/// A history of alice's and bob's records (`alice[i]`: whose), each record whose `undo[i]` is
/// set being the undo of its author's previous record (a put-back), or its redo when that
/// record is an undo. An undo is planned as the history plans it ([`History::undo`],
/// `history::plan_undo`, #745): her inverses rebased over the other author's records since,
/// in an internal apply (#703), so they may name a slide's sides, an item's own restore,
/// which a client's write may not (#729). When the planner refuses it (`CONFLICT`), counted
/// ([`take_undos`]), the author writes `gs[i]` instead; it panics when the planner refuses
/// an undo of the head record.
pub fn mixed(base: &Project, gs: &[G], alice: &[bool], undo: &[bool]) -> Log {
    mixed_with(base, gs, alice, undo, &[false])
}

/// [`mixed`], with each record of alice's whose `copy[i]` is set (and that is no undo)
/// committed as her own copy (#760, [`History::copy`]): a merge of her own judged edit from
/// another branch, which carries no `seenRev` and is flagged `Log::own_copies`.
pub fn mixed_with(base: &Project, gs: &[G], alice: &[bool], undo: &[bool], copy: &[bool]) -> Log {
    let mut h = History::new(base);
    for (i, g) in gs.iter().enumerate() {
        let author = if alice[i % alice.len()] {
            "alice"
        } else {
            "bob"
        };
        let state = h.log().head().clone();
        let own = h.log().records.iter().rposition(|c| c.tx.author == author);
        if let (true, Some(r)) = (undo[i % undo.len()], own) {
            match h.undo(author, &format!("u{i}")) {
                Ok(()) => {
                    count_undo(h.log(), &state, r);
                    continue;
                }
                Err(e) if r + 1 == h.log().records.len() => {
                    panic!("u{i}: the planner refuses the undo of the head record r{r}: {e:?}")
                }
                Err(_) => bump(&UNDO_REFUSED),
            }
        }
        let mut w = World::new(&state, MemIds::after(&state), true);
        let Some(op) = w.realise(g) else { continue };
        let op = w.resolved(&op);
        let t = mine(author, "probe", 0, vec![op.clone()]);
        if apply_tx_mode(&state, &t, &mut MemIds::after(&state), mode_of(&t)).is_err() {
            continue;
        }
        if author == "alice" && copy[i % copy.len()] {
            h.copy(author, &format!("m{i}"), vec![op]);
            bump(&OWN_COPIES);
        } else {
            h.commit(author, &format!("r{i}"), vec![op]);
        }
    }
    h.into_log()
}

/// How [`mixed`]'s undos came out on this thread since the last [`take_undos`].
#[derive(Debug, Default, Clone, Copy)]
pub struct Undos {
    /// Committed (planned, internal applies).
    pub committed: usize,
    /// Committed, though an apply in [`mode_of`] their ops (a client's, unless an op is
    /// internal) refuses them: before #729 `mixed` wrote another record in their place.
    pub client_refused: usize,
    /// Committed undos (or redos) of a slide: their inverse a slide naming its sides.
    pub slides: usize,
    /// Not committed: the planner refused them (`CONFLICT`: an inverse it cannot carry over
    /// the other author's records since), and the author wrote another record instead.
    pub refused: usize,
    /// Committed over records of the other author since: planned over them.
    pub over: usize,
    /// Committed with ops other than the raw inverse: the planner rebased them (#745); before
    /// #745 `mixed` committed the raw inverse, or dropped it when it did not apply.
    pub rebased: usize,
    /// Alice's own copies committed ([`mixed_with`], #760).
    pub copies: usize,
}

/// Counts the undo just committed at the head of `log` (`state`: the head before it), of
/// own record `r`.
fn count_undo(log: &Log, state: &Project, r: usize) {
    let c = log.records.last().unwrap();
    bump(&UNDO_COMMITTED);
    if apply_tx_mode(state, &c.tx, &mut MemIds::after(state), mode_of(&c.tx)).is_err() {
        bump(&UNDO_CLIENT_REFUSED);
    }
    if c.tx.ops.iter().any(|op| matches!(op, Op::ItemSlide(_))) {
        bump(&UNDO_SLIDES);
    }
    if r + 2 < log.records.len() {
        bump(&UNDO_OVER);
    }
    if c.tx.ops != log.inverses[r] {
        bump(&UNDO_REBASED);
    }
}

/// [`mixed`]'s undos on this thread since the last call.
pub fn take_undos() -> Undos {
    let take = |c: &'static std::thread::LocalKey<std::cell::Cell<usize>>| c.with(|x| x.replace(0));
    Undos {
        committed: take(&UNDO_COMMITTED),
        client_refused: take(&UNDO_CLIENT_REFUSED),
        slides: take(&UNDO_SLIDES),
        refused: take(&UNDO_REFUSED),
        over: take(&UNDO_OVER),
        rebased: take(&UNDO_REBASED),
        copies: take(&OWN_COPIES),
    }
}

/// Whether record `c` is an undo of [`mixed`]'s (or a redo) whose inverse is a slide.
pub fn undoes_a_slide(c: &fin_core::CommittedTx) -> bool {
    c.tx.tx_id.starts_with('u') && c.tx.ops.iter().any(|op| matches!(op, Op::ItemSlide(_)))
}

/// The tracks and times `op` places at.
pub fn placed(op: &Op) -> Option<(String, Rational)> {
    match op {
        Op::ItemInsert(i) => Some((i.track.clone(), i.at)),
        Op::ItemMove(m) => Some((m.track.clone(), m.at)),
        _ => None,
    }
}

/// The places `op` puts items at in `frame` (the state it applies to), each with whether it
/// is a linked move's: an insert's or move's own, and a linked move's other members', each on
/// its own track, moved by the named item's delta.
pub fn placements(frame: &Project, op: &Op) -> Vec<(String, Rational, bool)> {
    let Some((track, at)) = placed(op) else {
        return Vec::new();
    };
    let mut out = vec![(track, at, false)];
    if let Op::ItemMove(m) = op
        && let Some(item) = item_in(frame, &m.item)
        && let Some(group) = &item.common.link
    {
        out[0].2 = true;
        for t in frame.timelines.iter().flat_map(|tl| &tl.tracks) {
            for i in t.items.iter().filter(|i| i.id != item.id) {
                if i.common.link.as_ref() == Some(group)
                    && let Ok(p) =
                        m.at.checked_sub(item.start)
                            .and_then(|d| i.start.checked_add(d))
                {
                    out.push((t.id.clone(), p, true));
                }
            }
        }
    }
    out
}

/// Whether shift `s` (of bob's) is at or before place `p` on `track`: it starts there, or, a
/// removal, the range it closed does (`from + by`), so reading `p` back through it would move
/// it.
fn shift_under(s: &fin_core::Shift, track: &str, p: Rational) -> bool {
    s.track == track && s.from.checked_add(s.by).map_or(s.from, |e| e.min(s.from)) <= p
}

/// Whether an op whose `places` are these ([`placements`], in the base frame:
/// `ripple::based`) moves a linked item and a shift of bob's (one of `shifted`, his replayed
/// records') is under one of them ([`shift_under`]): its
/// members move by the named item's delta, so one op cannot put each back below his ripples.
/// Only such a move is not read back and keeps the oracle's excuses for it; one no shift of
/// his meets is read as any other op (#702).
pub fn shifted_linked(places: &[(String, Rational, bool)], shifted: &[fin_core::Shift]) -> bool {
    places.first().is_some_and(|x| x.2)
        && places
            .iter()
            .any(|(t, p, _)| shifted.iter().any(|s| shift_under(s, t, *p)))
}

/// Whether `op` moves a linked item of `frame`.
fn linked_move(frame: &Project, op: &Op) -> bool {
    placements(frame, op).first().is_some_and(|x| x.2)
}

/// One record's `shifts` on `track`, latest first, less each pair of consecutive ones whose
/// second re-inserts exactly the range the first closed (a removal and put-back, in one op or
/// over an undo's two): together they move no place, as the judge reads them
/// (`seen_pos::read_back`, #723).
pub fn read_back<'s>(shifts: &'s [fin_core::Shift], track: &str) -> Vec<&'s fin_core::Shift> {
    let on: Vec<&fin_core::Shift> = shifts.iter().filter(|s| s.track == track).collect();
    let put_back = |q: &fin_core::Shift, s: &fin_core::Shift| {
        q.by.is_negative()
            && q.by.checked_neg().ok() == Some(s.by)
            && q.from.checked_add(q.by).ok() == Some(s.from)
    };
    let mut out = Vec::with_capacity(on.len());
    let mut i = on.len();
    while i > 0 {
        if i > 1 && put_back(on[i - 2], on[i - 1]) {
            i -= 2;
            continue;
        }
        i -= 1;
        out.push(on[i]);
    }
    out
}

/// Whether record `rev` only appended to `track` and `p` is at or past the end it made.
pub fn appended_under(log: &Log, rev: usize, track: &str, p: Rational) -> bool {
    let find = |q: &Project| {
        q.timelines
            .iter()
            .flat_map(|tl| &tl.tracks)
            .find(|t| t.id == track)
            .cloned()
    };
    let (Some(tb), Some(ta)) = (find(&log.states[rev - 1]), find(&log.states[rev])) else {
        return false;
    };
    let end = |t: &fin_core::Track| {
        t.items
            .iter()
            .filter_map(|i| i.end().ok())
            .max()
            .unwrap_or_else(Rational::zero)
    };
    let new: Vec<_> = ta
        .items
        .iter()
        .filter(|x| !tb.items.iter().any(|i| i.id == x.id))
        .collect();
    tb.items.iter().all(|i| ta.items.contains(i))
        && !new.is_empty()
        && new.iter().all(|x| x.start >= end(&tb))
        && p >= end(&ta)
}

/// What one failed commutation check says, first: the canary looks for it.
pub const ORACLE: &str = "a passed write does not commute with its window";

/// What ours' footprint names (`fin_core::rebase::footprint`, per op): what it writes
/// (removes, touches, puts back whole, makes under a literal id), what it only uses, and the
/// tracks it is on. Ours' new entities left out: placeholders, and the ids they were given
/// (`own.bindings`), which may be an id a record of bob's freed before the base (the test's
/// `MemIds::after(frame)` reuses one), a different entity.
#[derive(Default)]
pub struct Names {
    pub writes: Vec<String>,
    pub uses: Vec<String>,
    pub tracks: Vec<String>,
}

impl Names {
    pub fn of(t: &fin_core::Tx, own: &fin_core::Applied) -> Names {
        let fresh = |x: &String| own.bindings.values().any(|b| b == x);
        let diffs = fin_core::rebase::split_diff(&t.ops, &own.diff).expect("ours' own diff splits");
        let mut n = Names::default();
        let add = |v: &mut Vec<String>, x: &String| {
            if !x.starts_with('$') && !fresh(x) && !v.contains(x) {
                v.push(x.clone());
            }
        };
        for (op, d) in t.ops.iter().zip(&diffs) {
            let fp = fin_core::rebase::footprint(op, d);
            let writes = fp
                .removes
                .iter()
                .chain(fp.touches.iter().map(|(x, _)| x))
                .chain(&fp.overwrites)
                .chain(&fp.creates);
            for x in writes {
                add(&mut n.writes, x);
            }
            for x in &fp.uses {
                add(&mut n.uses, x);
            }
            for x in &fp.tracks {
                add(&mut n.tracks, x);
            }
        }
        n
    }

    /// Whether change `ch` (of bob's) meets what ours writes: an entity ours' footprint
    /// writes. Not by container (the track or item a change is in): a record of bob's that
    /// fails after ours because ours took away an entity of his (in the way of ours' removal
    /// or overwrite until he moved or removed it) also changes its neighbours, which ours
    /// does not write (#608: four such false failures, and no mutation the container rule
    /// caught).
    pub fn met(&self, ch: &fin_core::Change) -> bool {
        self.writes.contains(&ch.id)
    }

    pub fn all(&self) -> impl Iterator<Item = &String> {
        self.writes.iter().chain(&self.uses).chain(&self.tracks)
    }
}

/// The items record `r` restores whole (`item.restore`) that are the same before and after
/// it.
pub fn put_back_as_was(log: &Log, r: usize) -> Vec<String> {
    let item = |p: &Project, id: &str| {
        p.timelines
            .iter()
            .flat_map(|tl| &tl.tracks)
            .flat_map(|t| t.items.iter().map(move |i| (&t.id, i)))
            .find(|(_, i)| i.id == id)
            .map(|(t, i)| (t.clone(), i.clone()))
    };
    log.records[r]
        .tx
        .ops
        .iter()
        .filter_map(|op| match op {
            Op::ItemRestore(x) => Some(x.item.id.clone()),
            _ => None,
        })
        .filter(|id| {
            let was = item(&log.states[r], id);
            was.is_some() && was == item(&log.states[r + 1], id)
        })
        .collect()
}

/// `p` without the entities `ids` (bob's creations of the window).
pub fn strip(p: &Project, ids: &[String]) -> Project {
    let mut p = p.clone();
    let gone = |id: &String| ids.contains(id);
    p.styles.retain(|k, _| !gone(k));
    p.assets.retain(|k, _| !gone(k));
    p.bins.retain(|k, _| !gone(k));
    for tl in &mut p.timelines {
        tl.markers.retain(|m| !gone(&m.id));
        for t in &mut tl.tracks {
            t.items.retain(|i| !gone(&i.id));
            t.transitions.retain(|x| !gone(&x.id));
        }
    }
    p
}

/// Record `c`, as stored, replayed on `p` (`apply_committed`: its intent and bindings), its
/// put-backs of the items `as_was` names ([`put_back_as_was`]) taking each item, and the track
/// it is on, as `p` holds them: replayed after ours, his snapshot would put back what ours
/// changed on the item (a move to another track included), which in the real order comes
/// after it (#608, #702). The pair itself stays (removing an item can dissolve its neighbours'
/// link group, which his put-back rebuilds), and what his other ops and records did to the
/// item is compared (#635). Its mode stays his: a pair removes and puts back on one track.
pub fn replay(
    p: &Project,
    c: &fin_core::CommittedTx,
    as_was: &[String],
) -> Option<fin_core::Applied> {
    let mut tx = c.tx.clone();
    for op in &mut tx.ops {
        if let Op::ItemRestore(r) = op
            && as_was.contains(&r.item.id)
            && let Some((track, now)) = item_on(p, &r.item.id)
        {
            (r.track, r.item) = (track, now);
        }
    }
    fin_core::apply_committed(p, &tx, &c.bindings).ok()
}

/// Item `id` in `p`.
pub fn item_in(p: &Project, id: &str) -> Option<fin_core::Item> {
    item_on(p, id).map(|(_, i)| i)
}

/// Item `id` in `p`, with the track it is on.
pub fn item_on(p: &Project, id: &str) -> Option<(String, fin_core::Item)> {
    p.timelines
        .iter()
        .flat_map(|tl| &tl.tracks)
        .flat_map(|t| t.items.iter().map(move |i| (t, i)))
        .find(|(_, i)| i.id == id)
        .map(|(t, i)| (t.id.clone(), i.clone()))
}

thread_local! {
    static GATED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static HOISTED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static LINKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static CLOSED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static CARRIED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static UNDO_COMMITTED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static UNDO_CLIENT_REFUSED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static UNDO_SLIDES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static UNDO_REFUSED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static UNDO_OVER: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static UNDO_REBASED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static OWN_COPIES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static COMPARED: std::cell::RefCell<Vec<usize>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The records of the window the last case on this thread compared ours with: bob's records it
/// replayed and, when hoisted, alice's records it applied below them. Empty unless the case
/// got that far; not alice's transparent runs nor records after the base.
pub fn take_compared() -> Vec<usize> {
    COMPARED.with(|c| std::mem::take(&mut *c.borrow_mut()))
}

fn bump(c: &'static std::thread::LocalKey<std::cell::Cell<usize>>) {
    c.with(|g| g.set(g.get() + 1));
}

/// How many cases on this thread, since the last call, [`hoisted`] left unhoisted for want of
/// [`passes_at_seen`] alone.
pub fn take_gated() -> usize {
    GATED.with(|g| g.replace(0))
}

/// How many cases on this thread, since the last call, [`hoisted`] hoisted.
pub fn take_hoisted() -> usize {
    HOISTED.with(|g| g.replace(0))
}

/// How many cases on this thread, since the last call, compared a write closing a range,
/// checked exactly (`closes`), with a record of bob's replayed.
pub fn take_closed() -> usize {
    CLOSED.with(|c| c.replace(0))
}

/// How many cases on this thread, since the last call, sent a linked move the judge and the
/// identity rule passed and compared it with a record of bob's replayed (not skipped, #721).
pub fn take_linked() -> usize {
    LINKED.with(|g| g.replace(0))
}

/// How many cases on this thread, since the last call, checked a write of ours that ripples
/// equal with a record of bob's whose places its ripples moved (`ripple::carried`, #726).
pub fn take_carried() -> usize {
    CARRIED.with(|g| g.replace(0))
}

/// Whether record `c` is one the real system never judges (#703): an undo (`mixed`'s `u{i}`)
/// or an internal apply, which [`Log::commit_in`] stores without `seenRev` (#746).
fn unjudged(c: &fin_core::CommittedTx) -> bool {
    c.tx.seen_rev.is_none()
}

/// Whether alice's record `r` passes the judge at `seen`: judged as her write planned at its
/// own base (rev `r`), over `(seen, r]` of the log cut at it. A judged write of hers that does
/// not could not have been committed from that cursor, so that history is not hers to hoist
/// (#702). An undo or internal apply is never judged ([`unjudged`], #703): it passes.
fn passes_at_seen(log: &Log, seen: usize, r: usize) -> Result<bool, TestCaseError> {
    if unjudged(&log.records[r]) {
        return Ok(true);
    }
    let cut = Log {
        states: log.states[..=r].to_vec(),
        records: log.records[..r].to_vec(),
        inverses: log.inverses[..r].to_vec(),
        ids: MemIds::after(&log.states[r]),
        own_copies: log.own_copies[..r].to_vec(),
    };
    let c = &log.records[r];
    let w = cut.window(seen as u64, r as u64);
    let got = cut.judged(&c.tx, &c.diff, &w);
    prop_assert!(got.is_ok(), "{got:?}");
    Ok(got.unwrap().is_none())
}

/// What [`hoisted`] gives: the start state and the shifts of bob's records replayed on it.
type Hoisted = Option<(Project, Vec<Vec<fin_core::Shift>>)>;

/// The state at `seen` with alice's records `mine` replayed on it, and the shifts of bob's
/// records `theirs` replayed after them, when the two commute (hers then his give the base)
/// and each of hers passes the judge at `seen` ([`passes_at_seen`]; else counted,
/// [`take_gated`]); each hoist counted ([`take_hoisted`]). `None` when she has no such
/// record, they do not commute, or one of hers does not pass.
fn hoisted(
    log: &Log,
    (seen, base): (usize, usize),
    mine: &[usize],
    theirs: &[usize],
) -> Result<Hoisted, TestCaseError> {
    if mine.is_empty() || theirs.is_empty() {
        return Ok(None);
    }
    let mut p = log.states[seen].clone();
    for &r in mine {
        let c = &log.records[r];
        let Ok(a) = fin_core::apply_committed(&p, &c.tx, &c.bindings) else {
            return Ok(None);
        };
        p = a.project;
    }
    let (start, mut shifts) = (p.clone(), Vec::new());
    for &r in theirs {
        let c = &log.records[r];
        let Ok(a) = fin_core::apply_committed(&p, &c.tx, &c.bindings) else {
            return Ok(None);
        };
        shifts.push(a.diff.shifts);
        p = a.project;
    }
    if p != log.states[base] {
        return Ok(None);
    }
    for &r in mine {
        if !passes_at_seen(log, seen, r)? {
            bump(&GATED);
            return Ok(None);
        }
    }
    bump(&HOISTED);
    Ok(Some((start, shifts)))
}

/// One case: the history, a window `(seen, head]` with the write planned at `base` (alice's
/// `ours`, internal ops and put-backs included). A write the judgment and the identity rule
/// pass commutes with bob's records before the base: applied above alice's last own record
/// there (her runs of records that left the state as they found it, a write and its undo,
/// are transparent and skipped), then bob's records replayed, it gives the base with it
/// applied, on the same ids. Escapes, each counted: an append, only when the two sides
/// differ on nothing but the track a record of bob's appended to at or before our position;
/// bob's own new entities copying what ours changes; a ripple of ours that bob's records
/// cannot be carried through (`ripple::carried`; a ripple they can is checked exactly). After the base the write is the engine's: applied at the
/// head with the ops sent (the identity rule), after what was written there.
pub fn commutes(
    log: &Log,
    (seen, base): (usize, usize),
    ours: &[G],
) -> Result<Case, TestCaseError> {
    let frame = &log.states[base];
    let mut world = World::new(frame, MemIds::after(frame), true);
    commutes_ops(log, (seen, base), world.run(ours))
}

/// [`commutes`] for alice's `ops`, as planned at `base`.
pub fn commutes_ops(
    log: &Log,
    window: (usize, usize),
    ops: Vec<Op>,
) -> Result<Case, TestCaseError> {
    check(log, window, ops, true)
}

/// [`commutes_ops`] as if the judgment passed the write: what the oracle says of a write the
/// judge refuses, were a mutation of it to pass the write.
pub fn passed_commutes(
    log: &Log,
    window: (usize, usize),
    ops: Vec<Op>,
) -> Result<Case, TestCaseError> {
    check(log, window, ops, false)
}

fn check(
    log: &Log,
    (seen, base): (usize, usize),
    ops: Vec<Op>,
    judge: bool,
) -> Result<Case, TestCaseError> {
    COMPARED.with(|c| c.borrow_mut().clear());
    let (frame, head) = (&log.states[base], log.head());
    if ops.is_empty() {
        return Ok(Case::Skipped);
    }
    let t = mine("alice", "tx-mine", base as u64, ops);
    let mode = mode_of(&t);
    let Ok(own) = apply_tx_mode(frame, &t, &mut MemIds::after(frame), mode) else {
        return Ok(Case::Skipped);
    };
    if judge {
        let got = log.judged(&t, &own.diff, &log.window(seen as u64, base as u64));
        prop_assert!(got.is_ok(), "{got:?}");
        if got.unwrap().is_some() {
            return Ok(Case::Refused);
        }
    }
    let sent = fin_core::canonicalize(frame, &t).unwrap();
    let names = Names::of(&t, &own);
    let exact = closes::exact(&sent.ops, &own.diff.shifts);
    let after = &log.records[base..];
    if !after.is_empty() {
        let Ok(rb) = rebase_tx(frame, head, &t, &log.records, &mut MemIds::after(head)) else {
            return Ok(Case::Refused);
        };
        if fin_core::rebase::remap_conflict(&t.tx_id, &sent.ops, &rb.tx.ops, after).is_some() {
            return Ok(Case::Refused);
        }
    }
    // The same ids on both sides: allocated after every state of the log.
    let mut union = head.clone();
    for p in &log.states {
        union.timelines.extend(p.timelines.iter().cloned());
        union.assets.extend(p.assets.clone());
        union.bins.extend(p.bins.clone());
        union.styles.extend(p.styles.clone());
    }
    let apply_at = |p: &Project, t: &fin_core::Tx| {
        apply_tx_mode(p, t, &mut MemIds::after(&union), mode)
            .ok()
            .map(|a| a.project)
    };
    // Which records of `(from, base]` to replay: bob's, but none that left the state as it
    // was; alice's runs that did are transparent, any other record of hers moves `from` up.
    // `mine`: those other records of hers; `all`: bob's since `seen`.
    let (mut from, mut replayed) = (seen, Vec::new());
    let (mut mine, mut all) = (Vec::new(), Vec::new());
    let mut i = seen;
    while i < base {
        let c = &log.records[i];
        if c.tx.author == "alice" {
            let mut j = i;
            while j + 1 < base && log.records[j + 1].tx.author == "alice" {
                j += 1;
            }
            match (i..=j).rev().find(|&k| log.states[i] == log.states[k + 1]) {
                Some(k) => i = k + 1,
                None => {
                    mine.extend(i..=j);
                    from = j + 1;
                    replayed.clear();
                    i = j + 1;
                }
            }
            continue;
        }
        if log.states[i] != log.states[i + 1] {
            replayed.push(i);
            all.push(i);
        }
        i += 1;
    }
    // Her records moved first, below bob's, when they commute with his and each passes the
    // judge at `seen`: then his records below hers are judged too (the judge reads ours'
    // places back through her shifts, `seen_pos::back`), with ours applied right above hers
    // (#635, #702).
    let (start, shifts) = match hoisted(log, (seen, base), &mine, &all)? {
        Some((start, shifts)) => {
            replayed = all;
            COMPARED.with(|c| c.borrow_mut().extend(&mine));
            (start, shifts)
        }
        None => {
            let shifts = replayed
                .iter()
                .map(|&r| log.records[r].diff.shifts.clone())
                .collect();
            (log.states[from].clone(), shifts)
        }
    };
    if replayed.is_empty() {
        return Ok(Case::Skipped);
    }
    COMPARED.with(|c| c.borrow_mut().extend(&replayed));
    if exact {
        bump(&CLOSED);
    }
    // Counted only when compared: a skipped one checks nothing (#721).
    if sent.ops.iter().any(|op| linked_move(frame, op)) {
        bump(&LINKED);
    }
    let right = apply_at(frame, &sent);
    // Bob's replayed records' shifts, as replayed here and as recorded.
    let shifted: Vec<fin_core::Shift> = shifts
        .iter()
        .chain(replayed.iter().map(|&r| &log.records[r].diff.shifts))
        .flatten()
        .cloned()
        .collect();
    // Ours where its author placed it, read back below bob's ripples (`ripple::below`).
    let steps = ripple::steps(&t, &own.diff);
    let ours = (&sent, steps.as_slice());
    // Ours' places in the base frame (`ripple::based`): an op's own is after ours' earlier
    // ops, each read back on its own track. Whether a linked move of ours meets a shift of
    // bob's is read there.
    let based = ripple::based(frame, &sent, &steps, (mode, &union));
    let below = apply_tx_mode(
        &start,
        &ripple::below(&start, frame, ours, &shifts, (mode, &union)),
        &mut MemIds::after(&union),
        mode,
    );
    // Read back below bob's records, an overwrite of ours would split an item: what alice
    // read at its place is not what is there (the judge reads the items a place covers). Not
    // a linked move's that a shift of bob's meets, whose place is not read back
    // (`ripple::below`). Only this refusal: it is the one that reads a place against what lies
    // there. Every other one the runs meet below bob's records (#702, 20 seeds x 4096: an
    // asset, font or style in use, a track or bin not empty, the last timeline) refuses a
    // removal of ours his records enabled by taking a use away: `Enabled`, counted below.
    let splits = below
        .as_ref()
        .is_err_and(|e| e.code == "OVERWRITE_SPLITS_ITEM")
        && !based.iter().any(|ps| shifted_linked(ps, &shifted));
    prop_assert!(
        !splits,
        "{ORACLE}: ours splits an item below bob's records: {:?}\nT {:?}",
        below.as_ref().err(),
        sent.ops
    );
    // The ids ours' new entities take below bob's records (the same at the base: both sides
    // allocate after `union`).
    let ours_new: Vec<String> = below
        .as_ref()
        .map(|a| a.bindings.values().cloned().collect())
        .unwrap_or_default();
    // The items a place of ours covers and removes below bob's records: at the base it may
    // cover less (an overwrite wholly covering an item a record of his took away since alice
    // read). Not what ours removes by name (a track with its items), which commutes.
    let removed: Vec<String> = below
        .iter()
        .flat_map(|a| &a.diff.changes)
        .filter(|ch| {
            ch.change == fin_core::ChangeKind::Removed
                && sent
                    .ops
                    .get(ch.op as usize)
                    .is_some_and(|op| placed(op).is_some() || matches!(op, Op::TrackCloseRange(_)))
        })
        .map(|ch| ch.id.clone())
        .collect();
    // A write that closes ranges is checked exactly (`closes`): its shifts, as they lie in the
    // frame of each record of bob's replayed after it.
    let mut ours_shifts: Vec<fin_core::Shift> = below
        .as_ref()
        .map(|a| a.diff.shifts.clone())
        .unwrap_or_default();
    let mut left = below.ok().map(|a| a.project);
    // The other members of a linked move of bob's that a close of ours mapped (`closes`).
    let mut linked_mapped: Vec<String> = Vec::new();
    // The tracks those members are on, on either side.
    let mut linked_tracks: Vec<String> = Vec::new();
    // Ours' new entities a record of bob's, replayed after ours, moved an edge of.
    let mut met: Vec<String> = Vec::new();
    // Ours applies only after bob's records (his removal of a style let our unpin of its
    // font run): his records enabled it, and it overwrites nothing of his. Not when one of
    // them made an entity ours names: ours would then write what another author created.
    if left.is_none() {
        let made = replayed
            .iter()
            .flat_map(|&r| &log.records[r].diff.changes)
            .filter(|ch| ch.change == fin_core::ChangeKind::Added)
            .find(|ch| names.all().any(|x| *x == ch.id));
        prop_assert!(
            made.is_none(),
            "{ORACLE}: ours applies only after bob made {made:?}\nT {:?}",
            sent.ops
        );
        return Ok(Case::Enabled);
    }
    // Ours ripples: each record of bob's is replayed with its places carried through ours'
    // ripples in the state it was made on, `without` ours (`ripple::carried`), and the sides
    // must be equal. Not for a linked move of ours a shift of his meets: its members move by
    // the named item's delta, unequal to what his shifts did on each member's track, so ours
    // cannot be placed below his records (`ripple::below`); nor where a carry is undefined. Only
    // those keep the excuse (`Rippled`).
    let ripples = !own.diff.shifts.is_empty();
    // A linked move of ours a shift of his meets keeps its excuse for a close write too: it
    // cannot be placed below his records at all (`ripple::below`).
    let mut uncarried = ripples && based.iter().any(|ps| shifted_linked(ps, &shifted));
    let mut without = start.clone();
    // A record of bob's whose places ours' ripples moved.
    let mut moved = false;
    // `without` follows his records (a write that closes ranges).
    let mut without_ok = true;
    // What a record with mapped members changed on their tracks, on either side: the items
    // the members' overwrites cut (`closes`).
    let mut carved: Vec<String> = Vec::new();
    for (k, &r) in replayed.iter().enumerate() {
        let as_was = put_back_as_was(log, r);
        let c = &log.records[r];
        let mut rec = std::borrow::Cow::Borrowed(c);
        // Whether this record's linked move had members mapped (`closes`).
        let mut fresh = false;
        if exact {
            // A write that closes ranges: his places through our closes' shifts (`closes`).
            if let Some(p) = &left {
                let (x, mut members) = closes::mapped(p, &without, c, &ours_shifts);
                // A later move of a member already mapped: it starts apart on the two sides,
                // so its delta, and what its own group moves by, differ too.
                for (item, _) in closes::moves(c) {
                    if linked_mapped.contains(&item) {
                        members.extend(closes::group_of(p, &item));
                    }
                }
                fresh = !members.is_empty();
                for m in &members {
                    // The tracks the members are on, on either side.
                    for q in [Some(&log.states[r + 1]), Some(p)].into_iter().flatten() {
                        linked_tracks.extend(closes::track_of(q, m));
                    }
                }
                linked_mapped.extend(members);
                rec = std::borrow::Cow::Owned(x);
            }
            // An item a member's overwrite cut, moved on by his record, carries the cut to
            // its new track: the sides may differ there too.
            for (item, to) in closes::moves(c) {
                if carved.contains(&item) {
                    linked_tracks.push(to);
                }
            }
            // His shifts as his record makes them on the state below it without ours: with
            // her records hoisted below his, not the ones he recorded, whose frame lacks hers
            // (`measure_closes` seed 504); where it does not run there, the recorded ones.
            let theirs = match without_ok
                .then(|| fin_core::apply_committed(&without, &c.tx, &c.bindings).ok())
                .flatten()
            {
                Some(a) => {
                    without = a.project;
                    a.diff.shifts
                }
                None => {
                    without_ok = false;
                    c.diff.shifts.clone()
                }
            };
            ours_shifts = closes::carried(&ours_shifts, &theirs);
        } else if ripples && !uncarried {
            match ripple::carried(&without, frame, ours, &shifts[k..], c, (mode, &union)) {
                Some(x) => {
                    moved |= x.tx != c.tx;
                    rec = std::borrow::Cow::Owned(x);
                }
                None => uncarried = true,
            }
            match fin_core::apply_committed(&without, &c.tx, &c.bindings) {
                Ok(a) => without = a.project,
                Err(_) => uncarried = true,
            }
        }
        let next = left.as_ref().and_then(|p| replay(p, &rec, &as_was));
        if fresh {
            let theirs = c.diff.changes.iter();
            for ch in theirs.chain(next.iter().flat_map(|a| &a.diff.changes)) {
                let on = ch.track.as_ref().is_some_and(|t| linked_tracks.contains(t));
                if on && !linked_mapped.contains(&ch.id) && !carved.contains(&ch.id) {
                    carved.push(ch.id.clone());
                }
            }
        }
        for ch in next.iter().flat_map(|a| &a.diff.changes) {
            if ch.edge.is_some() && ours_new.contains(&ch.id) && !met.contains(&ch.id) {
                met.push(ch.id.clone());
            }
        }
        let next = next.map(|a| a.project);
        // A record of bob's that no longer runs after ours, though it changed nothing ours
        // writes (its footprint): it depended on what ours takes away (a copy of a style ours
        // removes, an item bob took off a track ours removes). Nothing of his is lost, unless
        // ours, below his records, removes what his record changes (#702).
        let theirs = &log.records[r].diff.changes;
        if next.is_none() && !theirs.iter().any(|ch| names.met(ch)) {
            let lost = theirs.iter().find(|ch| removed.contains(&ch.id));
            prop_assert!(
                lost.is_none(),
                "{ORACLE}: ours removes below bob's records what his record changes: \
                 {lost:?}\nT {:?}",
                sent.ops
            );
            return Ok(Case::Depends);
        }
        left = next;
    }
    if left == right {
        if moved && !uncarried {
            bump(&CARRIED);
        }
        return Ok(Case::Checked);
    }
    // Bob's new entities, none on a track ours is on: a copy he made elsewhere.
    let made: Vec<String> = replayed
        .iter()
        .flat_map(|&r| &log.records[r].diff.changes)
        .filter(|ch| ch.change == fin_core::ChangeKind::Added)
        .filter(|ch| !ch.track.as_ref().is_some_and(|t| names.tracks.contains(t)))
        .map(|ch| ch.id.clone())
        .collect();
    if left.as_ref().map(|p| strip(p, &made)) == right.as_ref().map(|p| strip(p, &made)) {
        return Ok(Case::Copied);
    }
    if !met.is_empty()
        && left.as_ref().map(|p| strip(p, &met)) == right.as_ref().map(|p| strip(p, &met))
    {
        return Ok(Case::Met);
    }
    // The members move by the named item's delta, which ours' shifts changed: on their tracks
    // what lies after them (what their moves overwrote, his later records there) follows, so
    // the sides may differ there, at or after the earliest of them, and on nothing else.
    let watched: Vec<String> = linked_mapped.iter().chain(&carved).cloned().collect();
    let (l, r) = (left.as_ref(), right.as_ref());
    if !linked_mapped.is_empty() && closes::only_after(l, r, &linked_tracks, &watched) {
        return Ok(Case::LinkedMapped);
    }
    if uncarried {
        return Ok(Case::Rippled);
    }
    // Bob's copies are excused whatever else differs: the checks below compare without them
    // (a copy of a style ours changes beside an append of ours after his).
    let (left, right) = (
        left.map(|p| strip(&p, &made)),
        right.map(|p| strip(&p, &made)),
    );
    // Both appended to one ordered list (a timeline, a track, an effect added with no index):
    // an append after an append, decided, in either order.
    // Ours and bob's records appended tracks or timelines: a default name counts the list
    // it joined, so the new ones' names depend on the order. `joined`: every track and
    // timeline new since `from`, bob's and ours.
    let old = &start;
    let joined: Vec<String> = right
        .iter()
        .flat_map(|p| {
            p.timelines
                .iter()
                .flat_map(|tl| tl.tracks.iter().map(|t| &t.id).chain([&tl.id]))
        })
        .filter(|id| {
            !old.timelines
                .iter()
                .any(|tl| tl.id == **id || tl.tracks.iter().any(|t| t.id == **id))
        })
        .cloned()
        .collect();
    let blank = |p: &Project| {
        let mut p = p.clone();
        for tl in &mut p.timelines {
            if joined.contains(&tl.id) {
                tl.name.clear();
            }
            for t in tl.tracks.iter_mut().filter(|t| joined.contains(&t.id)) {
                t.name.clear();
            }
        }
        p
    };
    if left.as_ref().map(blank) == right.as_ref().map(blank) {
        return Ok(Case::Renamed);
    }
    // List order is excused only in the lists ours places nothing into at an index: in one
    // it does, its own place in the list is what differs, so that list is compared in order.
    let keep: Vec<List> = sent
        .ops
        .iter()
        .filter_map(|op| indexed_list(frame, &sent.ops, op))
        .collect();
    let renamed = |p: &Project| unordered(&blank(p), &keep);
    if sent.ops.iter().any(appends_to_a_list)
        && left.as_ref().map(renamed) == right.as_ref().map(renamed)
    {
        return Ok(Case::Appended);
    }
    let same_members = left.as_ref().map(renamed) == right.as_ref().map(renamed);
    // A record of bob's that names an absolute index in a list, replayed after ours changed
    // that list, lands elsewhere: it would need rebasing over ours, which places by
    // neighbours (`rebase::places`). The two sides then differ in list order only.
    let indexed = replayed
        .iter()
        .flat_map(|&r| &log.records[r].tx.ops)
        .any(names_an_index);
    if same_members && indexed {
        return Ok(Case::Reindexed);
    }
    // A place of ours at or past the end a record of bob's appended to its track (an append
    // after an append, which the judge passes), or, for a linked move a shift of his meets
    // only (not read back: `ripple::below`), at or after a shift of his there: the sides may
    // differ on those tracks, on nothing else.
    let under: Vec<String> = based
        .iter()
        .flat_map(|places| {
            let linked = shifted_linked(places, &shifted);
            places
                .iter()
                .map(move |(track, p, _)| (track.clone(), *p, linked))
        })
        .filter(|(track, p, linked)| {
            // The shifts as replayed (`shifted`), as `shifted_linked` and `ripple::below` read
            // them (#721).
            replayed
                .iter()
                .any(|&r| appended_under(log, r + 1, track, *p))
                || *linked && shifted.iter().any(|s| shift_under(s, track, *p))
        })
        .map(|(track, _, _)| track)
        .collect();
    let excused = !under.is_empty() && only_on(left.as_ref(), right.as_ref(), &under);
    prop_assert!(
        excused,
        "{ORACLE}: seen {seen} from {from} base {base}\nT {:?}\nrecords {:?}\nleft {}\nright {}",
        sent.ops,
        log.records
            .iter()
            .map(|c| (&c.tx.author, &c.tx.ops))
            .collect::<Vec<_>>(),
        left.map_or("none".into(), |p| serde_json::to_string(&p.timelines)
            .unwrap()),
        right.map_or("none".into(), |p| serde_json::to_string(&p.timelines)
            .unwrap()),
    );
    Ok(Case::Appended)
}

/// Whether `op` appends to an ordered list (names no index in it).
pub fn appends_to_a_list(op: &Op) -> bool {
    match op {
        Op::TimelineAdd(_) => true,
        Op::TrackAdd(a) => a.index.is_none(),
        Op::EffectAdd(a) => a.at.is_none(),
        _ => false,
    }
}

/// Whether `op` places at an absolute index in an ordered list.
pub fn names_an_index(op: &Op) -> bool {
    match op {
        Op::TrackAdd(a) => a.index.is_some(),
        Op::EffectAdd(a) => a.at.is_some(),
        Op::FontPin(p) => p.fallback.is_some(),
        Op::TrackMove(_) | Op::EffectMove(_) | Op::TrackRestore(_) | Op::TimelineRestore(_) => true,
        Op::EffectRestore(_) => true,
        _ => false,
    }
}

/// An ordered list of the project.
#[derive(Debug, PartialEq)]
pub enum List {
    Timelines,
    /// A timeline's tracks.
    Tracks(String),
    /// An item's effects.
    Effects(String),
    FontFallback,
}

/// The list `op` (one of `ops`, ours as sent) places into at an absolute index
/// ([`names_an_index`]). A moved track's timeline is the one `p` (the state ours applies to)
/// holds it on, or, for a track ours itself adds or puts back (a placeholder or an id not in
/// `p`), the one that op of ours names. `None` only for a list of ours' own new timeline or
/// item (a placeholder): no record of bob's is in it.
pub fn indexed_list(p: &Project, ops: &[Op], op: &Op) -> Option<List> {
    let list = match op {
        Op::TrackAdd(a) => List::Tracks(a.index.and(Some(a.timeline.clone()))?),
        Op::EffectAdd(a) => List::Effects(a.at.and(Some(a.item.clone()))?),
        Op::FontPin(f) => f.fallback.and(Some(List::FontFallback))?,
        Op::TrackMove(m) => {
            let on_p = p
                .timelines
                .iter()
                .find(|tl| tl.tracks.iter().any(|t| t.id == m.track))
                .map(|tl| tl.id.clone());
            let ours = || {
                ops.iter().find_map(|o| match o {
                    Op::TrackAdd(a) if a.id == m.track => Some(a.timeline.clone()),
                    Op::TrackRestore(r) if r.track.id == m.track => Some(r.timeline.clone()),
                    Op::TimelineRestore(r) if r.timeline.tracks.iter().any(|t| t.id == m.track) => {
                        Some(r.timeline.id.clone())
                    }
                    _ => None,
                })
            };
            List::Tracks(
                on_p.or_else(ours)
                    .expect("a moved track is on p or ours adds it"),
            )
        }
        Op::EffectMove(m) => List::Effects(m.item.clone()),
        Op::TrackRestore(r) => List::Tracks(r.timeline.clone()),
        Op::TimelineRestore(_) => List::Timelines,
        Op::EffectRestore(r) => List::Effects(r.item.clone()),
        _ => return None,
    };
    match &list {
        List::Tracks(x) | List::Effects(x) if x.starts_with('$') => None,
        _ => Some(list),
    }
}

/// `p` with its ordered lists (timelines, tracks, effects, the font fallback) sorted by id,
/// except those in `keep`.
pub fn unordered(p: &Project, keep: &[List]) -> Project {
    let mut p = p.clone();
    if !keep.contains(&List::FontFallback) {
        p.fonts.fallback.sort();
    }
    if !keep.contains(&List::Timelines) {
        p.timelines.sort_by(|a, b| a.id.cmp(&b.id));
    }
    for tl in &mut p.timelines {
        if !keep.contains(&List::Tracks(tl.id.clone())) {
            tl.tracks.sort_by(|a, b| a.id.cmp(&b.id));
        }
        for i in tl.tracks.iter_mut().flat_map(|t| &mut t.items) {
            if !keep.contains(&List::Effects(i.id.clone())) {
                i.common.effects.sort_by(|a, b| a.id.cmp(&b.id));
            }
        }
    }
    p
}

/// Whether `left` and `right` differ on nothing but what lies on `tracks`.
pub fn only_on(left: Option<&Project>, right: Option<&Project>, tracks: &[String]) -> bool {
    let clear = |p: &Project| {
        let mut p = p.clone();
        for t in p.timelines.iter_mut().flat_map(|tl| &mut tl.tracks) {
            if tracks.contains(&t.id) {
                t.items.clear();
                t.transitions.clear();
            }
        }
        p
    };
    match (left, right) {
        (Some(l), Some(r)) => clear(l) == clear(r),
        _ => false,
    }
}
