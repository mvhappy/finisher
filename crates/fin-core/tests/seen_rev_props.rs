//! Properties of the seen-rev judgment (arch D41, #303; `rebase::seen`), on random histories
//! (`common::gen4c`): what it never refuses, that the states it judges are the branch's, and
//! that a write it lets through means what its author saw.

mod common;
mod seen_oracle;
mod seen_support;

use common::gen4c::{G, Shape, World, base4c, g_any, g_edit, shape};
use common::*;
use fin_core::{ApplyMode, MemIds, Project, apply_tx_mode};
use proptest::prelude::*;
use proptest::test_runner::TestRunner;
use seen_oracle::*;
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

/// `config` without a failure file: these runners are driven by hand.
fn quiet(config: proptest::test_runner::Config) -> proptest::test_runner::Config {
    proptest::test_runner::Config {
        failure_persistence: None,
        ..config
    }
}

/// The share of a run's cases a count reaches, per mille, measured over seeds 1-200 of 4096
/// cases ([`measure_shares`]; #721, re-measured with undos committed as internal applies,
/// #729, with a rippling write of ours checked exactly, #726, and with an unjudged record of
/// alice's above bob's compared, #746, at 4096 cases only, and with undos planned as the store
/// plans them, #745, which moved linked moves' checked by 0.1‰ and no other; then over seeds
/// 1-300 with alice's own copies in the histories, #760, which moved no share past a
/// deviation): its mean and standard deviation. In the comments by each, the least of those runs
/// (2.4-3.1 deviations below the mean), and the deviation measured over seeds 1-400 of 512
/// cases, which the 4096 one predicts (times √8) within 10%, but for placements' checked
/// (17%), whose larger one is kept.
#[derive(Clone, Copy)]
struct Share {
    mean: f64,
    sd: f64,
}

const fn share(mean: f64, sd: f64) -> Share {
    Share { mean, sd }
}

/// Mixed histories ([`run_mixed`]) reaching the check: re-measured with #724's range ops
/// (which `mixed` draws too) over seeds 1-200 of 4096: mean 251.5‰, least 224.1‰, deviation
/// 6.8‰ (binomial 6.8‰); kept 7.3‰, so the least run stays above the floor at 4096 as well.
const MIXED_CHECKED: Share = share(251.5, 7.3);
/// Mixed histories hoisting alice's records: re-measured there, mean 52.1‰, least 43.5‰,
/// deviation 3.2‰; kept 3.7‰ (binomial 3.5‰).
const MIXED_HOISTED: Share = share(52.1, 3.7);
/// Placements ([`run_places`]) reaching the check: least 181.6‰; 18.8‰ at 512, kept (√8 x
/// 6.6), not the 6.4‰ measured at 4096.
const PLACED_CHECKED: Share = share(201.2, 6.6);
/// Placements hoisting alice's records: least 26.9‰; 8.4‰ at 512.
const PLACED_HOISTED: Share = share(34.9, 3.0);
/// Placements checking a write of ours that ripples against a record of bob's its ripples
/// moved (`seen_oracle::take_carried`, #726): least 4.2‰. Its floor is 0 at 512 cases; it
/// binds at 4096 ([`measure_shares`]).
const PLACED_CARRIED: Share = share(7.0, 1.2);
/// Linked moves ([`run_linked`]) reaching the check: least 74.2‰; 13.1‰ at 512.
const LINKED_CHECKED: Share = share(85.2, 4.3);
/// Linked-move histories hoisting alice's records: least 6.1‰; 4.6‰ at 512.
const LINKED_HOISTED: Share = share(10.2, 1.5);
/// Linked moves the judge passes, compared with a record of bob's: least 6.8‰; 4.9‰ at 512.
const LINKED_PASSED: Share = share(11.0, 1.7);
/// Put-backs ([`run_put_back`]) reaching the check: least 132.3‰. The deviation is the
/// binomial one (5.5‰ at 145.9‰), as these 300 runs gave. #746 moved it from 228.4‰:
/// alice's undo there lies above bob's record, so it is compared as his, and ours meeting what
/// it put back is refused (refused 192.7‰; 193.2‰ with #760, whose own copy there lies above
/// bob's record too, and is compared).
const PUT_BACK_CHECKED: Share = share(145.9, 5.5);

/// The most cases, in percent, a run may excuse without the full check (enabled, depends,
/// reindexed, renamed, copied, met, rippled): more means the oracle checks less than it claims.
/// Measured at most 0.37% over seeds 1-200 of 4096 cases (mixed), 0.78% over seeds 1-400 of 512
/// (#729); the rippled ones, which #726 narrowed to what cannot be carried, at most 0.1%
/// (placement).
const EXCUSED_MAX: usize = 2;

/// The most rippled cases, per mille, give or take three cases: their own cap, since
/// [`EXCUSED_MAX`] is set by the others and would let them grow tenfold unseen. Measured at most
/// 1.0‰ over seeds 1-200 of 4096 cases (placement; #726).
const RIPPLED_MAX: usize = 5;

