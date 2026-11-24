//! Properties of the seen-rev judgment (arch D41, #303; `rebase::seen`), on random histories
//! (`common::gen4c`): what it never refuses, that the states it judges are the branch's, and
//! that a write it lets through means what its author saw.

mod common;
mod seen_support;

use common::gen4c::{G, Shape, World, base4c, g_edit, shape};
use common::*;
use fin_core::rebase::seen_conflicts;
use fin_core::{ApplyMode, Diff, MemIds, Project, Rational, apply_tx_mode};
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

/// `mine` realised at `base` by `author`, judged with `seen` by states: `None` expected,
/// unless `any` (then only no error, and a refusal wherever the diff judgment refuses).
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
    // Migration: the state judgment refuses at least what the diff one did, but for a
    // record that left the state as it was (a parameter set to the value it had) or made the
    // same edit as ours after the base (a pin of the same file at the same place), which the
    // diff one refused.
    let old = seen_conflicts(&t, &own.diff, &window).ok().flatten();
    // Or the diff one's track-end rule refused a change of an item that was not the last on
    // its track (`seen_end`'s documented limit: it refuses more, never less).
    let no_op = old.as_ref().is_some_and(|o| {
        let named = o.first().against_tx.as_deref();
        let since: Option<fin_core::rebase::Since> = o
            .first()
            .details
            .as_ref()
            .and_then(|d| serde_json::from_value(d["since"].clone()).ok());
        log.records
            .iter()
            .filter(|c| Some(c.tx.tx_id.as_str()) == named)
            .all(|c| {
                let prev = &log.states[c.rev as usize - 1];
                log.states[c.rev as usize] == *prev
                    || (c.rev > base && c.tx.ops == t.ops)
                    || since.as_ref().is_some_and(|s| {
                        !s.changes.is_empty() && s.changes.iter().all(|ch| not_last(prev, &ch.id))
                    })
            })
    });
    prop_assert!(
        old.is_none() || got.is_some() || no_op,
        "old {old:?}\nT {:?}\nrecords {:?}",
        t.ops,
        log.records
            .iter()
            .map(|c| (&c.tx.author, &c.tx.ops))
            .collect::<Vec<_>>()
    );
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

/// Whether record `rev` of `log` only appended to some track (as the judgment reads one:
/// every item it held unchanged, every new one at or after its old end).
fn appended(log: &Log, rev: usize) -> bool {
    let (b, a) = (&log.states[rev - 1], &log.states[rev]);
    let tracks = |p: &Project| -> Vec<fin_core::Track> {
        p.timelines
            .iter()
            .flat_map(|tl| tl.tracks.clone())
            .collect()
    };
    tracks(b).iter().any(|tb| {
        let Some(ta) = tracks(a).into_iter().find(|t| t.id == tb.id) else {
            return false;
        };
        let end = tb
            .items
            .iter()
            .filter_map(|i| i.end().ok())
            .max()
            .unwrap_or_else(Rational::zero);
        let new: Vec<_> = ta
            .items
            .iter()
            .filter(|x| !tb.items.iter().any(|i| i.id == x.id))
            .collect();
        tb.items.iter().all(|i| ta.items.contains(i))
            && !new.is_empty()
            && new.iter().all(|x| x.start >= end)
    })
}

/// Whether item `id` is on a track of `p` with another item after it.
fn not_last(p: &Project, id: &str) -> bool {
    p.timelines.iter().flat_map(|tl| &tl.tracks).any(|t| {
        t.items
            .iter()
            .position(|i| i.id == id)
            .is_some_and(|k| k + 1 < t.items.len())
    })
}

/// Our tx `t` applied at `p`, ids allocated after `ids_of`: its diff.
fn diff_at(p: &Project, ids_of: &Project, t: &fin_core::Tx) -> Option<Diff> {
    apply_tx_mode(p, t, &mut MemIds::after(ids_of), ApplyMode::Client)
        .ok()
        .map(|a| a.diff)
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
    /// exactly, and refused wherever the diff judgment refused.
    #[test]
    fn mixed_history_is_judged_without_error((s, gs, ours, a, b) in case()) {
        let log = history(&base4c(&s), &gs, &["bob", "alice"]);
        let n = log.records.len() as u64 + 1;
        judged(&log, "alice", (a % n, b % n), &ours, true)?;
    }
}

proptest! {
    #![proptest_config(prop_config(256))]
    /// Alice read state S; bob's record X followed; her tx T, planned at S·X, passes the
    /// judgment only when T means at S what it means at S·X: its diff is the same there,
    /// unless X only appended to a track (an append after an append passes, decided).
    #[test]
    fn a_passed_write_means_what_its_author_saw(
        (s, x, ours) in (shape(), g_edit(), prop::collection::vec(g_edit(), 1..3)),
    ) {
        passed_write(&s, x, &ours)?;
    }
}

/// [`a_passed_write_means_what_its_author_saw`]'s case: bob's `x` at `s`, alice's `ours`.
fn passed_write(s: &Shape, x: G, ours: &[G]) -> Result<(), TestCaseError> {
    let log = history(&base4c(s), &[x], &["bob"]);
    if log.records.len() != 1 {
        return Ok(());
    }
    let (at_s, at_sx) = (&log.states[0], &log.states[1]);
    let mut w = World::new(at_sx, MemIds::after(at_sx), false);
    let ops = w.run(ours);
    if ops.is_empty() {
        return Ok(());
    }
    let t = mine("alice", "tx-mine", 1, ops);
    // Ids allocated after both states: the same ids at both.
    let mut union = at_sx.clone();
    union.timelines.extend(at_s.timelines.iter().cloned());
    union.assets.extend(at_s.assets.clone());
    union.bins.extend(at_s.bins.clone());
    union.styles.extend(at_s.styles.clone());
    let own = diff_at(at_sx, &union, &t);
    if own.is_none() {
        return Ok(());
    }
    let got = log.judged(&t, &own.clone().unwrap(), &log.window(0, 1));
    prop_assert!(got.is_ok(), "{got:?}");
    if got.unwrap().is_none() && !appended(&log, 1) {
        let before = diff_at(at_s, &union, &t);
        prop_assert_eq!(before, own, "X {:?}\nT {:?}", log.records[0].tx.ops, t.ops);
    }
    Ok(())
}
