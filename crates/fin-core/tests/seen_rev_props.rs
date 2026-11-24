//! Properties of the seen-rev judgment (arch D41, #303; `rebase::seen`), on random histories
//! (`common::gen4c`): what it never refuses, that the states it judges are the branch's, and
//! that a write it lets through means what its author saw.

mod common;
mod seen_support;

use common::gen4c::{G, Shape, World, base4c, g_any, g_edit, shape};
use common::*;
use fin_core::{ApplyMode, MemIds, Op, Project, Rational, apply_tx_mode, rebase_tx};
use proptest::prelude::*;
use proptest::test_runner::TestRunner;
use seen_support::*;

/// Commits each realisable abstract op as one record, by `authors[i % len]`.
fn history(base: &Project, gs: &[G], authors: &[&str]) -> Log {
    let mut log = Log::new(base.clone());
    for (i, g) in gs.iter().enumerate() {
        let state = log.head().clone();
        let mut w = World::new(&state, MemIds::after(&state), false);
        let Some(op) = w.realise(g) else { continue };
        let author = authors[i % authors.len()];
        let t = mine(author, "probe", 0, vec![op.clone()]);
        if apply_tx_mode(&state, &t, &mut MemIds::after(&state), ApplyMode::Client).is_ok() {
            log.commit(author, &format!("r{i}"), vec![op]);
        }
    }
    log
}

/// `mine` realised at `base` by `author`, judged with `seen` (on states the rewind rebuilds
/// exactly, `Log::judged`): `None` expected, unless `any` (then only no error).
fn judged(
    log: &Log,
    author: &str,
    (seen, base): (u64, u64),
    mine_gs: &[G],
    any: bool,
) -> Result<(), TestCaseError> {
    let frame = &log.states[base as usize];
    let mut w = World::new(frame, MemIds::after(frame), false);
    let ops = w.run(mine_gs);
    if ops.is_empty() {
        return Ok(());
    }
    let t = mine(author, "tx-mine", base, ops);
    let Ok(own) = apply_tx_mode(frame, &t, &mut MemIds::after(frame), ApplyMode::Client) else {
        return Ok(());
    };
    let window = log.window(seen, base);
    let got = log.judged(&t, &own.diff, &window);
    prop_assert!(got.is_ok(), "{got:?}");
    let got = got.unwrap();
    prop_assert!(any || got.is_none(), "{got:?}");
    Ok(())
}

fn case() -> impl Strategy<Value = (Shape, Vec<G>, Vec<G>, u64, u64)> {
    (
        shape(),
        prop::collection::vec(g_edit(), 0..6),
        prop::collection::vec(g_edit(), 1..3),
        any::<u64>(),
        any::<u64>(),
    )
}

proptest! {
    #![proptest_config(prop_config(48))]
    /// A single-author history never refuses its author, whatever it read.
    #[test]
    fn single_author_history_is_never_judged((s, gs, ours, a, b) in case()) {
        let log = history(&base4c(&s), &gs, &["alice"]);
        let n = log.records.len() as u64 + 1;
        judged(&log, "alice", (a % n, b % n), &ours, false)?;
    }

    /// A window that holds no record of another author is never a conflict.
    #[test]
    fn window_without_other_authors_is_none((s, gs, ours, a, b) in case()) {
        let log = history(&base4c(&s), &gs, &["alice", "bob"]);
        let last_bob = log
            .records
            .iter()
            .filter(|c| c.tx.author == "bob")
            .map(|c| c.rev)
            .max()
            .unwrap_or(0);
        let n = log.records.len() as u64 + 1;
        // seen and base at or after bob's last record.
        let span = n - last_bob;
        let (seen, base) = (last_bob + a % span, last_bob + b % span);
        judged(&log, "alice", (seen, base), &ours, false)?;
    }

    /// Any history of two authors is judged without an error, on states the rewind rebuilds
    /// exactly.
    #[test]
    fn mixed_history_is_judged_without_error((s, gs, ours, a, b) in case()) {
        let log = history(&base4c(&s), &gs, &["bob", "alice"]);
        let n = log.records.len() as u64 + 1;
        judged(&log, "alice", (a % n, b % n), &ours, true)?;
    }
}

// ---- the commutation oracle ----