/// The most, in percent, of the cases whose alice's records would hoist that the gate sends to
/// the baseline (`seen_oracle::passes_at_seen`), give or take three cases: more means the gate,
/// not the judge, decides the cases. Measured at most 24.1% over seeds 1-200 of 4096 cases
/// (`run_linked`; placement 13.7%, mixed 8.1%; #746).
const GATED_SHARE_MAX: usize = 40;

/// The most undos the planner refuses in a run's histories, per mille of its cases
/// (`seen_oracle::Undos::refused`): `mixed` plans each undo as the store does
/// (`history::plan_undo`, #745), and one it cannot carry over the other author's records since
/// (`CONFLICT`: he removed what it puts back, set what it sets, …) is not committed; the author
/// writes another record instead. More means the runners reach fewer undos than they claim.
/// Measured at most 1.03% over seeds 1-200 of 4096 cases (placement, mean 0.53%; mixed at most
/// 0.61%, linked 0.66%, put-backs none). Before #745 `mixed` committed the raw inverse unrebased
/// and dropped it only when it did not apply (at most 0.93%, placement); the planner commits
/// ops other than the raw inverse in 0.03-0.1% of cases (`Undos::rebased`) and plans undos over
/// the other author's records in 9.2% of mixed cases, 2.7% of placements, 0.7% of linked moves.
/// The cap is per mille, give or take three cases, at about 1.5× the most measured, so a
/// planner regression shows.
const REFUSED_MAX: usize = 15;

/// A floor on a count measured at `share` of a run of `cases`: its mean less four standard
/// deviations at that many cases (the measured one, which falls as 1/√cases). Four, not three:
/// the least of 200 runs sits up to 3.1 deviations below the mean (3.3 in #721), so that three
/// would trip about once in a thousand runs per floor; four holds at 512 cases as at 4096.
fn floor(cases: usize, share: Share) -> usize {
    let sd = share.sd * (4096.0 / cases as f64).sqrt();
    ((share.mean - 4.0 * sd) * cases as f64 / 1000.0).max(0.0) as usize
}

/// How the cases of a run came out.
#[derive(Debug, Default)]
struct Tally {
    checked: usize,
    refused: usize,
    rippled: usize,
    met: usize,
    copied: usize,
    appended: usize,
    enabled: usize,
    reindexed: usize,
    depends: usize,
    renamed: usize,
    /// Closes of ours a linked move of bob's was mapped through (`Case::LinkedMapped`).
    linked_mapped: usize,
    /// Cases whose alice's records would have hoisted but one fails the judge at `seen`
    /// (`seen_oracle::take_gated`): judged on the unhoisted baseline (#702).
    gated: usize,
    /// Cases whose alice's records were hoisted below bob's (`seen_oracle::take_hoisted`).
    hoisted: usize,
    /// Cases sending a linked move the judge passed (`seen_oracle::take_linked`).
    linked: usize,
    /// Cases checking a write of ours that ripples against a record of bob's whose places its
    /// ripples moved (`seen_oracle::take_carried`, #726).
    carried: usize,
    /// Cases checked against an undo (or redo) of a slide (`seen_oracle::undoes_a_slide`,
    /// #729): one of the records the check replayed or hoisted (`seen_oracle::take_compared`).
    slide_undone: usize,
    /// How the histories' undos came out (`seen_oracle::take_undos`).
    undos: Undos,
}

impl Tally {
    /// Checks a run of `cases`: at least `min` cases reached the check, few were excused
    /// without it, the planner refused few undos.
    fn check(&self, what: &str, cases: usize, min: usize) {
        assert!(
            self.checked >= min,
            "only {} of {cases} {what} cases reached the check (floor {min})",
            self.checked
        );
        let excused = self.enabled
            + self.depends
            + self.reindexed
            + self.renamed
            + self.copied
            + self.met
            + self.rippled;
        assert!(
            self.rippled * 1000 <= cases * RIPPLED_MAX + 3000,
            "{} of {cases} {what} cases rippled without the exact check: {self:?}",
            self.rippled
        );
        assert!(
            excused * 100 <= cases * EXCUSED_MAX,
            "{excused} of {cases} {what} cases excused without the check: {self:?}"
        );
        assert!(
            self.linked_mapped * 1000 <= cases * LINKED_MAPPED_MAX,
            "{} of {cases} {what} cases excused as a linked move mapped through a close: {self:?}",
            self.linked_mapped
        );
        assert!(
            self.undos.refused * 1000 <= cases * REFUSED_MAX + 3000,
            "{} undos the planner refused in {cases} {what} cases: {self:?}",
            self.undos.refused
        );
    }

