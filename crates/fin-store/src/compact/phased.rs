//! A compaction run through a [`StoreAccess`] (module docs of `compact`, "When" and
//! "Locking"): its folder I/O between the steps that have the store.

use std::collections::{BTreeSet, HashSet};
use std::time::Instant;

use super::manifest::Manifest;
use super::planned::{Planned, Point};
use super::state::{self, ObservePlan, Observed, Seen, State};
use super::{CompactReport, OVERTAKEN, REPLAN, RETRY, Step, TRIGGER, cleanup, finish, pack, view};
use crate::lease::activity::Binding;
use crate::names::ManifestName;
use crate::{ReadOnlyReason, Store, StoreAccess, StoreError, db};

/// Non-pack segments of `branch` that no present pack replaces, from the last import's scan.
fn unpacked(store: &Store, branch: &str) -> usize {
    let segs: Vec<_> = store
        .import
        .segrefs()
        .filter(|s| s.header().branch == branch)
        .collect();
    let replaced: HashSet<&str> = segs
        .iter()
        .filter(|s| s.header().pack)
        .flat_map(|s| s.header().replaces.iter().map(|r| r.hash.as_str()))
        .collect();
    segs.iter()
        .filter(|s| !s.header().pack && !replaced.contains(s.hash()))
        .count()
}

/// What a run remembers only while it may run (writable, `main`'s lease not lost).
fn forget(store: &mut Store) {
    store.compact.seen.clear();
    store.compact.orphans.clear();
    store.compact.claim_set = None;
    store.compact.corrupt_sets.clear();
    store.compact.supersede.forget();
}

/// Why compaction cannot run now. A twin, the project read-only (`main` held elsewhere
/// among the reasons: a follower tracks nothing) or `main`'s lease lost (by evidence, the
/// self-fence, an unreachable folder) also forget the manifests seen; the ordering rule's
/// wait does not. `main` merely not held (never taken, released, idle-released) is no reason:
/// a manifest's grace period measures how long the folder has shown it, not how long a lease
/// was held (phase 2 reads the manifest again, `Step::Gone`), and a run with work takes
/// `main` at its start ([`start`]).
fn cannot_run(store: &mut Store) -> Option<String> {
    // A twin (spec 4 §4.9.1) changes nothing in the folder until the next open renews its id;
    // it released its lease, so this reason comes before read-only's.
    if crate::devices::shared_here(&store.conn, &store.device()) {
        forget(store);
        return Some("this server's id is shared with a live twin (SERVER_ID_SHARED)".into());
    }
    let r = store.read_only()?;
    if r != ReadOnlyReason::CatchingUp {
        forget(store);
    }
    Some(format!("the project is read-only ({})", r.code()))
}

/// The leases a run's steps work under, when it has work: `main` (the project's own files,
/// until U2 stage 3 Task 7), each branch due for phase 1 (held already, [`branch_due`]) and
/// each branch of a manifest past its grace, an abandoned manifest to remove or orphan packs
/// (their files go under the branch's lease). `None`: nothing to do. `main` held: the run
/// does what it always did (claim sets, the seed supersede).
fn work_leases(store: &Store, now: Instant, force: bool) -> Option<BTreeSet<String>> {
    let mut want: BTreeSet<String> = ready(store, now)
        .into_iter()
        .chain(cleanup::expired(store, now))
        .map(|(_, m)| m.branch)
        .chain(cleanup::orphan_branches(store, now))
        .chain(
            db::branches(&store.conn)
                .unwrap_or_default()
                .into_iter()
                .filter(|b| branch_due(store, b, now, force)),
        )
        .collect();
    if want.is_empty() && !force && !store.holds(crate::MAIN) {
        return None;
    }
    want.insert(crate::MAIN.to_string());
    Some(want)
}

/// What a run's steps may do after its listing ([`start`]).
enum Steps {
    Run,
    /// Nothing to do: the listing only observes the manifests.
    Nothing,
    /// Work to do, but `main`'s lease could not be taken: why.
    Cannot(String),
}