/// What one case of [`a_passed_write_commutes_with_the_window`] came to.
#[derive(Debug)]
enum Case {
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
    /// Passed; ours ripples, and the window's records, replayed unmapped, do not commute.
    Rippled,
}

/// A history of alice's and bob's records (`alice[i]`: whose), each record whose `undo[i]` is
/// set being the undo of its author's previous record (a put-back), when that applies.
fn mixed(base: &Project, gs: &[G], alice: &[bool], undo: &[bool]) -> Log {
    let mut log = Log::new(base.clone());
    for (i, g) in gs.iter().enumerate() {
        let author = if alice[i % alice.len()] {
            "alice"
        } else {
            "bob"
        };
        let state = log.head().clone();
        let own = log.records.iter().rposition(|c| c.tx.author == author);
        if let (true, Some(r)) = (undo[i % undo.len()], own) {
            let t = mine(author, "probe", 0, log.inverses[r].clone());
            if apply_tx_mode(&state, &t, &mut MemIds::after(&state), mode_of(&t)).is_ok() {
                log.commit(author, &format!("u{i}"), t.ops);
                continue;
            }
        }
        let mut w = World::new(&state, MemIds::after(&state), true);
        let Some(op) = w.realise(g) else { continue };
        let op = w.resolved(&op);
        let t = mine(author, "probe", 0, vec![op.clone()]);
        if apply_tx_mode(&state, &t, &mut MemIds::after(&state), mode_of(&t)).is_ok() {
            log.commit(author, &format!("r{i}"), vec![op]);
        }
    }
    log
}

/// The tracks and times `op` places at.
fn placed(op: &Op) -> Option<(String, Rational)> {
    match op {
        Op::ItemInsert(i) => Some((i.track.clone(), i.at)),
        Op::ItemMove(m) => Some((m.track.clone(), m.at)),
        _ => None,
    }
}

/// Whether record `c` shifted `track` at or before `p` (a ripple of bob's under our place).
/// The judge reads ours' position back through his shift, so it follows his ripple; applied
/// at `from` unmapped, ours lands where the ripple then pushes it, and the sides differ on
/// that track only.
fn shifted_under(c: &fin_core::CommittedTx, track: &str, p: Rational) -> bool {
    c.diff
        .shifts
        .iter()
        .any(|s| s.track == track && s.from <= p)
}