    /// Checks the hoisting of a run: at least `min` cases hoisted alice's records, and the gate
    /// sent at most [`GATED_SHARE_MAX`] of those that would hoist to the baseline.
    fn check_hoist(&self, what: &str, min: usize) {
        assert!(
            self.hoisted >= min,
            "only {} {what} cases hoisted (floor {min}): {self:?}",
            self.hoisted
        );
        assert!(
            self.gated * 100 <= (self.gated + self.hoisted) * GATED_SHARE_MAX + 300,
            "{} of {} {what} cases that would hoist unhoisted by the gate: {self:?}",
            self.gated,
            self.gated + self.hoisted
        );
    }
}

/// The oracle's per-thread counts since the last call.
struct Counts(usize, usize, usize, usize, Undos);

fn take_counts() -> Counts {
    Counts(
        take_gated(),
        take_hoisted(),
        take_linked(),
        take_carried(),
        take_undos(),
    )
}

impl Counts {
    fn into_tally(self, t: Tally) -> Tally {
        Tally {
            gated: self.0,
            hoisted: self.1,
            linked: self.2,
            carried: self.3,
            undos: self.4,
            ..t
        }
    }
}

/// Counts case `c` of `log`.
fn tally(t: &std::cell::RefCell<Tally>, log: &Log, c: Case) {
    let mut t = t.borrow_mut();
    let compared = take_compared();
    match c {
        Case::Checked => {
            t.checked += 1;
            if compared.iter().any(|&r| undoes_a_slide(&log.records[r])) {
                t.slide_undone += 1;
            }
        }
        Case::Refused => t.refused += 1,
        Case::Rippled => t.rippled += 1,
        Case::Met => t.met += 1,
        Case::Copied => t.copied += 1,
        Case::Appended => t.appended += 1,
        Case::Enabled => t.enabled += 1,
        Case::Reindexed => t.reindexed += 1,
        Case::Depends => t.depends += 1,
        Case::Renamed => t.renamed += 1,
        Case::LinkedMapped => t.linked_mapped += 1,
        Case::Skipped => {}
    }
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
        copies(),
    );
    take_counts();
    let t = std::cell::RefCell::new(Tally::default());
    runner
        .run(&strategy, |(s, gs, alice, undo, ours, (w, b), copy)| {
            let log = mixed_with(&base4c(&s), &gs, &alice, &undo, &copy);
            let n = log.records.len();
            if n == 0 {
                return Ok(());
            }
            // The base one or two records below the head, the cursor in its lower half.
            let base = n.saturating_sub(1 + b % 2);
            let seen = w % (base / 2 + 1);
            tally(&t, &log, commutes(&log, (seen, base), &ours)?);
            Ok(())
        })
        .map_err(|e| e.to_string())?;
    Ok(take_counts().into_tally(t.into_inner()))
}

/// Which of alice's records [`mixed_with`] commits as her own copies (#760).
fn copies() -> impl Strategy<Value = Vec<bool>> {
    prop::collection::vec(prop::bool::weighted(0.25), 1..8)
}

/// Placing edits on few items of the clip tracks (`t1`, `t2`, `t4`): ripples, lifts, trims,
/// overwrites and linked moves, so that bob's records and ours meet one place (#635).
fn g_place() -> impl Strategy<Value = G> {
    let t = || prop_oneof![Just(0usize), Just(1), Just(3)];
    let k = || 0usize..3;
    prop_oneof![
        4 => (t(), prop::option::of(k()), -6i64..30, 3i64..30, any::<bool>())
            .prop_map(|(t, k, off, len, overwrite)| G::Insert { t, k, off, len, overwrite, kind: 0 }),
        3 => (t(), k(), prop::bool::weighted(0.7)).prop_map(|(t, k, lift)| G::Delete { t, k, lift }),
        2 => (t(), k(), any::<bool>(), prop_oneof![-12i64..=-1, 1i64..=12], 0u8..4)
            .prop_map(|(t, k, start, n, mode)| G::Trim { t, k, start, n, mode }),
        3 => (t(), k(), t(), prop::option::of(k()), -12i64..30, any::<bool>())
            .prop_map(|(t, k, to, at, off, overwrite)| G::Move { t, k, to, at, off, overwrite }),
        1 => (k(), t(), prop::option::of(k())).prop_map(|(k, to, at)| G::MoveLinked { k, to, at }),
        1 => (t(), k(), prop_oneof![-8i64..=-1, 1i64..=8]).prop_map(|(t, k, n)| G::Slide { t, k, n }),
        1 => (t(), k(), any::<bool>()).prop_map(|(t, k, lift)| G::Remove { t, k, lift }),
        1 => (k(), any::<bool>()).prop_map(|(k, lift)| G::Restore { k, fresh: false, lift }),
    ]
}