/// Whether phase 1 should plan `branch` now.
fn branch_due(store: &Store, branch: &str, now: Instant, force: bool) -> bool {
    // A branch read-only by its subtree is left as it is (`crate::scope`). A `REMOTE_OWNER`
    // branch is compacted as it is exported: its records were committed while authorised
    // (spec 4 §4.9.4 "Branch authority").
    if store.import.scopes.contains_key(branch) {
        return false;
    }
    // Only a branch this server holds (its packs carry its lease's epoch).
    if !store.holds(branch) {
        return false;
    }
    let pending = store.compact.seen.values().any(|s| s.blocks(branch));
    let due = force
        || (unpacked(store, branch) > TRIGGER
            && store
                .compact
                .retry_plan
                .get(branch)
                .is_none_or(|t| now >= *t));
    !pending && due
}

/// The manifests of `v` whose branch this server holds.
fn held_only(store: &Store, v: Vec<(ManifestName, Manifest)>) -> Vec<(ManifestName, Manifest)> {
    v.into_iter()
        .filter(|(_, m)| store.holds(&m.branch))
        .collect()
}

/// The manifests whose grace period is over (and whose retry time has come).
fn ready(store: &Store, now: Instant) -> Vec<(ManifestName, Manifest)> {
    store
        .compact
        .seen
        .iter()
        .filter_map(|(n, s)| {
            let m = s.manifest.as_ref()?;
            let ready = matches!(s.state, State::Grace | State::Waiting(_))
                && s.observed.is_some_and(|t| {
                    now.saturating_duration_since(t) >= state::grace_of(store, Some(m))
                })
                && s.retry_at.is_none_or(|t| now >= t);
            ready.then(|| (n.clone(), m.clone()))
        })
        .collect()
}

/// What a run started against: its fences, the listing's plan, its now, and the bindings
/// that keep the leases its steps work under from an idle release while it runs (never
/// across a grace period: phase 2 takes them again).
type Started = (Planned, ObservePlan, Instant, Vec<Binding>);

/// The start of a run, with the store: why it cannot run, or what it started against and
/// what its steps may do. With work to do, the run takes `main` and the branches its steps
/// need ([`work_leases`]; a run is a write, spec 4 §4.9.3), each attempt backed off after a
/// refusal as a poll's are; nothing is acquired for a run with nothing to do. Without `main`
/// the run only observes the manifests.
fn start(store: &mut Store, force: bool) -> Result<Result<(Started, Steps), String>, StoreError> {
    // It may rewrite the folder and the `segments` rows: an import read before is stale.
    store.phase.io_gen += 1;
    if let Some(why) = cannot_run(store) {
        return Ok(Err(why));
    }
    let now = store.ctl.now();
    if force {
        store.compact.retry_plan.clear();
        store.compact.supersede.clear_retry();
        state::set_abandoned(store, &Default::default())?;
        for s in store.compact.seen.values_mut() {
            s.retry_at = None;
            if matches!(s.state, State::Abandoned(_)) {
                s.state = State::Grace;
            }
        }
    }
    let want = work_leases(store, now, force);
    if let Some(want) = &want {
        let want: Vec<String> = want.iter().cloned().collect();
        store.acquire_for_run(&want)?;
        if let Some(why) = cannot_run(store) {
            return Ok(Err(why));
        }
    }
    // In memory only: every write and delete takes the full check first.
    let (steps, bound) = match want {
        None => (Steps::Nothing, Vec::new()),
        Some(want) => match store.export.leases.quick_check(crate::MAIN) {
            Err(e) => (Steps::Cannot(e.message), Vec::new()),
            Ok(_) => {
                let held = want.iter().filter(|b| store.holds(b));
                let held: Vec<String> = held.cloned().collect();
                let bound = held.iter().map(|b| store.ctl.activity(b).bind()).collect();
                (Steps::Run, bound)
            }
        },
    };
    let started = (Planned::new(store), ObservePlan::new(store), now, bound);
    Ok(Ok((started, steps)))
}

