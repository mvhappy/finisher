//! Phase 1 of a compaction run ([`phase1`]): a branch's packs and manifest planned and
//! written through a [`StoreAccess`] (module docs of `compact`, "When" and "Locking").

use std::collections::HashSet;
use std::time::Instant;

use super::planned::{Planned, Point};
use super::state::{self, Seen};
use super::{CompactReport, OVERTAKEN, REPLAN, RETRY, Step, pack, view};
use crate::{Store, StoreAccess, StoreError};

/// A branch's fresh read checked with the store: the view, the segment hashes and names an
/// abandoned compaction holds, and what planning needs from the store.
type Checked = (view::View, HashSet<String>, HashSet<String>, pack::Ctx);

/// Phase 1 of `branch`. `Some(true)`: stop (the lease is lost, or the step was overtaken).
pub(super) fn phase1<A: StoreAccess>(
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