/// Runs the commutation property over histories of placing edits ([`g_place`]) with
/// `runner`: the window's records and ours meet on a track far more often than in
/// [`run_mixed`].
fn run_places(runner: &mut TestRunner) -> Result<Tally, String> {
    let strategy = (
        shape(),
        prop::collection::vec(g_place(), 2..7),
        prop::collection::vec(prop::bool::weighted(0.25), 1..6),
        prop::collection::vec(prop::bool::weighted(0.15), 1..6),
        prop::collection::vec(g_place(), 1..3),
        (any::<usize>(), any::<usize>()),
        copies(),
    );
    take_counts();
    let t = std::cell::RefCell::new(Tally::default());
    runner
        .run(&strategy, |(s, gs, alice, undo, ours, (w, b), copy)| {
            let log = mixed_with(&base4c(&s), &gs, &alice, &undo, &copy);
            let n = log.records.len();
            if n == 0 {
                return Ok(());
            }
            let base = n.saturating_sub(b % 2);
            let seen = w % (base / 2 + 1);
            tally(&t, &log, commutes(&log, (seen, base), &ours)?);
            Ok(())
        })
        .map_err(|e| e.to_string())?;
    Ok(take_counts().into_tally(t.into_inner()))
}

/// Runs the commutation property over linked moves with `runner`: the first clips of `t1` and
/// `t2` linked, bob's and alice's records (and their undos) edits on those tracks that shift
/// nothing (lifts, roll, overwrite and strict trims, overwrite inserts and moves), and ours an
/// overwrite move of one of their first items. A member then often lands where bob changed what alice read,
/// with no shift of his on a track the move places on: the oracle reads it as any place
/// ([`seen_oracle`]'s `shifted_linked`), which the general runners seldom reach (#702).
fn run_linked(runner: &mut TestRunner) -> Result<Tally, String> {
    let lens = || prop::collection::vec(12i64..60, 1..4);
    let shape = (lens(), lens(), any::<bool>()).prop_map(|(a, b, transitions)| Shape {
        lens: vec![a, b, vec![]],
        linked: true,
        transitions,
        captions: 0,
        effects: false,
        pinned: false,
    });
    let t = || prop_oneof![Just(0usize), Just(1)];
    let k = || 0usize..3;
    let off = || -12i64..30;
    let edit = prop_oneof![
        3 => (t(), k()).prop_map(|(t, k)| G::Delete { t, k, lift: true }),
        2 => (t(), k(), any::<bool>(), prop_oneof![-12i64..=-1, 1i64..=12], 1u8..4)
            .prop_map(|(t, k, start, n, mode)| G::Trim { t, k, start, n, mode }),
        2 => (t(), prop::option::of(k()), off(), 3i64..30).prop_map(|(t, k, off, len)| {
            G::Insert { t, k, off, len, overwrite: true, kind: 0 }
        }),
        1 => (t(), k(), t(), prop::option::of(k()), off()).prop_map(|(t, k, to, at, off)| {
            G::Move { t, k, to, at, off, overwrite: true }
        }),
    ];
    let ours =
        (t(), 0usize..2, t(), prop::option::of(k()), off()).prop_map(|(t, k, to, at, off)| {
            G::Move {
                t,
                k,
                to,
                at,
                off,
                overwrite: true,
            }
        });
    let strategy = (
        shape,
        prop::collection::vec(edit, 1..5),
        prop::collection::vec(prop::bool::weighted(0.2), 1..5),
        prop::collection::vec(prop::bool::weighted(0.15), 1..5),
        ours,
        (any::<usize>(), any::<usize>()),
        copies(),
    );
    take_counts();
    let t = std::cell::RefCell::new(Tally::default());
    runner
        .run(&strategy, |(s, gs, alice, undo, ours, (w, b), copy)| {
            let log = mixed_with(&base4c(&s), &gs, &alice, &undo, &copy);
            let n = log.records.len();
            if n == 0 {
                return Ok(());
            }
            let base = n.saturating_sub(b % 2);
            let seen = w % (base / 2 + 1);
            tally(&t, &log, commutes(&log, (seen, base), &[ours])?);
            Ok(())
        })
        .map_err(|e| e.to_string())?;
    Ok(take_counts().into_tally(t.into_inner()))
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
    let strategy = (
        shape(),
        edit(),
        take,
        prop::collection::vec(edit(), 1..3),
        prop::bool::weighted(0.25),
    );
    take_counts();
    let t = std::cell::RefCell::new(Tally::default());
    runner
        .run(&strategy, |(s, x, a, ours, copy)| {
            let log = mixed_with(
                &base4c(&s),
                &[x, a.clone(), a],
                &[false, true, true],
                &[false, false, true],
                &[false, copy, false],
            );
            if log.records.len() == 3 && log.records[2].tx.author == "alice" {
                tally(&t, &log, commutes(&log, (0, 3), &ours)?);
            }
            Ok(())
        })
        .map_err(|e| e.to_string())?;
    Ok(take_counts().into_tally(t.into_inner()))
}

/// How [`run_closes`] came out: cases whose write closes a range that the judge passed and
/// the oracle checked exactly (`seen_oracle::closes`), and the refused ones.
#[derive(Debug, Default)]
struct Closes {
    checked: usize,
    refused: usize,
    linked_mapped: usize,
    rippled: usize,
    /// Passed and excused without the exact check (appended, depends, enabled, reindexed,
    /// renamed, copied, met): capped at [`CLOSE_EXCUSED_MAX`].
    excused: usize,
}