/// One compaction run through `access` (module docs), doing at most `units` steps (a
/// manifest's phase 2 or a branch's phase 1); what is left stays due for the next run. `Err`
/// only for a database failure (or an injected fault); folder problems are in the report and
/// status. `None`: `access` lost the store between two steps.
pub(crate) fn run_with<A: StoreAccess>(
    access: &mut A,
    now_ms: i64,
    force: bool,
    mut units: usize,
) -> Result<Option<CompactReport>, StoreError> {
    let mut report = CompactReport::default();
    let ((planned, observe, now, _bound), steps) = match with!(access, |s| start(s, force))? {
        Ok(started) => started,
        Err(why) => {
            report.skipped = Some(why);
            return Ok(Some(report));
        }
    };
    let read = observe.read();
    planned.at(Point::CompactList);
    match with!(access, |s| {
        let o = state::observe(s, &planned, read, now, now_ms)?;
        if o == Observed::Listed {
            cleanup::note_orphans(s, now);
        }
        Ok::<_, StoreError>(o)
    })? {
        Observed::Listed => {}
        Observed::Unlisted => return Ok(Some(report)),
        Observed::Overtaken => {
            report.skipped = Some(OVERTAKEN.into());
            return Ok(Some(report));
        }
    }
    match steps {
        Steps::Run => {}
        Steps::Nothing => return Ok(Some(report)),
        Steps::Cannot(why) => {
            report.skipped = Some(why);
            return Ok(Some(report));
        }
    }
    let mut stopped = false;
    // Each step works under its branch's lease: one not held (refused at the start) waits.
    for (name, m) in with!(access, |s| held_only(s, ready(s, now))) {
        if units == 0 {
            break;
        }
        units -= 1;
        let mut deleted = 0;
        let step = finish::run(access, &planned, &name, &m, &mut deleted)?;
        report.deleted += deleted;
        let Some(step) = step else {
            return Ok(None);
        };
        if with!(access, |s| phase2_done(s, &mut report, name, step, now))? {
            stopped = true;
            break;
        }
    }
    // Cleanup (`cleanup`): abandoned manifests past another grace period, then orphan packs.
    for (name, m) in with!(access, |s| held_only(s, cleanup::expired(s, now))) {
        if units == 0 || stopped {
            break;
        }
        units -= 1;
        let mut deleted = 0;
        let step = cleanup::remove_abandoned(access, &planned, &name, &m, &mut deleted)?;
        report.deleted += deleted;
        let Some(step) = step else {
            return Ok(None);
        };
        stopped = with!(access, |s| cleanup::removed(
            s,
            &mut report,
            &name,
            step,
            now
        ))?;
    }
    let orphans = with!(access, |s| {
        let mut v = cleanup::orphan_branches(s, now);
        v.retain(|b| s.holds(b));
        v
    });
    for branch in orphans {
        if units == 0 || stopped {
            break;
        }
        units -= 1;
        let mut deleted = 0;
        let step = cleanup::orphans(access, &planned, &branch, now, &mut deleted)?;
        report.deleted += deleted;
        let Some(step) = step else {
            return Ok(None);
        };
        match step {
            // What is left of the branch's orphans was kept: looked at again later.
            Step::Done(()) | Step::Gone | Step::Abandon(_) => {
                with!(access, |s| cleanup::keep_until(s, &branch, now + RETRY));
            }
            Step::Wait(why) => {
                with!(access, |s| cleanup::keep_until(s, &branch, now + RETRY));
                report.waiting.push((branch.clone(), why));
            }
            Step::Stopped(why) => {
                report.skipped = Some(why);
                with!(access, |s| {
                    s.compact.seen.clear();
                    s.compact.orphans.clear();
                });
                stopped = true;
            }
            Step::Overtaken => {
                report.skipped = Some(OVERTAKEN.into());
                stopped = true;
            }
        }
    }
    // Claim sets (spec 4 §4.9.1): `devices/` folded into one set past its file limit. A unit
    // only when it wrote or deleted something (or a delete ended `Gone` or abandoned), so a
    // one-unit run with nothing to fold reaches the steps below (the supersede, phase 1).
    if units > 0 && !stopped {
        match super::claim_sets::run(access, &planned, now, &mut report.deleted)? {
            None => return Ok(None),
            Some(Step::Done(false)) => {}
            Some(Step::Stopped(why)) => {
                report.skipped = Some(why);
                stopped = true;
            }
            Some(Step::Overtaken) => {
                report.skipped = Some(OVERTAKEN.into());
                stopped = true;
            }
            // Waiting is no progress either: the steps below still get the unit.
            Some(Step::Wait(why)) => report.waiting.push(("devices".into(), why)),
            Some(Step::Done(true) | Step::Gone | Step::Abandon(_)) => units -= 1,
        }
    }
    // The seed supersede (#577): its own step, a branch a unit.
    if units > 0 && !stopped {
        match super::supersede::steps(access, &planned, &mut report, &mut units, now)? {
            None => return Ok(None),
            Some(stop) => stopped = stop,
        }
    }
    for branch in with!(access, |s| db::branches(&s.conn))? {
        if units == 0 || stopped {
            break;
        }
        if !with!(access, |s| branch_due(s, &branch, now, force)) {
            continue;
        }
        units -= 1;
        let Some(stop) = phase1(access, &planned, &mut report, &branch, now, now_ms)? else {
            return Ok(None);
        };
        if stop {
            break;
        }
    }
    // Also after a stop: what was done before it counts.
    with!(access, |s| {
        let worked =
            !report.manifests.is_empty() || !report.finished.is_empty() || report.deleted > 0;
        if worked {
            s.compact.last_run_ms = Some(now_ms);
        }
        s.compact.last_error = report
            .waiting
            .last()
            .or(report.abandoned.last())
            .map(|(what, why)| format!("{what}: {why}"));
    });
    Ok(Some(report))
}

