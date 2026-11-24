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
//!
//! A set that has failed to decode for a full grace period is retired (#522, owner decision
//! 2026-11-23): a fresh set of every readable claim is written, then the corrupt one is
//! renamed to `set-<ulid>.json.corrupt`, which no reader lists. Until then a first claim
//! fails on it (`claims::list_strict`). Devices whose claims were only in it claim again,
//! and a tag reused that way falls to the collision rule (`DEVICE_TAG_COLLISION`).

use std::time::Instant;

use super::planned::Planned;
use super::{Step, state};
use crate::devices::claims::{self, Claim, ClaimSet};
use crate::folder::{FolderKey, ReadHow, SegmentStore};
use crate::names::ClaimSetName;
use crate::{StoreAccess, StoreError};

/// `devices/` is folded once it holds more files than this.
pub const FOLD_ABOVE: usize = 64;

/// What a retired corrupt set's name gains.
const CORRUPT_SUFFIX: &str = ".corrupt";

/// One claim-set step (module docs). `Done(false)`: it had nothing to do (a one-unit run
/// goes on to the next step). `None` when the store is gone.
pub(super) fn run<A: StoreAccess>(
    access: &mut A,
    planned: &Planned,
    now: Instant,
    deleted: &mut u32,
) -> Result<Option<Step<bool>>, StoreError> {
    let before = *deleted;
    let folder = with!(access, |s| s.folder.clone());
    let folder = folder.as_ref();
    let dir = FolderKey::devices();
    let listing = match claims::list(folder) {
        Ok(l) => l,
        Err(e) => return Ok(Some(Step::Wait(format!("cannot list devices: {e}")))),
    };
    let all: Vec<Claim> = listing.claims.values().cloned().collect();
    if let Some(step) = retire_corrupt(access, planned, now, folder, &listing.sets, &all)? {
        return Ok(Some(step));
    }
    let newest = listing.sets.last().cloned();
    let newest_claims: Vec<Claim> = newest
        .as_ref()
        .and_then(|n| folder.read(&claims::key_of(n), ReadHow::Plain).ok())
        .and_then(|b| serde_json::from_slice::<ClaimSet>(&b).ok())
        .map(|s| s.claims)
        .unwrap_or_default();
    let covered = |c: &Claim| newest_claims.contains(c);
    let file_claims: Vec<(String, Option<Claim>)> = listing
        .files
        .iter()
        .map(|n| (n.to_string(), claims::read_by_name(folder, n)))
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
        if let Err(e) = folder.put_once(&claims::key_of(&name), &bytes) {
            return Ok(Some(Step::Wait(format!("cannot write {name}: {e}"))));
        }
        // Its grace period starts at the next run that sees it.
        return Ok(Some(Step::Done(true)));
    }
    let Some(newest) = newest else {
        return Ok(Some(Step::Done(false)));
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
        return Ok(Some(Step::Done(false)));
    }
    // What the newest set holds whole: claim files, then older sets.
    let mut doomed: Vec<String> = file_claims
        .into_iter()
        .filter(|(_, c)| c.as_ref().is_some_and(covered))
        .map(|(n, _)| n)
        .collect();
    for old in &listing.sets[..listing.sets.len() - 1] {
        let held = folder
            .read(&claims::key_of(old), ReadHow::Plain)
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
        let key = claims::key_of(&name);
        let gone = with!(access, |s| super::finish::delete_now(
            s, planned, 0, &dir, &key, false
        ))?;
        match gone {
            Ok(true) => *deleted += 1,
            Ok(false) => {}
            Err(step) => return Ok(Some(did(step))),
        }
    }
    if *deleted == before {
        return Ok(Some(Step::Done(false)));
    }
    if let Err(e) = folder.sync_dir(&dir) {
        return Ok(Some(Step::Wait(format!("cannot sync devices: {e}"))));
    }
    Ok(Some(Step::Done(true)))
}

/// A delete's step as a claim-set step (`Done`: it did something).
fn did(step: Step<()>) -> Step<bool> {
    match step {
        Step::Done(()) => Step::Done(true),
        Step::Wait(w) => Step::Wait(w),
        Step::Abandon(w) => Step::Abandon(w),
        Step::Stopped(w) => Step::Stopped(w),
        Step::Overtaken => Step::Overtaken,
        Step::Gone => Step::Gone,
    }
}

/// Retires the sets that have failed to decode for a full grace period (module docs): `None`
/// to go on with the fold, or the step that ends this run.
fn retire_corrupt<A: StoreAccess>(
    access: &mut A,
    planned: &Planned,
    now: Instant,
    folder: &dyn SegmentStore,
    sets: &[ClaimSetName],
    all: &[Claim],
) -> Result<Option<Step<bool>>, StoreError> {
    // Only a set read whole that does not decode counts; one that cannot be read may be fine.
    let corrupt: Vec<String> = sets
        .iter()
        .map(ToString::to_string)
        .filter(|n| {
            folder
                .read(&claims::key_of(n), ReadHow::Plain)
                .is_ok_and(|b| serde_json::from_slice::<ClaimSet>(&b).is_err())
        })
        .collect();
    let grace = with!(access, |s| state::grace_of(s, None));
    let due: Vec<String> = with!(access, |s| {
        let seen = &mut s.compact.corrupt_sets;
        seen.retain(|n, _| corrupt.contains(n));
        for n in &corrupt {
            seen.entry(n.clone()).or_insert(now);
        }
        seen.iter()
            .filter(|(_, at)| now.saturating_duration_since(**at) >= grace)
            .map(|(n, _)| n.clone())
            .collect()
    });
    if due.is_empty() {
        return Ok(None);
    }
    if let super::Fence::Lost(why) = planned.check(0) {
        return Ok(Some(Step::Stopped(why)));
    }
    let name = ClaimSetName::new();
    let bytes = serde_json::to_vec(&ClaimSet {
        claims: all.to_vec(),
    })?;
    if let Err(e) = folder.put_once(&claims::key_of(&name), &bytes) {
        return Ok(Some(Step::Wait(format!("cannot write {name}: {e}"))));
    }
    for n in due {
        if let super::Fence::Lost(why) = planned.check(0) {
            return Ok(Some(Step::Stopped(why)));
        }
        let to = claims::key_of(&format!("{n}{CORRUPT_SUFFIX}"));
        match folder.rename_noreplace(&claims::key_of(&n), &to) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Ok(Some(Step::Wait(format!("cannot retire {n}: {e}")))),
        }
        with!(access, |s| s.compact.corrupt_sets.remove(&n));
    }
    if let Err(e) = folder.sync_dir(&FolderKey::devices()) {
        return Ok(Some(Step::Wait(format!("cannot sync devices: {e}"))));
    }
    Ok(Some(Step::Done(true)))
}