/// Runs the commutation property over writes that close a range ([`g_place`] histories; ours a
/// `track.closeRange` on a clip track, after an optional placing edit) with `runner`: the
/// oracle checks them exactly, with no `Rippled` excuse (lane C, #726).
fn run_closes(runner: &mut TestRunner) -> Result<Closes, String> {
    let t = || prop_oneof![Just(0usize), Just(1), Just(3)];
    let close =
        (t(), prop::option::of(0usize..3), -6i64..30, 1i64..60).prop_map(|(t, k, off, len)| {
            G::Range {
                t,
                k,
                off,
                len,
                open: false,
            }
        });
    let strategy = (
        shape(),
        prop::collection::vec(g_place(), 2..7),
        prop::collection::vec(prop::bool::weighted(0.25), 1..6),
        prop::collection::vec(prop::bool::weighted(0.15), 1..6),
        (prop::option::of(g_place()), close),
        (any::<usize>(), any::<usize>()),
    );
    take_closed();
    let out = std::cell::RefCell::new(Closes::default());
    runner
        .run(&strategy, |(s, gs, alice, undo, (first, close), (w, b))| {
            let log = mixed(&base4c(&s), &gs, &alice, &undo);
            let n = log.records.len();
            if n == 0 {
                return Ok(());
            }
            let base = n.saturating_sub(b % 2);
            let seen = w % (base / 2 + 1);
            let ours: Vec<G> = first.into_iter().chain([close]).collect();
            let c = commutes(&log, (seen, base), &ours)?;
            let closed = take_closed() > 0;
            let mut o = out.borrow_mut();
            match c {
                Case::Checked if closed => o.checked += 1,
                Case::Refused => o.refused += 1,
                Case::LinkedMapped => o.linked_mapped += 1,
                Case::Rippled => o.rippled += 1,
                Case::Checked | Case::Skipped => {}
                Case::Appended
                | Case::Depends
                | Case::Enabled
                | Case::Reindexed
                | Case::Renamed
                | Case::Copied
                | Case::Met => o.excused += 1,
            }
            Ok(())
        })
        .map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

/// A passed write that closes a range commutes with the window exactly ([`run_closes`]).
#[test]
fn a_passed_close_commutes_with_the_window() {
    let config = quiet(prop_config(512));
    let cases = config.cases as usize;
    let t = run_closes(&mut TestRunner::new(config)).unwrap();
    eprintln!("{cases} close cases: {t:?}");
    assert!(t.checked * 1000 >= cases * CLOSED_CHECKED, "{t:?}");
    assert!(t.linked_mapped * 1000 <= cases * LINKED_MAPPED_MAX, "{t:?}");
    assert!(t.rippled * 1000 <= cases * RIPPLED_MAX + 3000, "{t:?}");
    assert!(
        t.excused * 1000 <= cases * CLOSE_EXCUSED_MAX + 3000,
        "{t:?}"
    );
}

/// The most, in ‰ of a run's cases, the oracle may excuse as a linked move of bob's mapped
/// through a close of ours (`Case::LinkedMapped`, produced by the fixed case
/// `seen_oracle::closes::a_linked_move_onto_the_closed_track_is_linked_mapped`): measured at
/// most 3 of 4096 close cases (0.7‰) over seeds 1-200 (#724).
const LINKED_MAPPED_MAX: usize = 5;

/// The most close cases, per mille, give or take three cases, the oracle may excuse without
/// the exact check (appended, depends, enabled, reindexed, renamed, copied, met): their own
/// cap, since [`EXCUSED_MAX`] (2%) sits far above them. Measured at most 1.5‰ over seeds 1-700
/// of 4096 cases (#724).
const CLOSE_EXCUSED_MAX: usize = 3;

/// Closes the judge passed and the oracle checked exactly, in ‰ of [`run_closes`]' cases: at
/// least this many. Measured over seeds 1-200 of 4096 cases (#724, with a closed range read
/// back through an append, close seed 10): mean 256.8‰, deviation 6.8‰, least 243.7‰; the
/// binomial deviation at 512 cases is 19‰, and this floor sits four of them below.
const CLOSED_CHECKED: usize = 170;

/// A write the judgment passes commutes with the window it was judged over (the oracle of
/// [`commutes`]): no other author's record before it changed what it means. Histories mix
/// alice's and bob's records and put-backs (undos); the base is below the head.
#[test]
fn a_passed_write_commutes_with_the_window() {
    let config = quiet(prop_config(512));
    let cases = config.cases as usize;
    let t = run_mixed(&mut TestRunner::new(config)).unwrap();
    eprintln!("{cases} cases: {t:?}");
    t.check("mixed", cases, floor(cases, MIXED_CHECKED));
    t.check_hoist("mixed", floor(cases, MIXED_HOISTED));
}

/// A passed write that places (inserts, moves, puts back) commutes with the window, over
/// histories of placing edits ([`run_places`]).
#[test]
fn a_passed_placement_commutes_with_the_window() {
    let config = quiet(prop_config(512));
    let cases = config.cases as usize;
    let t = run_places(&mut TestRunner::new(config)).unwrap();
    eprintln!("{cases} placement cases: {t:?}");
    t.check("placement", cases, floor(cases, PLACED_CHECKED));
    t.check_hoist("placement", floor(cases, PLACED_HOISTED));
    let min = floor(cases, PLACED_CARRIED);
    assert!(
        t.carried >= min,
        "only {} placements carried bob's records through ours' ripples (floor {min}): {t:?}",
        t.carried
    );
}

/// A passed linked move commutes with the window, over [`run_linked`] histories. Most cases
/// are skipped (ours does not realise) or refused: 7.3-9.9% reach the check, 0.7-1.7% send a
/// linked move the judge passes and compare it (#721, #729; floors hold at 512 cases, [`floor`],
/// where those of the hoisted and the passed are 0). 4096 cases:
/// with the judge's linked members' legs dropped, 16 of 16 seeds fail on the oracle's own
/// assertion (11 at 2048, 5 at 512).
#[test]
fn a_passed_linked_move_commutes_with_the_window() {
    let config = quiet(prop_config(4096));
    let cases = config.cases as usize;
    let t = run_linked(&mut TestRunner::new(config)).unwrap();
    eprintln!("{cases} linked cases: {t:?}");
    t.check("linked", cases, floor(cases, LINKED_CHECKED));
    t.check_hoist("linked", floor(cases, LINKED_HOISTED));
    let min = floor(cases, LINKED_PASSED);
    assert!(
        t.linked >= min,
        "only {} linked moves passed of {cases} cases (floor {min}): {t:?}",
        t.linked
    );
}

/// Bob's record below alice's own put-back is judged: a write from before bob's record that
/// changes what he changed is refused, though alice's undo put it back since.
#[test]
fn a_put_back_hides_no_earlier_record() {
    let config = quiet(prop_config(512));
    let cases = config.cases as usize;
    let t = run_put_back(&mut TestRunner::new(config)).unwrap();
    eprintln!("{cases} put-back cases: {t:?}");
    t.check("put-back", cases, floor(cases, PUT_BACK_CHECKED));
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

/// The runners reach undos of slides (#729): `mixed` commits undos as internal applies, so a
/// slide's inverse, naming its sides, is committed, and a write is checked against it. One
/// fixed seed, 2048 cases of mixed histories and of placements (2.0‰ and 2.2‰ of cases
/// over seeds 1-20 of 4096: about 4 each).
#[test]
fn the_oracle_checks_undos_of_slides() {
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
    for (what, t) in [
        ("mixed", run_mixed(&mut runner()).unwrap()),
        ("placement", run_places(&mut runner()).unwrap()),
    ] {
        eprintln!("{what}: {t:?}");
        assert!(
            t.undos.slides > 0 && t.slide_undone > 0,
            "{what}: no undo of a slide checked: {t:?}"
        );
    }
}

/// Measures the runners' shares ([`Share`], #721): each runner over seeds `SEEN_SEEDS` (`a-b`,
/// 1-200 by default) of `PROPTEST_CASES` cases (4096) on `SEEN_THREADS` threads (6). Prints
/// each count's mean, standard deviation and least per mille, the most excused and gated, and
/// each failing seed's minimal case; fails when one does. By hand, in release:
/// `cargo test --release -p fin-core --test seen_rev_props measure_shares -- --ignored
/// --nocapture`.
#[test]
#[ignore]
fn measure_shares() {
    use proptest::test_runner::{RngAlgorithm, TestRng};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU64, Ordering};
    type Run = fn(&mut TestRunner) -> Result<Tally, String>;
    let runners: [(&str, Run); 4] = [
        ("mixed", run_mixed),
        ("placement", run_places),
        ("linked", run_linked),
        ("put-back", run_put_back),
    ];
    let env = |k: &str| std::env::var(k).ok();
    let (lo, hi): (u64, u64) = env("SEEN_SEEDS")
        .and_then(|s| {
            let (a, b) = s.split_once('-')?;
            Some((a.parse().ok()?, b.parse().ok()?))
        })
        .unwrap_or((1, 200));
    let threads: usize = env("SEEN_THREADS")
        .and_then(|s| s.parse().ok())
        .unwrap_or(6);
    let cases = prop_config(4096).cases as usize;
    let next = AtomicU64::new(lo);
    let got = Mutex::new(Vec::new());
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| {
                loop {
                    let seed = next.fetch_add(1, Ordering::Relaxed);
                    if seed > hi {
                        break;
                    }
                    let mut bytes = [0u8; 32];
                    bytes[..8].copy_from_slice(&seed.to_le_bytes());
                    for (i, (_, run)) in runners.iter().enumerate() {
                        let rng = TestRng::from_seed(RngAlgorithm::ChaCha, &bytes);
                        let config = quiet(prop_config(4096));
                        let t = run(&mut TestRunner::new_with_rng(config, rng));
                        got.lock().unwrap().push((i, seed, t));
                    }
                }
            });
        }
    });
    let mut got = got.into_inner().unwrap();
    got.sort_by_key(|(i, seed, _)| (*i, *seed));
    type Count = fn(&Tally) -> usize;
    let counts: [(&str, Count); 15] = [
        ("checked", |t| t.checked),
        ("refused", |t| t.refused),
        ("rippled", |t| t.rippled),
        ("carried", |t| t.carried),
        ("hoisted", |t| t.hoisted),
        ("linked", |t| t.linked),
        ("slide undone", |t| t.slide_undone),
        ("undos", |t| t.undos.committed),
        ("client-refused undos", |t| t.undos.client_refused),
        ("undos of slides", |t| t.undos.slides),
        ("planner-refused undos", |t| t.undos.refused),
        ("undos over others' records", |t| t.undos.over),
        ("rebased undos", |t| t.undos.rebased),
        ("own copies", |t| t.undos.copies),
        ("excused", |t| {
            t.enabled + t.depends + t.reindexed + t.renamed + t.copied + t.met + t.rippled
        }),
    ];
    let mut failed = 0;
    for (i, (what, _)) in runners.iter().enumerate() {
        let ok: Vec<&Tally> = got
            .iter()
            .filter(|(j, _, _)| *j == i)
            .filter_map(|(_, _, t)| t.as_ref().ok())
            .collect();
        for (_, seed, t) in got.iter().filter(|(j, _, _)| *j == i) {
            if let Err(e) = t {
                failed += 1;
                eprintln!("FAILED {what} seed {seed}: {e}");
            }
        }
        eprintln!(
            "{what}: {} of {} seeds passed, {cases} cases",
            ok.len(),
            hi - lo + 1
        );
        for (name, count) in counts {
            let ms: Vec<f64> = ok
                .iter()
                .map(|t| count(t) as f64 * 1000.0 / cases as f64)
                .collect();
            let n = ms.len().max(2) as f64;
            let mean = ms.iter().sum::<f64>() / ms.len().max(1) as f64;
            let sd = (ms.iter().map(|m| (m - mean).powi(2)).sum::<f64>() / (n - 1.0)).sqrt();
            let least = ms.iter().copied().reduce(f64::min).unwrap_or(0.0);
            let most = ms.iter().copied().fold(0f64, f64::max);
            eprintln!("  {name}: mean {mean:.1}‰ sd {sd:.1}‰ least {least:.1}‰ most {most:.1}‰");
        }
        let gated = ok
            .iter()
            .filter(|t| t.gated + t.hoisted > 0)
            .map(|t| t.gated as f64 * 100.0 / (t.gated + t.hoisted) as f64)
            .fold(0f64, f64::max);
        eprintln!("  gated share: most {gated:.1}%");
    }
    assert_eq!(failed, 0, "{failed} runs failed");
}

