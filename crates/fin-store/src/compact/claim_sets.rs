//! Claim sets (spec 4 §4.9.1, "Bounded for ephemeral workers"): when `devices/` holds more
//! than [`FOLD_ABOVE`] files, compaction (the only code that deletes from the folder, and
//! only while holding the lease) writes `devices/set-<ulid>.json`, write-once, holding the
//! union of every listed claim and set. Once the newest set has been seen for a grace period
//! ([`super::grace`] of this folder's storage kind, on the lease clock, forgotten with the
//! lease), the claim files and older sets it holds whole are deleted, each after a full lease
//! check and with the store. Readers take the union of claims and sets, so a device that was
//! away for months still finds its namespace; a tag is never reused.
//!
//! A claim file is deleted only when the set holds the same claim (device, `n`, tag and
//! nonce), and an older set only when every claim it holds is in the newest set.

use std::time::Instant;

use super::planned::Planned;
use super::{Step, state};
use crate::devices::claims::{self, Claim, ClaimSet};
use crate::names::ClaimSetName;
use crate::{StoreAccess, StoreError, fsio};

/// `devices/` is folded once it holds more files than this.
pub const FOLD_ABOVE: usize = 64;

/// One claim-set step (module docs). `None` when the store is gone.
pub(super) fn run<A: StoreAccess>(
    access: &mut A,
    planned: &Planned,
    now: Instant,
    deleted: &mut u32,
) -> Result<Option<Step<()>>, StoreError> {
    let project_dir = with!(access, |s| s.project_dir.clone());
    let dir = claims::dir(&project_dir);
    let listing = match claims::list(&project_dir) {
        Ok(l) => l,
        Err(e) => return Ok(Some(Step::Wait(format!("cannot list devices: {e}")))),
    };
    let all: Vec<Claim> = listing.claims.values().cloned().collect();
    let newest = listing.sets.last().cloned();
    let newest_claims: Vec<Claim> = newest
        .as_ref()
        .and_then(|n| std::fs::read(dir.join(n.to_string())).ok())
        .and_then(|b| serde_json::from_slice::<ClaimSet>(&b).ok())
        .map(|s| s.claims)
        .unwrap_or_default();
    let covered = |c: &Claim| newest_claims.contains(c);
    let file_claims: Vec<(String, Option<Claim>)> = listing
        .files
        .iter()
        .map(|n| (n.to_string(), claims::read_by_name(&project_dir, n)))
        .collect();
    let uncovered = file_claims
        .iter()
        .any(|(_, c)| c.as_ref().is_some_and(|c| !covered(c)));
    if listing.files.len() + listing.sets.len() > FOLD_ABOVE && (newest.is_none() || uncovered) {
        if let super::Fence::Lost(why) = planned.check(0) {
            return Ok(Some(Step::Stopped(why)));
        }
        let name = ClaimSetName::new();
        let bytes = serde_json::to_vec(&ClaimSet { claims: all })?;
        if let Err(e) = fsio::write_once(&dir, &name.to_string(), &bytes) {
            return Ok(Some(Step::Wait(format!("cannot write {name}: {e}"))));
        }
        // Its grace period starts at the next run that sees it.
        return Ok(Some(Step::Done(())));
    }
    let Some(newest) = newest else {
        return Ok(Some(Step::Done(())));
    };
    let key = newest.to_string();
    let since = with!(access, |s| {
        match &s.compact.claim_set {
            Some((k, at)) if *k == key => *at,
            _ => {
                s.compact.claim_set = Some((key.clone(), now));
                now
            }
        }
    });
    let grace = with!(access, |s| state::grace_of(s, None));
    if now.saturating_duration_since(since) < grace {
        return Ok(Some(Step::Done(())));
    }
    // What the newest set holds whole: claim files, then older sets.
    let mut doomed: Vec<String> = file_claims
        .into_iter()
        .filter(|(_, c)| c.as_ref().is_some_and(covered))
        .map(|(n, _)| n)
        .collect();
    for old in &listing.sets[..listing.sets.len() - 1] {
        let held = std::fs::read(dir.join(old.to_string()))
            .ok()
            .and_then(|b| serde_json::from_slice::<ClaimSet>(&b).ok());
        if held.is_some_and(|set| set.claims.iter().all(covered)) {
            doomed.push(old.to_string());
        }
    }
    for name in doomed {
        if let super::Fence::Lost(why) = planned.check(0) {
            return Ok(Some(Step::Stopped(why)));
        }
        let path = dir.join(&name);
        let gone = with!(access, |s| super::finish::delete_now(
            s, planned, 0, &dir, &path, false
        ))?;
        match gone {
            Ok(true) => *deleted += 1,
            Ok(false) => {}
            Err(step) => return Ok(Some(step)),
        }
    }
    if let Err(e) = fsio::sync_dir(&dir) {
        return Ok(Some(Step::Wait(format!("cannot sync devices: {e}"))));
    }
    Ok(Some(Step::Done(())))
}
