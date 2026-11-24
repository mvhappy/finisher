//! Properties of the seen-rev judgment (arch D41, #303; `rebase::seen`), on random histories
//! (`common::gen4c`): what it never refuses, that the states it judges are the branch's, and
//! that a write it lets through means what its author saw.

mod common;
mod seen_support;

use common::gen4c::{G, Shape, World, base4c, g_any, g_edit, shape};
use common::*;
use fin_core::{ApplyMode, MemIds, Op, Project, Rational, apply_tx_mode, rebase_tx};
use proptest::prelude::*;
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
enum Case {
    /// Nothing to judge (no record, no op of ours that applies).
    Skipped,
    /// Refused: by the judgment, or by the identity rule after the base.
    Refused,
    /// Passed, and only commutes modulo an append its position is at or past the end of.
    Appended,
    /// Passed, and checked to commute.
    Checked,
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

/// One case: the history, a window `(w, head]` with the base below the head, alice's
/// `ours` planned at the base. A write the judgment and the identity rule pass commutes with
/// bob's records before the base, above alice's last one (all of them when she has none
/// there): applied there, then those records replayed, it gives the base with it applied, on
/// the same ids. An append is allowed only for a position at or past the end an append made.
/// After the base the write is the engine's: applied at the head with the ops sent (the
/// identity rule), after what was written there, as the entity rule allows.
fn commutes(log: &Log, (w, b): (usize, usize), ours: &[G]) -> Result<Case, TestCaseError> {
    let n = log.records.len();
    if n == 0 {
        return Ok(Case::Skipped);
    }
    // The base one or two records below the head, the cursor in its lower half.
    let base = n.saturating_sub(1 + b % 2);
    let seen = w % (base / 2 + 1);
    let (frame, head) = (&log.states[base], log.head());
    let mut world = World::new(frame, MemIds::after(frame), false);
    let ops = world.run(ours);
    if ops.is_empty() {
        return Ok(Case::Skipped);
    }
    let t = mine("alice", "tx-mine", base as u64, ops);
    let Ok(own) = apply_tx_mode(frame, &t, &mut MemIds::after(frame), ApplyMode::Client) else {
        return Ok(Case::Skipped);
    };
    let got = log.judged(&t, &own.diff, &log.window(seen as u64, base as u64));
    prop_assert!(got.is_ok(), "{got:?}");
    if got.unwrap().is_some() {
        return Ok(Case::Refused);
    }
    let sent = fin_core::canonicalize(frame, &t).unwrap();
    let Ok(rb) = rebase_tx(frame, head, &t, &log.records, &mut MemIds::after(head)) else {
        return Ok(Case::Refused);
    };
    let after = &log.records[base..];
    if fin_core::rebase::remap_conflict(&t.tx_id, &sent.ops, &rb.tx.ops, after).is_some() {
        return Ok(Case::Refused);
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
        apply_tx_mode(p, &sent, &mut MemIds::after(&union), ApplyMode::Client)
            .ok()
            .map(|a| a.project)
    };
    // Alice's own records are never judged, and hers need not commute with hers: the write
    // is moved down to her last record of the window, past bob's records above it.
    let from = log.records[seen..base]
        .iter()
        .rposition(|c| c.tx.author == "alice")
        .map_or(seen, |r| seen + r + 1);
    if from == base {
        return Ok(Case::Skipped);
    }
    let right = apply_at(frame);
    let mut left = apply_at(&log.states[from]);
    for c in &log.records[from..base] {
        // A record that left the state as it was commutes with anything, though its stored
        // ops (a removal and its undo in one record) may not run again after ours.
        let r = c.rev as usize;
        if log.states[r - 1] == log.states[r] {
            continue;
        }
        left = left.and_then(|p| replay(&p, c));
    }
    if left == right {
        return Ok(Case::Checked);
    }
    // What bob made in the window may copy what ours changes (a style made from one ours
    // sets): his copy is his, made from what he read, and ours overwrites nothing of his.
    let made: Vec<String> = log.records[from..base]
        .iter()
        .flat_map(|c| &c.diff.changes)
        .filter(|ch| ch.change == fin_core::ChangeKind::Added)
        .map(|ch| ch.id.clone())
        .collect();
    if left.as_ref().map(|p| strip(p, &made)) == right.as_ref().map(|p| strip(p, &made)) {
        return Ok(Case::Checked);
    }
    // A ripple of ours moves what bob's records name after it: replaying them unmapped is no
    // commutation (that needs them rebased over ours); the position reads judge those.
    if !own.diff.shifts.is_empty() {
        return Ok(Case::Rippled);
    }
    let excused = sent
        .ops
        .iter()
        .filter_map(placed)
        .any(|(track, p)| (from + 1..=base).any(|rev| appended_under(log, rev, &track, p)));
    prop_assert!(
        excused,
        "seen {seen} from {from} base {base}\nT {:?}\nrecords {:?}\nleft {}\nright {}",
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

/// The share of cases, in percent, that must reach the commutation check.
const CHECKED_MIN: usize = 15;

/// A write the judgment passes commutes with the window it was judged over (the oracle of
/// [`commutes`]): no other author's record before it changed what it means. Histories mix
/// alice's and bob's records and put-backs (undos); the base is below the head.
#[test]
fn a_passed_write_commutes_with_the_window() {
    use std::cell::Cell;
    let config = prop_config(512);
    let cases = config.cases as usize;
    let mut runner = proptest::test_runner::TestRunner::new(config);
    let strategy = (
        shape(),
        prop::collection::vec(g_any(), 2..10),
        prop::collection::vec(prop::bool::weighted(0.25), 1..8),
        prop::collection::vec(prop::bool::weighted(0.2), 1..8),
        prop::collection::vec(g_edit(), 1..3),
        (any::<usize>(), any::<usize>()),
    );
    let (checked, refused) = (Cell::new(0usize), Cell::new(0usize));
    runner
        .run(&strategy, |(s, gs, alice, undo, ours, wb)| {
            let log = mixed(&base4c(&s), &gs, &alice, &undo);
            match commutes(&log, wb, &ours)? {
                Case::Checked => checked.set(checked.get() + 1),
                Case::Refused => refused.set(refused.get() + 1),
                Case::Appended | Case::Rippled | Case::Skipped => {}
            }
            Ok(())
        })
        .unwrap();
    eprintln!(
        "{cases} cases: {} checked to commute, {} refused",
        checked.get(),
        refused.get()
    );
    assert!(
        checked.get() * 100 >= cases * CHECKED_MIN,
        "only {} of {cases} cases reached the check",
        checked.get()
    );
}