/// Measures [`run_closes`] like [`measure_shares`]: seeds `SEEN_SEEDS` (1-200 by default, less
/// those in `SEEN_SKIP`, comma-separated) of `PROPTEST_CASES` cases (4096) on `SEEN_THREADS`
/// threads (6). Prints each count's mean and extremes per mille and each failing seed; fails
/// when one does. By hand, in release: `cargo test --release -p fin-core --test seen_rev_props
/// measure_closes -- --ignored --nocapture`.
#[test]
#[ignore]
fn measure_closes() {
    use proptest::test_runner::{RngAlgorithm, TestRng};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU64, Ordering};
    let env = |k: &str| std::env::var(k).ok();
    let (lo, hi): (u64, u64) = env("SEEN_SEEDS")
        .and_then(|s| {
            let (a, b) = s.split_once('-')?;
            Some((a.parse().ok()?, b.parse().ok()?))
        })
        .unwrap_or((1, 200));
    let skip: Vec<u64> = env("SEEN_SKIP")
        .map(|s| s.split(',').filter_map(|x| x.trim().parse().ok()).collect())
        .unwrap_or_default();
    let threads: usize = env("SEEN_THREADS")
        .and_then(|s| s.parse().ok())
        .unwrap_or(6);
    let cases = prop_config(4096).cases as usize;
    let next = AtomicU64::new(lo);
    let got = Mutex::new(Vec::new());
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| {
                loop {
                    let seed = next.fetch_add(1, Ordering::Relaxed);
                    if seed > hi {
                        break;
                    }
                    if skip.contains(&seed) {
                        continue;
                    }
                    let mut bytes = [0u8; 32];
                    bytes[..8].copy_from_slice(&seed.to_le_bytes());
                    let rng = TestRng::from_seed(RngAlgorithm::ChaCha, &bytes);
                    let config = quiet(prop_config(4096));
                    let t = run_closes(&mut TestRunner::new_with_rng(config, rng));
                    got.lock().unwrap().push((seed, t));
                }
            });
        }
    });
    let mut got = got.into_inner().unwrap();
    got.sort_by_key(|(seed, _)| *seed);
    let mut failed = 0;
    for (seed, t) in &got {
        match t {
            Err(e) => {
                failed += 1;
                eprintln!("FAILED closes seed {seed}: {e}");
            }
            Ok(t) if t.excused * 1000 > cases * CLOSE_EXCUSED_MAX + 3000 => {
                failed += 1;
                eprintln!("FAILED closes seed {seed}: excused over the cap: {t:?}");
            }
            Ok(_) => {}
        }
    }
    let ok: Vec<&Closes> = got.iter().filter_map(|(_, t)| t.as_ref().ok()).collect();
    eprintln!(
        "closes: {} of {} seeds passed, {cases} cases",
        ok.len(),
        got.len()
    );
    type Count = fn(&Closes) -> usize;
    let counts: [(&str, Count); 5] = [
        ("checked", |t| t.checked),
        ("refused", |t| t.refused),
        ("linked mapped", |t| t.linked_mapped),
        ("rippled", |t| t.rippled),
        ("excused", |t| t.excused),
    ];
    for (name, count) in counts {
        let ms: Vec<f64> = ok
            .iter()
            .map(|t| count(t) as f64 * 1000.0 / cases as f64)
            .collect();
        let mean = ms.iter().sum::<f64>() / ms.len().max(1) as f64;
        let least = ms.iter().copied().reduce(f64::min).unwrap_or(0.0);
        let most = ms.iter().copied().fold(0f64, f64::max);
        eprintln!("  {name}: mean {mean:.1}‰ least {least:.1}‰ most {most:.1}‰");
    }
    assert_eq!(failed, 0, "{failed} runs failed");
}