/// The cheap part of a run (`Store::tick` under `TickOptions { compaction: false }`): observes
/// the manifests (their grace periods start here as in a run) and tells whether a run would
/// do anything: a manifest past its grace, or a branch to plan. `main` need not be held (the
/// run takes it, [`start`]); its holder's work (the seed supersede) is due only while held.
/// Acquires nothing and writes nothing to the folder; lists and reads `compaction/` without
/// the store. `None`: `access` lost the store.
pub(crate) fn due_with<A: StoreAccess>(
    access: &mut A,
    now_ms: i64,
) -> Result<Option<bool>, StoreError> {
    let started = with!(access, |s| {
        cannot_run(s)
            .is_none()
            .then(|| (Planned::new(s), ObservePlan::new(s), s.ctl.now()))
    });
    let Some((planned, observe, now)) = started else {
        return Ok(Some(false));
    };
    let read = observe.read();
    planned.at(Point::CompactList);
    let due = with!(access, |s| -> Result<bool, StoreError> {
        if state::observe(s, &planned, read, now, now_ms)? != Observed::Listed {
            return Ok(false);
        }
        cleanup::note_orphans(s, now);
        if !ready(s, now).is_empty()
            || !cleanup::expired(s, now).is_empty()
            || !cleanup::orphan_branches(s, now).is_empty()
        {
            return Ok(true);
        }
        for branch in db::branches(&s.conn)? {
            if branch_due(s, &branch, now, false) {
                return Ok(true);
            }
        }
        Ok(false)
    })?;
    if due {
        return Ok(Some(true));
    }
    if !with!(access, |s| s.holds(crate::MAIN)) {
        return Ok(Some(false));
    }
    // A seed supersede check due (#577): its listings run without the store.
    Ok(super::supersede::due(access, now)?.map(|b| !b.is_empty()))
}

/// Notes what phase 2 of manifest `name` did (with the store). `true`: the run stops (the
/// lease is lost, or the step was overtaken).
fn phase2_done(
    store: &mut Store,
    report: &mut CompactReport,
    name: ManifestName,
    step: Step<()>,
    now: Instant,
) -> Result<bool, StoreError> {
    let label = name.to_string();
    match step {
        Step::Done(()) => {
            store.compact.seen.remove(&name);
            report.finished.push(label);
        }
        Step::Gone => {
            store.compact.seen.remove(&name);
        }
        Step::Wait(why) => {
            if let Some(s) = store.compact.seen.get_mut(&name) {
                s.state = State::Waiting(why.clone());
                s.retry_at = Some(now + RETRY);
            }
            report.waiting.push((label, why));
        }
        Step::Abandon(why) => {
            let mut all = state::abandoned(store)?;
            all.insert(label.clone(), why.clone());
            state::set_abandoned(store, &all)?;
            if let Some(s) = store.compact.seen.get_mut(&name) {
                s.state = State::Abandoned(why.clone());
                s.abandoned_at = Some(now);
            }
            report.abandoned.push((label, why));
        }
        Step::Stopped(why) => {
            report.skipped = Some(why);
            store.compact.seen.clear();
            store.compact.orphans.clear();
            return Ok(true);
        }
        Step::Overtaken => {
            report.skipped = Some(OVERTAKEN.into());
            return Ok(true);
        }
    }
    Ok(false)
}

/// A branch's fresh read checked with the store: the view, the segment hashes and names an
/// abandoned compaction holds, and what planning needs from the store.
type Checked = (view::View, HashSet<String>, HashSet<String>, pack::Ctx);