/// Whether record `rev` only appended to `track` and `p` is at or past the end it made.
fn appended_under(log: &Log, rev: usize, track: &str, p: Rational) -> bool {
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
const ORACLE: &str = "a passed write does not commute with its window";

/// What ours' footprint names (`fin_core::rebase::footprint`, per op): what it writes
/// (removes, touches, puts back whole, makes under a literal id), what it only uses, and the
/// tracks it is on. Ours' new entities left out: placeholders, and the ids they were given
/// (`own.bindings`), which may be an id a record of bob's freed before the base (the test's
/// `MemIds::after(frame)` reuses one), a different entity.
#[derive(Default)]
struct Names {
    writes: Vec<String>,
    uses: Vec<String>,
    tracks: Vec<String>,
}

impl Names {
    fn of(t: &fin_core::Tx, own: &fin_core::Applied) -> Names {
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
    fn met(&self, ch: &fin_core::Change) -> bool {
        self.writes.contains(&ch.id)
    }

    fn all(&self) -> impl Iterator<Item = &String> {
        self.writes.iter().chain(&self.uses).chain(&self.tracks)
    }
}

/// The items record `r` restores whole (`item.restore`) that are the same before and after
/// it.
fn put_back_as_was(log: &Log, r: usize) -> Vec<String> {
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
fn strip(p: &Project, ids: &[String]) -> Project {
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

/// Record `c`, as stored, replayed on `p` (`apply_committed`: its intent and bindings).
fn replay(p: &Project, c: &fin_core::CommittedTx) -> Option<Project> {
    fin_core::apply_committed(p, &c.tx, &c.bindings)
        .ok()
        .map(|a| a.project)
}

/// One case: the history, a window `(seen, head]` with the write planned at `base` (alice's
/// `ours`, internal ops and put-backs included). A write the judgment and the identity rule
/// pass commutes with bob's records before the base: applied above alice's last own record
/// there (her runs of records that left the state as they found it, a write and its undo,
/// are transparent and skipped), then bob's records replayed, it gives the base with it
/// applied, on the same ids. Escapes, each counted: an append, only when the two sides
/// differ on nothing but the track a record of bob's appended to at or before our position;
/// bob's own new entities copying what ours changes; a ripple of ours, whose window records
/// would need rebasing over it. After the base the write is the engine's: applied at the
/// head with the ops sent (the identity rule), after what was written there.
fn commutes(log: &Log, (seen, base): (usize, usize), ours: &[G]) -> Result<Case, TestCaseError> {
    let (frame, head) = (&log.states[base], log.head());
    let mut world = World::new(frame, MemIds::after(frame), true);
    let ops = world.run(ours);
    if ops.is_empty() {
        return Ok(Case::Skipped);
    }
    let t = mine("alice", "tx-mine", base as u64, ops);
    let mode = mode_of(&t);
    let Ok(own) = apply_tx_mode(frame, &t, &mut MemIds::after(frame), mode) else {
        return Ok(Case::Skipped);
    };
    let got = log.judged(&t, &own.diff, &log.window(seen as u64, base as u64));
    prop_assert!(got.is_ok(), "{got:?}");
    if got.unwrap().is_some() {
        return Ok(Case::Refused);
    }
    let sent = fin_core::canonicalize(frame, &t).unwrap();
    let names = Names::of(&t, &own);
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
    let apply_at = |p: &Project| {
        apply_tx_mode(p, &sent, &mut MemIds::after(&union), mode)
            .ok()
            .map(|a| a.project)
    };
    // Which records of `(from, base]` to replay: bob's, but none that left the state as it
    // was; alice's runs that did are transparent, any other record of hers moves `from` up.
    let (mut from, mut replayed) = (seen, Vec::new());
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
                    from = j + 1;
                    replayed.clear();
                    i = j + 1;
                }
            }
            continue;
        }
        if log.states[i] != log.states[i + 1] {
            replayed.push(i);
        }
        i += 1;
    }
    if replayed.is_empty() {
        return Ok(Case::Skipped);
    }
    let right = apply_at(frame);
    let mut left = apply_at(&log.states[from]);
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
    for &r in &replayed {
        let next = left.as_ref().and_then(|p| replay(p, &log.records[r]));
        // A record of bob's that no longer runs after ours, though it changed nothing ours
        // writes (its footprint): it depended on what ours takes away (a copy of a style ours
        // removes, an item bob took off a track ours removes). Nothing of his is lost.
        let theirs_met = log.records[r].diff.changes.iter().any(|ch| names.met(ch));
        if next.is_none() && !theirs_met {
            return Ok(Case::Depends);
        }
        left = next;
    }
    if left == right {
        return Ok(Case::Checked);
    }
    // Bob's new entities, none on a track ours is on: a copy he made elsewhere. And the
    // items a record of his put back whole as they were (a remove and restore in one record):
    // replayed after ours, his snapshot overwrites what ours did to them, which in the real
    // order comes after it.
    let made: Vec<String> = replayed
        .iter()
        .flat_map(|&r| &log.records[r].diff.changes)
        .filter(|ch| ch.change == fin_core::ChangeKind::Added)
        .filter(|ch| !ch.track.as_ref().is_some_and(|t| names.tracks.contains(t)))
        .map(|ch| ch.id.clone())
        .chain(replayed.iter().flat_map(|&r| put_back_as_was(log, r)))
        .collect();
    if left.as_ref().map(|p| strip(p, &made)) == right.as_ref().map(|p| strip(p, &made)) {
        return Ok(Case::Copied);
    }
    if !own.diff.shifts.is_empty() {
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
    let old = &log.states[from];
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
    let excused = sent.ops.iter().filter_map(placed).any(|(track, p)| {
        replayed.iter().any(|&r| {
            appended_under(log, r + 1, &track, p) || shifted_under(&log.records[r], &track, p)
        }) && only_on(left.as_ref(), right.as_ref(), &track)
    });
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
fn appends_to_a_list(op: &Op) -> bool {
    match op {
        Op::TimelineAdd(_) => true,
        Op::TrackAdd(a) => a.index.is_none(),
        Op::EffectAdd(a) => a.at.is_none(),
        _ => false,
    }
}

/// Whether `op` places at an absolute index in an ordered list.
fn names_an_index(op: &Op) -> bool {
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
enum List {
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
fn indexed_list(p: &Project, ops: &[Op], op: &Op) -> Option<List> {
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
fn unordered(p: &Project, keep: &[List]) -> Project {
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

/// Whether `left` and `right` differ on nothing but what lies on `track`.
fn only_on(left: Option<&Project>, right: Option<&Project>, track: &str) -> bool {
    let clear = |p: &Project| {
        let mut p = p.clone();
        for t in p.timelines.iter_mut().flat_map(|tl| &mut tl.tracks) {
            if t.id == track {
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

/// `config` without a failure file: these runners are driven by hand.
fn quiet(config: proptest::test_runner::Config) -> proptest::test_runner::Config {
    proptest::test_runner::Config {
        failure_persistence: None,
        ..config
    }
}

/// The share of cases, in percent, that must reach the commutation check.
const CHECKED_MIN: usize = 15;

/// The most cases, in percent, a run may excuse without the full check (enabled, depends,
/// reindexed, renamed, copied): more means the oracle checks less than it claims. Measured
/// under 0.3% (#608: ten runs of 4096 cases); the ceiling leaves room for a 512-case run.
const EXCUSED_MAX: usize = 2;

/// How the cases of a run came out.
#[derive(Debug, Default)]
struct Tally {
    checked: usize,
    refused: usize,
    rippled: usize,
    copied: usize,
    appended: usize,
    enabled: usize,
    reindexed: usize,
    depends: usize,
    renamed: usize,
}

impl Tally {
    /// Checks a run of `cases`: enough reached the check, few were excused without it.
    fn check(&self, what: &str, cases: usize) {
        assert!(
            self.checked * 100 >= cases * CHECKED_MIN,
            "only {} of {cases} {what} cases reached the check",
            self.checked
        );
        let excused = self.enabled + self.depends + self.reindexed + self.renamed + self.copied;
        assert!(
            excused * 100 <= cases * EXCUSED_MAX,
            "{excused} of {cases} {what} cases excused without the check: {self:?}"
        );
    }
}

fn tally(t: &std::cell::RefCell<Tally>, c: Case) {
    let mut t = t.borrow_mut();
    match c {
        Case::Checked => t.checked += 1,
        Case::Refused => t.refused += 1,
        Case::Rippled => t.rippled += 1,
        Case::Copied => t.copied += 1,
        Case::Appended => t.appended += 1,
        Case::Enabled => t.enabled += 1,
        Case::Reindexed => t.reindexed += 1,
        Case::Depends => t.depends += 1,
        Case::Renamed => t.renamed += 1,
        Case::Skipped => {}
    }
}

/// The list a move of a track ours adds in the same write (a placeholder, not in the frame)
/// places into is that track's timeline: compared in order, not excused as a reorder (#608).
#[test]
fn a_move_of_our_new_track_keeps_its_list_in_order() {
    let frame = base4c(&Shape {
        lens: vec![vec![12], vec![], vec![]],
        linked: false,
        transitions: false,
        captions: 0,
        effects: false,
        pinned: false,
    });
    let ops = vec![
        Op::TrackAdd(fin_core::TrackAdd {
            id: "$t1".into(),
            timeline: "tl1".into(),
            kind: fin_core::TrackKind::Video,
            index: None,
            name: None,
        }),
        Op::TrackMove(fin_core::TrackMove {
            track: "$t1".into(),
            index: 0,
        }),
    ];
    assert_eq!(indexed_list(&frame, &ops, &ops[0]), None);
    assert_eq!(
        indexed_list(&frame, &ops, &ops[1]),
        Some(List::Tracks("tl1".into()))
    );
}

/// A record of bob's that fails to replay after ours only because an item of his went with
/// a track ours removed is excused, though it also changed a track ours only moves (#608).
#[test]
fn a_move_of_a_track_is_no_write_on_its_items() {
    use G::*;
    let s = Shape {
        lens: vec![vec![12], vec![12], vec![]],
        linked: true,
        transitions: false,
        captions: 0,
        effects: false,
        pinned: false,
    };
    let insert = Insert {
        t: 0,
        k: None,
        off: 0,
        len: 6,
        overwrite: false,
        kind: 0,
    };
    let gs = [
        TrSet { t: 0, k: 0, n: 2 },
        Delete {
            t: 0,
            k: 0,
            lift: false,
        },
        insert.clone(),
        Restore {
            k: 0,
            fresh: false,
            lift: false,
        },
        Slip { t: 0, k: 0, n: -2 },
        insert.clone(),
        insert,
    ];
    let ours = [
        Track {
            what: 1,
            k: 4,
            x: 0,
        },
        Track {
            what: 2,
            k: 0,
            x: 0,
        },
    ];
    let log = mixed(
        &base4c(&s),
        &gs,
        &[true, false, false, false],
        &[false, false, true],
    );
    let base = log.records.len() - 1;
    let got = commutes(&log, (0, base), &ours).unwrap();
    assert!(matches!(got, Case::Depends), "{got:?}");
}

/// Ours' new item takes an id bob's record freed before the base (`c1`): a different entity,
/// so bob's removal of his `c1`, which fails after ours only because ours removed its track,
/// is excused (#608).
#[test]
fn an_id_ours_is_given_is_not_bobs_entity() {
    use G::*;
    let s = Shape {
        lens: vec![vec![], vec![], vec![12]],
        linked: false,
        transitions: false,
        captions: 0,
        effects: false,
        pinned: true,
    };
    let gs = [
        Insert {
            t: 0,
            k: None,
            off: 0,
            len: 6,
            overwrite: false,
            kind: 2,
        },
        Remove {
            t: 3,
            k: 0,
            lift: false,
        },
        StyleAdd { from: 0, v: 20 },
    ];
    let ours = [
        Insert {
            t: 0,
            k: None,
            off: 0,
            len: 6,
            overwrite: true,
            kind: 0,
        },
        Track {
            what: 1,
            k: 3,
            x: 2,
        },
    ];
    let log = mixed(&base4c(&s), &gs, &[false], &[false]);
    let got = commutes(&log, (0, log.records.len() - 1), &ours).unwrap();
    assert!(matches!(got, Case::Depends), "{got:?}");
}

/// Bob moved his item off a track ours removes (`c2`, to `t2`, where ours unlinks its
/// partner `c3`): applied first, ours removes it with the track, so his move fails. What his
/// record depended on is what ours took away, not a write of ours on `t2` (#608).
#[test]
fn an_item_bob_moved_out_of_ours_way_is_no_meeting() {
    use G::*;
    let s = Shape {
        lens: vec![vec![12, 12], vec![12], vec![]],
        linked: true,
        transitions: false,
        captions: 0,
        effects: false,
        pinned: true,
    };
    let gs = [
        Move {
            t: 0,
            k: 1,
            to: 1,
            at: None,
            off: 0,
            overwrite: false,
        },
        FontRepin { k: 0, c: 0 },
    ];
    let log = mixed(&base4c(&s), &gs, &[false], &[false]);
    let ours = [Track {
        what: 1,
        k: 4,
        x: 2,
    }];
    let got = commutes(&log, (0, log.records.len() - 1), &ours).unwrap();
    assert!(matches!(got, Case::Depends), "{got:?}");
}

/// Bob deleted his caption where ours later overwrites (on `t3`): applied first, ours
/// overwrites it, so his delete fails; his caption is not there to meet ours' insert (#608).
#[test]
fn a_caption_bob_deleted_from_ours_overwrite_is_no_meeting() {
    use G::*;
    let s = Shape {
        lens: vec![vec![], vec![], vec![]],
        linked: false,
        transitions: false,
        captions: 3,
        effects: false,
        pinned: false,
    };
    let take = Delete {
        t: 2,
        k: 1,
        lift: false,
    };
    let gs = [
        Delete {
            t: 2,
            k: 2,
            lift: false,
        },
        take.clone(),
        take,
    ];
    let log = mixed(
        &base4c(&s),
        &gs,
        &[false, true, true],
        &[false, false, true],
    );
    let ours = [Insert {
        t: 2,
        k: None,
        off: 0,
        len: 9,
        overwrite: true,
        kind: 0,
    }];
    let got = commutes(&log, (0, 3), &ours).unwrap();
    assert!(matches!(got, Case::Depends), "{got:?}");
}

/// Bob copies a style ours changes and appends a timeline beside ours: each escape alone does
/// not explain the sides (a copy, and the order of the appends), both together do (#608).
#[test]
fn a_copy_beside_an_append_is_excused() {
    use G::*;
    let s = Shape {
        lens: vec![vec![], vec![], vec![]],
        linked: false,
        transitions: false,
        captions: 0,
        effects: false,
        pinned: false,
    };
    let gs = [
        Timeline { what: 0, k: 0 },
        StyleAdd { from: 2, v: 20 },
        Track {
            what: 0,
            k: 0,
            x: 0,
        },
    ];
    let ours = [
        Timeline { what: 0, k: 0 },
        StyleSet {
            k: 2,
            which: 2,
            v: 20,
        },
    ];
    let log = mixed(&base4c(&s), &gs, &[false], &[false]);
    let got = commutes(&log, (0, log.records.len() - 1), &ours);
    assert!(matches!(got, Ok(Case::Appended)), "{got:?}");
}

/// Bob's ripple trim of the caption before ours' overwrite moves ours' place with it: the
/// sides differ on that track only, where his shift starts at or before ours (#608).
#[test]
fn a_ripple_under_our_place_is_excused() {
    use G::*;
    let s = Shape {
        lens: vec![vec![], vec![], vec![]],
        linked: false,
        transitions: false,
        captions: 2,
        effects: false,
        pinned: false,
    };
    let take = Delete {
        t: 2,
        k: 1,
        lift: false,
    };
    let gs = [
        Trim {
            t: 2,
            k: 1,
            start: false,
            n: 1,
            mode: 0,
        },
        take.clone(),
        take,
    ];
    let log = mixed(
        &base4c(&s),
        &gs,
        &[false, true, true],
        &[false, false, true],
    );
    let ours = [Insert {
        t: 2,
        k: None,
        off: 0,
        len: 8,
        overwrite: true,
        kind: 0,
    }];
    let got = commutes(&log, (0, 3), &ours);
    assert!(matches!(got, Ok(Case::Appended)), "{got:?}");
}

/// Bob's record removes and restores an item as it was (beside a real change): replayed
/// after ours' effect move on it, his snapshot undoes the move, which in the real order comes
/// after it. The item is compared like his copies (#608).
#[test]
fn an_item_bob_put_back_as_it_was_is_excused() {
    use G::*;
    let s = Shape {
        lens: vec![vec![12], vec![12, 12], vec![]],
        linked: true,
        transitions: false,
        captions: 0,
        effects: true,
        pinned: false,
    };
    let gs = [
        MoveLinked {
            k: 1,
            to: 3,
            at: None,
        },
        KeyRemove { t: 1, k: 0, j: 0 },
        Bin {
            what: 0,
            k: 0,
            x: 0,
        },
        Insert {
            t: 0,
            k: None,
            off: 0,
            len: 6,
            overwrite: false,
            kind: 0,
        },
        Marker {
            what: 0,
            k: 0,
            at: 0,
        },
    ];
    let log = mixed(
        &base4c(&s),
        &gs,
        &[false, false, true],
        &[false, false, false, true],
    );
    let ours = [EffectMove {
        t: 0,
        k: 0,
        e: 0,
        to: 0,
    }];
    let got = commutes(&log, (0, log.records.len() - 1), &ours);
    assert!(matches!(got, Ok(Case::Copied)), "{got:?}");
}

/// Runs the commutation property over mixed histories with `runner`.
fn run_mixed(runner: &mut TestRunner) -> Result<Tally, String> {
    let strategy = (
        shape(),
        prop::collection::vec(g_any(), 2..10),
        prop::collection::vec(prop::bool::weighted(0.25), 1..8),
        prop::collection::vec(prop::bool::weighted(0.2), 1..8),
        prop::collection::vec(g_any(), 1..4),
        (any::<usize>(), any::<usize>()),
    );
    let t = std::cell::RefCell::new(Tally::default());
    runner
        .run(&strategy, |(s, gs, alice, undo, ours, (w, b))| {
            let log = mixed(&base4c(&s), &gs, &alice, &undo);
            let n = log.records.len();
            if n == 0 {
                return Ok(());
            }
            // The base one or two records below the head, the cursor in its lower half.
            let base = n.saturating_sub(1 + b % 2);
            tally(&t, commutes(&log, (w % (base / 2 + 1), base), &ours)?);
            Ok(())
        })
        .map_err(|e| e.to_string())?;
    Ok(t.into_inner())
}

/// Runs the targeted put-back case with `runner`: bob changes something, alice writes and
/// undoes it (her put-back may bring back what bob changed), then ours, from before bob's
/// record, writes.
fn run_put_back(runner: &mut TestRunner) -> Result<Tally, String> {
    // Small item indices, so bob's edit, alice's put-back and ours often meet one item.
    let tk = || (0usize..3, 0usize..2);
    let edit = move || {
        prop_oneof![
            (tk(), 0u8..7, -10i64..10).prop_map(|((t, k), which, v)| G::Param { t, k, which, v }),
            (tk(), any::<bool>(), -6i64..6, 0u8..3).prop_map(|((t, k), start, n, mode)| G::Trim {
                t,
                k,
                start,
                n,
                mode
            }),
            g_any(),
        ]
    };
    let take = (tk(), any::<bool>()).prop_map(|((t, k), lift)| G::Delete { t, k, lift });
    let strategy = (shape(), edit(), take, prop::collection::vec(edit(), 1..3));
    let t = std::cell::RefCell::new(Tally::default());
    runner
        .run(&strategy, |(s, x, a, ours)| {
            let log = mixed(
                &base4c(&s),
                &[x, a.clone(), a],
                &[false, true, true],
                &[false, false, true],
            );
            if log.records.len() == 3 && log.records[2].tx.author == "alice" {
                tally(&t, commutes(&log, (0, 3), &ours)?);
            }
            Ok(())
        })
        .map_err(|e| e.to_string())?;
    Ok(t.into_inner())
}

/// A write the judgment passes commutes with the window it was judged over (the oracle of
/// [`commutes`]): no other author's record before it changed what it means. Histories mix
/// alice's and bob's records and put-backs (undos); the base is below the head.
#[test]
fn a_passed_write_commutes_with_the_window() {
    let config = quiet(prop_config(512));
    let cases = config.cases as usize;
    let t = run_mixed(&mut TestRunner::new(config)).unwrap();
    eprintln!("{cases} cases: {t:?}");
    t.check("mixed", cases);
}

/// Bob's record below alice's own put-back is judged: a write from before bob's record that
/// changes what he changed is refused, though alice's undo put it back since.
#[test]
fn a_put_back_hides_no_earlier_record() {
    let config = quiet(prop_config(512));
    let cases = config.cases as usize;
    let t = run_put_back(&mut TestRunner::new(config)).unwrap();
    eprintln!("{cases} put-back cases: {t:?}");
    t.check("put-back", cases);
}

/// The mutation canary (fin-core's test-only `test-hooks` feature): with the judge's entity
/// hits dropped, the commutation properties fail on the oracle's own assertion; the same seed
/// without it passes.
#[test]
fn the_oracle_catches_dropped_entity_hits() {
    struct Off;
    impl Drop for Off {
        fn drop(&mut self) {
            fin_core::rebase::canary_drop_entity_hits(false);
        }
    }
    let runner = || {
        TestRunner::new_with_rng(
            quiet(proptest::test_runner::Config {
                cases: 2048,
                ..proptest::test_runner::Config::default()
            }),
            proptest::test_runner::TestRng::deterministic_rng(
                proptest::test_runner::RngAlgorithm::ChaCha,
            ),
        )
    };
    // The control: this seed passes on the judge as it is.
    let mixed = run_mixed(&mut runner());
    assert!(mixed.is_ok(), "control, mixed histories: {mixed:?}");
    let put_back = run_put_back(&mut runner());
    assert!(put_back.is_ok(), "control, put-backs: {put_back:?}");
    let off = Off;
    fin_core::rebase::canary_drop_entity_hits(true);
    let mixed = run_mixed(&mut runner());
    let put_back = run_put_back(&mut runner());
    drop(off);
    for (what, got) in [("mixed histories", mixed), ("put-backs", put_back)] {
        match got {
            Ok(t) => panic!("{what}: the canary passed: {t:?}"),
            Err(e) => assert!(e.contains(ORACLE), "{what}: not the oracle's failure: {e}"),
        }
    }
}