/// `measure_closes` seed 504's minimal case: on `t2` (c1|c2|c3), bob appends c4, undoes it, alice
/// inserts at 0 and bob redoes c4 (a ripple restore). Ours closes `t2` past c2 at seen 1, base 4.
#[test]
fn close_seed_504() {
    let s = Shape {
        lens: vec![vec![], vec![12, 12, 50], vec![]],
        linked: false,
        transitions: false,
        captions: 0,
        effects: false,
        pinned: false,
    };
    let ins = |t| G::Insert {
        t,
        k: None,
        off: 0,
        len: 3,
        overwrite: false,
        kind: 0,
    };
    let first = G::Insert {
        t: 1,
        k: Some(0),
        off: 0,
        len: 3,
        overwrite: false,
        kind: 0,
    };
    let gs = [ins(1), ins(0), first, ins(0)];
    let log = mixed(&base4c(&s), &gs, &[false, false, true], &[true]);
    assert_eq!(log.records.len(), 4);
    // Alice's insert (r2) is hoisted below bob's undo (r1) and redo (r3).
    let (seen, base) = (1, 4);
    let close = G::Range {
        t: 1,
        k: Some(2),
        off: 5,
        len: 55,
        open: false,
    };
    let c = commutes(&log, (seen, base), &[close]).unwrap();
    assert!(matches!(c, Case::Checked), "{c:?}");
    assert!(take_compared().contains(&2), "r2 was not hoisted");
}