/// Phase 1 of `branch`. `Some(true)`: stop (the lease is lost, or the step was overtaken).
fn phase1<A: StoreAccess>(
    access: &mut A,
    planned: &Planned,
    report: &mut CompactReport,
    branch: &str,
    now: Instant,
    now_ms: i64,
) -> Result<Option<bool>, StoreError> {
    let wait = |store: &mut Store, report: &mut CompactReport, why: String| {
        store
            .compact
            .retry_plan
            .insert(branch.to_string(), now + RETRY);
        report.waiting.push((branch.to_string(), why));
    };
    // No snapshot or pack built on a seed not yet compared or found to differ (#577).
    let vplan = with!(access, |s| -> Result<Option<view::ViewPlan>, StoreError> {
        if crate::diffs::rests_on_seed(&s.conn, branch)? {
            wait(s, report, crate::diffs::SEED_WAIT.into());
            return Ok(None);
        }
        view::plan(s, branch).map(Some)
    })?;
    let Some(vplan) = vplan else {
        return Ok(Some(false));
    };
    // Without the store: the full lease check, the fresh read.
    if let super::Fence::Lost(_) = planned.check_in(branch, 0) {
        return Ok(Some(true));
    }
    let scanned = vplan.scan();
    planned.at(Point::CompactRead);
    // With it: the read against the database now, what an abandoned compaction holds, and
    // what planning needs from the store.
    let checked = with!(access, |s| -> Result<Option<Option<Checked>>, StoreError> {
        if !planned.fresh(s) {
            return Ok(None);
        }
        let v = match scanned.map(|sc| sc.finish(s)) {
            Ok(r) => r?,
            Err(why) => Err(why),
        };
        let v = match v {
            Ok(v) => v,
            Err(why) => {
                wait(s, report, why);
                return Ok(Some(None));
            }
        };
        // What an abandoned compaction of this branch holds is left alone.
        let (mut protected, mut protected_names) = (HashSet::new(), HashSet::new());
        for seen in s.compact.seen.values() {
            if let Some(m) = seen.manifest.as_ref().filter(|m| m.branch == branch) {
                protected_names.extend(m.replaced.iter().cloned());
                for p in &m.packs {
                    if let Some(seg) = v.by_name.get(p) {
                        protected.extend(seg.header().replaces.iter().map(|r| r.hash.clone()));
                    }
                }
            }
        }
        Ok(Some(Some((
            v,
            protected,
            protected_names,
            pack::Ctx::new(s)?,
        ))))
    })?;
    let (v, protected, protected_names, ctx) = match checked {
        None => {
            report.skipped = Some(OVERTAKEN.into());
            return Ok(Some(true));
        }
        Some(None) => return Ok(Some(false)),
        Some(Some(checked)) => checked,
    };
    // Without it: the packs encoded and hashed (each pack's row and the manifest are written
    // only if nothing overtook the run meanwhile, `pack::write`).
    let Some(plan) = pack::plan(ctx, branch, &v, &protected, &protected_names)? else {
        // Overtaken meanwhile: the next run plans the branch afresh, without the delay.
        with!(access, |s| if planned.fresh(s) {
            s.compact
                .retry_plan
                .insert(branch.to_string(), now + REPLAN);
        });
        return Ok(Some(false));
    };
    let packs = u32::try_from(plan.packs.len()).unwrap_or(u32::MAX);
    let replaced: usize = plan.packs.iter().map(|p| p.replaced.len()).sum();
    let Some(step) = pack::write(access, planned, branch, plan, now_ms)? else {
        return Ok(None);
    };
    Ok(Some(with!(access, |s| match step {
        Step::Done((name, m)) => {
            report.manifests.push(name.to_string());
            report.packs_written += packs;
            report.replaced += u32::try_from(replaced).unwrap_or(u32::MAX);
            // Overtaken after the write: the next run's listing notes it afresh.
            if planned.fresh(s) {
                let g = state::grace_of(s, Some(&m));
                let ends = now_ms.saturating_add(i64::try_from(g.as_millis()).unwrap_or(i64::MAX));
                s.compact.seen.insert(name, Seen::written(m, now, ends));
            }
            false
        }
        Step::Wait(why) | Step::Abandon(why) => {
            wait(s, report, why);
            false
        }
        Step::Stopped(why) => {
            report.skipped = Some(why);
            true
        }
        Step::Overtaken | Step::Gone => {
            report.skipped = Some(OVERTAKEN.into());
            true
        }
    })))
}