/// `measure_closes` seed 52's minimal case (on #789's per-position rule without `Plan::range`).
/// Bob ripple-appends on `t4` (r0), ripple-removes c4 (u1); alice overwrite-moves c3 to `t2`
/// (r2); bob restores c4 (r3) and inserts on `t1` (r4). Ours, seen 1, base 5, ripple-moves c3
/// to `t4` at 2/15, then closes `t4` [16/15, 61/30). The close's `to` and its own shift starts
/// have no span: followed to the old end past r0's append, they miss c4, which u1 removed
/// since seen. Refused; it passed, and the oracle found c4 removed below bob's records.
#[test]
fn close_seed_52() {
    let s = Shape {
        lens: vec![vec![], vec![12, 12], vec![29]],
        linked: false,
        transitions: false,
        captions: 0,
        effects: false,
        pinned: false,
    };
    let ins = |t| G::Insert {
        t,
        k: None,
        off: 0,
        len: 3,
        overwrite: false,
        kind: 0,
    };
    let gs = [
        ins(3),
        ins(0),
        G::Move {
            t: 3,
            k: 0,
            to: 1,
            at: None,
            off: 0,
            overwrite: true,
        },
        G::Delete {
            t: 0,
            k: 0,
            lift: false,
        },
        ins(0),
    ];
    let log = mixed(&base4c(&s), &gs, &[false, false, true], &[false, true]);
    assert_eq!(log.records.len(), 5);
    let first = G::Move {
        t: 1,
        k: 2,
        to: 3,
        at: None,
        off: 1,
        overwrite: false,
    };
    let close = G::Range {
        t: 3,
        k: Some(1),
        off: 28,
        len: 29,
        open: false,
    };
    let c = commutes(&log, (1, 5), &[first, close]).unwrap();
    assert!(matches!(c, Case::Refused), "{c:?}");
}
