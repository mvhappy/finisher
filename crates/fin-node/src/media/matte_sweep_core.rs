//! The orphan matte sweep (#363 phase 1), napi-free so `tests/media_matte_sweep.rs` includes it:
//! removes server-made matte files (`assets/matte-<blake3>.mp4`) that no record of the log
//! names, conservatively: every doubt keeps the file.
//!
//! 1. `assets/` is opened once without following a link (missing, a link or a reparse point:
//!    `none`). Unix: every list, stat, create and unlink after that is relative to that
//!    descriptor. Windows: the folder's handle stays open and its id is re-checked by path
//!    before each operation, and a file is deleted through its own handle once its id, size and
//!    times match the listing (`matte_sweep_fs.rs`).
//! 2. Candidates: names exactly `matte-<64 lower-case hex>.mp4` that are regular files. One
//!    with more than one link is kept (`linked`). No candidate: `none`, no database work.
//! 3. Age, from the folder's own clock: a probe file created there gives "now" (its mtime);
//!    the local clock is never compared with the folder's times. A file's age counts from the
//!    latest of its times (Unix: mtime, ctime; Windows: creation, last write, change). A failed
//!    probe, an unreadable time or a negative age keeps the file (`young`). Nothing old
//!    enough: `none`. A probe a crash left behind (a regular, unlinked-elsewhere file named
//!    exactly like one, as old as the minimum age) is removed here too, unreported.
//! 4. [`Store::sweep_doubts`]: any code keeps everything (`kept`), but `storageNotLocal` alone
//!    (owner decision 2026-11-26): on storage that is not local only the old candidates in this
//!    server's record of placed mattes ([`Store::placed_mattes`], written by
//!    [`place_own_matte`] before the file appears) go on; the others are counted
//!    (`unrecorded`), and with none recorded the sweep is `kept` with that code.
//! 5. [`Store::log_mentions`] over the old candidates' digests and the record's: a record that
//!    does not parse is a doubt (`unparsedRecord`); a mentioned digest is `referenced`.
//! 6. Per unmentioned file, in name order: a full lease check (failure: `fence`, and the sweep
//!    stops), a first re-stat (another file, size, mtime, ctime or a link: `changed`), an
//!    intent line appended and fsynced to `<db folder>/matte-sweep.jsonl` (failure: `io`, and
//!    the sweep stops), then the deciding re-stat right before the unlink (`changed`: the
//!    intent line stands, its outcome line says `kept`), then the unlink (failure: `io`).
//! 7. The folder is fsynced and one outcome line per file with an intent line appended:
//!    `removed`, `kept` or `error`.
//! 8. The record's entries with nothing more to tell go: a file removed, a file not listed in
//!    step 2, a digest some record names (best effort).
//!
//! The sweep runs as one long engine call: maintenance ticks skip meanwhile.

#[path = "matte_sweep_fs.rs"]
mod fs;

use std::collections::BTreeSet;
use std::io::Write;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use fin_core::CoreError;
use fin_store::Store;
use serde::Serialize;
use serde_json::{Value, json};

use fs::{Dir, Stat, Unlinked, same};

/// The sweep doubt of storage that is not local, which only the files this server placed
/// get past (owner decision 2026-11-26).
const NOT_LOCAL: &str = "storageNotLocal";

/// The journal's file name, beside the project's database.
pub const JOURNAL: &str = "matte-sweep.jsonl";

/// What the sweep did overall.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    /// Nothing to do: no folder, no candidate, none old enough.
    #[default]
    None,
    /// A doubt kept every file (`doubts`).
    Kept,
    /// The log was consulted; `removed` and `kept` say what happened to each file.
    Swept,
}

/// Why a candidate stayed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum KeptReason {
    /// More than one link to it.
    Linked,
    /// Not the file listed any more (another file, size, mtime, ctime or link count).
    Changed,
    /// The lease check failed: the sweep stopped here.
    Fence,
    /// The journal or the unlink failed.
    Io,
}

/// A file the sweep removed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Removed {
    pub name: String,
    pub bytes: u64,
    pub mtime_ms: i64,
}

/// A candidate the sweep kept, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Kept {
    pub name: String,
    pub reason: KeptReason,
}

/// `sweepMattes`' report (`MatteSweepReport` in `packages/fin-node/media-matte.d.ts`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SweepReport {
    pub outcome: Outcome,
    pub doubts: Vec<String>,
    /// Matte-named regular files, linked ones included.
    pub candidates: u64,
    /// Candidates younger than the minimum age (or whose age is unknown).
    pub young: u64,
    /// Old candidates some record names.
    pub referenced: u64,
    /// Old candidates on storage that is not local that this server did not place (not in its
    /// record): never considered there.
    pub unrecorded: u64,
    pub removed: Vec<Removed>,
    pub kept: Vec<Kept>,
    /// Rows of `txs` read.
    pub records: u64,
    /// Rows of `quarantine` read.
    pub quarantined: u64,
}

/// Where [`sweep_with`]'s hook runs, for each file it would remove.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SweepPoint {
    /// The start of the file's removal steps, before its lease check.
    BeforeLeaseCheck,
    /// After the intent line is durable, right before the unlink.
    BeforeUnlink,
}

/// The least minimum age `sweepMattes` takes, in seconds: the matte hook's time budget, so a
/// matte placed by a hook still running is never old enough. [`sweep`] itself takes any age.
pub const MIN_AGE_FLOOR_S: u32 = 60;

/// `sweepMattes`' `minAgeS`, refused (`INVALID_REQUEST {field, value, min}`) below
/// [`MIN_AGE_FLOOR_S`].
pub fn checked_min_age(min_age_s: u32) -> Result<u64, CoreError> {
    if min_age_s < MIN_AGE_FLOOR_S {
        return Err(CoreError::new(
            "INVALID_REQUEST",
            format!("minAgeS {min_age_s} is below {MIN_AGE_FLOOR_S} seconds"),
        )
        .with_details(json!({ "field": "minAgeS", "value": min_age_s, "min": MIN_AGE_FLOOR_S }))
        .with_fix(format!(
            "send a minimum age of at least {MIN_AGE_FLOOR_S} seconds"
        )));
    }
    Ok(u64::from(min_age_s))
}

/// The sweep (module docs) of files at least `min_age_s` seconds old.
pub fn sweep(store: &mut Store, min_age_s: u64) -> Result<SweepReport, CoreError> {
    sweep_with(store, min_age_s, &mut |_, _, _| {})
}

/// [`sweep`], calling `hook` at each [`SweepPoint`] with the file's name.
pub fn sweep_with(
    store: &mut Store,
    min_age_s: u64,
    hook: &mut dyn FnMut(&mut Store, SweepPoint, &str),
) -> Result<SweepReport, CoreError> {
    let mut report = SweepReport::default();
    let assets = store.project_dir().join("assets");
    let Some(dir) = Dir::open(&assets).map_err(io_error(&assets))? else {
        return Ok(report);
    };
    let (old, listed) = old_candidates(&dir, &assets, min_age_s, &mut report)?;
    if old.is_empty() {
        return Ok(report);
    }
    let mut doubts = store.sweep_doubts()?;
    // Storage that is not local: only the files this server placed are considered (step 4).
    let own_only = doubts.contains(&NOT_LOCAL);
    doubts.retain(|d| *d != NOT_LOCAL);
    if !doubts.is_empty() {
        if own_only {
            doubts.push(NOT_LOCAL);
        }
        report.outcome = Outcome::Kept;
        report.doubts = doubts.into_iter().map(str::to_owned).collect();
        return Ok(report);
    }
    let own = store.placed_mattes()?;
    let old: Vec<(String, Stat)> = if own_only {
        let (mine, theirs): (Vec<_>, Vec<_>) =
            old.into_iter().partition(|(n, _)| own.contains(digest(n)));
        report.unrecorded = theirs.len() as u64;
        if mine.is_empty() {
            report.outcome = Outcome::Kept;
            report.doubts = vec![NOT_LOCAL.into()];
            return Ok(report);
        }
        mine
    } else {
        old
    };
    let mut digests: Vec<String> = old.iter().map(|(n, _)| digest(n).to_owned()).collect();
    digests.extend(own.iter().cloned());
    let mentions = store.log_mentions(&digests)?;
    report.records = mentions.records;
    report.quarantined = mentions.quarantined;
    if mentions.unparsed > 0 {
        report.outcome = Outcome::Kept;
        report.doubts = vec!["unparsedRecord".into()];
        return Ok(report);
    }
    report.outcome = Outcome::Swept;
    let journal = store
        .db_path()
        .parent()
        .map(|p| p.join(JOURNAL))
        .ok_or_else(|| CoreError::new("IO_ERROR", "the database has no folder"))?;
    let mut outcomes = Vec::new();
    for (name, st) in old {
        if mentions.mentioned.contains(digest(&name)) {
            report.referenced += 1;
            continue;
        }
        hook(store, SweepPoint::BeforeLeaseCheck, &name);
        if store.full_lease_check().is_err() {
            report.kept.push(kept(&name, KeptReason::Fence));
            break;
        }
        // A first look, before any journal line; the deciding one is the unlink's own.
        if !dir.stat(&name).is_ok_and(|now| same(&st, &now)) {
            report.kept.push(kept(&name, KeptReason::Changed));
            continue;
        }
        let mtime_ms = st.mtime_ns.div_euclid(1_000_000) as i64;
        let intent = json!({
            "at": now_ms(), "name": name, "bytes": st.size, "mtimeMs": mtime_ms,
            "records": report.records, "quarantined": report.quarantined,
        });
        if append(&journal, &intent).is_err() {
            report.kept.push(kept(&name, KeptReason::Io));
            break;
        }
        hook(store, SweepPoint::BeforeUnlink, &name);
        match dir.unlink_if_same(&name, &st) {
            Ok(Unlinked::Changed) => {
                outcomes.push(json!({ "at": now_ms(), "name": name, "kept": "changed" }));
                report.kept.push(kept(&name, KeptReason::Changed));
            }
            Ok(Unlinked::Removed) => {
                outcomes.push(json!({ "at": now_ms(), "name": name, "removed": true }));
                report.removed.push(Removed {
                    name,
                    bytes: st.size,
                    mtime_ms,
                });
            }
            Err(e) => {
                outcomes.push(json!({ "at": now_ms(), "name": name, "error": e.to_string() }));
                report.kept.push(kept(&name, KeptReason::Io));
            }
        }
    }
    if !outcomes.is_empty() {
        // Best effort: the intent lines already say what may have gone.
        let _ = dir.sync();
        for line in &outcomes {
            let _ = append(&journal, line);
        }
    }
    // Step 8: the record's entries with nothing more to tell (best effort: an entry kept is
    // only an entry).
    let done: BTreeSet<String> = own
        .into_iter()
        .filter(|d| {
            mentions.mentioned.contains(d)
                || !listed.contains(d)
                || report.removed.iter().any(|r| digest(&r.name) == d)
        })
        .collect();
    if !done.is_empty() {
        let _ = store.forget_placed_mattes(&done);
    }
    Ok(report)
}

/// The matte hook's placement (#363, owner decision 2026-11-26): the host's own finished,
/// synced file `from` into `assets` as `matte-<blake3>.mp4` (fin-store's write-once chain),
/// its digest given to `note` first (`true`: newly recorded), so no file appears under a name
/// `note` did not take (the record this server's sweep on storage that is not local trusts).
/// A failed record places nothing; a crash after it leaves only an entry (the next sweep that
/// reads the log drops it).
///
/// A file another machine wrote is never left in the record:
/// - a file already under the name (or one whose presence cannot be told) is reused and not
///   recorded: if it is ours, a replay's of our own orphan, its entry is there already (an
///   entry goes only with its file, or once the log names it), so recording it again could
///   only claim another machine's copy;
/// - a placement that finds one only after the check (synced in between: `created` false)
///   drops any entry of the name (`forget`), its own or a crashed attempt's;
/// - a failed placement drops the entry it made, and any entry of the name when the name holds
///   other bytes (`CONFLICT`: not our file), before it returns its error. A failed `forget`
///   leaves the entry (the sweep's log check still protects a named file) and the
///   placement's own result stands (a reuse's commit drops the entry in its transaction).
pub fn place_own_matte(
    from: &Path,
    assets: &Path,
    note: impl FnOnce(&str) -> Result<bool, CoreError>,
    forget: impl FnOnce(&str) -> Result<(), CoreError>,
) -> Result<fin_store::fsio::Placed, CoreError> {
    let hash = fin_store::fsio::blake3_file(from).map_err(place_error(assets))?;
    let name = format!("matte-{hash}.mp4");
    let there = std::fs::exists(assets.join(&name)).unwrap_or(true);
    let fresh = !there && note(&hash)?;
    match fin_store::fsio::place_hashed(from, assets, &name, &hash) {
        Ok(placed) => {
            // Not there at the check, there at the placement: another machine's file, whatever
            // entry of the name (this call's, or a crashed attempt's) the record holds.
            if !there && !placed.created {
                let _ = forget(&hash);
            }
            Ok(placed)
        }
        Err(e) => {
            let e = place_error(assets)(e);
            if fresh || e.code == "CONFLICT" {
                let _ = forget(&hash);
            }
            Err(e)
        }
    }
}

/// A placement's I/O error as `placeContentOnce` answers it: `CONFLICT {reason:
/// contentMismatch}`, `INVALID_REQUEST`, `IO_ERROR {path}`.
pub fn place_error(dir: &Path) -> impl FnOnce(std::io::Error) -> CoreError + '_ {
    move |e| {
        let at = json!({ "path": dir.to_string_lossy() });
        match e.kind() {
            std::io::ErrorKind::InvalidData => CoreError::new("CONFLICT", e.to_string())
                .with_details(
                    json!({ "path": dir.to_string_lossy(), "reason": "contentMismatch" }),
                ),
            std::io::ErrorKind::InvalidInput => {
                CoreError::new("INVALID_REQUEST", e.to_string()).with_details(at)
            }
            _ => CoreError::new("IO_ERROR", format!("{}: {e}", dir.display())).with_details(at),
        }
    }
}

/// The old candidates (with their stat at listing time) and the digests of every matte name
/// listed (any file type).
type Listing = (Vec<(String, Stat)>, BTreeSet<String>);

/// Steps 2 and 3 (module docs): the candidates old enough, in name order, with their stat at
/// listing time, and every matte name's digest listed; counts `candidates` and `young`, keeps
/// linked ones.
fn old_candidates(
    dir: &Dir,
    assets: &Path,
    min_age_s: u64,
    report: &mut SweepReport,
) -> Result<Listing, CoreError> {
    let (mut names, probes): (Vec<String>, Vec<String>) = dir
        .names()
        .map_err(io_error(assets))?
        .into_iter()
        .filter(|n| is_matte(n) || is_probe(n))
        .partition(|n| is_matte(n));
    names.sort();
    let digests = names.iter().map(|n| digest(n).to_owned()).collect();
    // Leftover probes: regular files with one link only, like a candidate.
    let leftovers: Vec<(String, Stat)> = probes
        .into_iter()
        .filter_map(|n| dir.stat(&n).ok().map(|st| (n, st)))
        .filter(|(_, st)| st.regular && st.nlink == 1)
        .collect();
    let mut listed = Vec::new();
    for name in names {
        // A file gone or unreadable since the listing is not a candidate.
        let Ok(st) = dir.stat(&name) else { continue };
        if !st.regular {
            continue;
        }
        report.candidates += 1;
        if st.nlink == 1 {
            listed.push((name, st));
        } else {
            report.kept.push(kept(&name, KeptReason::Linked));
        }
    }
    if listed.is_empty() && leftovers.is_empty() {
        return Ok((listed, digests));
    }
    let now = dir.probe(&probe_name()).ok();
    let min_ns = i128::from(min_age_s) * 1_000_000_000;
    // An unknown "now" or file time is an unknown age: the file stays.
    let old_enough = |st: &Stat| {
        now.zip(st.since_ns)
            .map(|(n, since)| n - since)
            .is_some_and(|age| age >= 0 && age >= min_ns)
    };
    for (name, st) in &leftovers {
        if old_enough(st) {
            // Best effort: a probe that stays is only clutter.
            let _ = dir.unlink_if_same(name, st);
        }
    }
    let mut old = Vec::new();
    for (name, st) in listed {
        if old_enough(&st) {
            old.push((name, st));
        } else {
            report.young += 1;
        }
    }
    Ok((old, digests))
}

/// `matte-<64 lower-case hex>.mp4`, exactly.
fn is_matte(name: &str) -> bool {
    name.strip_prefix("matte-")
        .and_then(|r| r.strip_suffix(".mp4"))
        .is_some_and(|d| {
            d.len() == 64
                && d.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
}

/// `.matte-sweep-<16 lower-case hex>.tmp`, exactly: a name [`probe_name`] makes.
fn is_probe(name: &str) -> bool {
    name.strip_prefix(".matte-sweep-")
        .and_then(|r| r.strip_suffix(".tmp"))
        .is_some_and(|n| {
            n.len() == 16
                && n.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
}

/// The digest of a name [`is_matte`] accepted.
fn digest(name: &str) -> &str {
    &name["matte-".len()..name.len() - ".mp4".len()]
}

fn kept(name: &str, reason: KeptReason) -> Kept {
    Kept {
        name: name.to_owned(),
        reason,
    }
}

/// `.matte-sweep-<16 random hex>.tmp`: never a candidate, never another sweep's.
fn probe_name() -> String {
    let mut b = [0u8; 8];
    let nonce = match ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut b) {
        Ok(()) => u64::from_le_bytes(b),
        // No randomness: the clock and the pid still make a collision unlikely, and the
        // create is exclusive anyway (a collision is a failed probe: the files stay).
        Err(_) => now_ms() as u64 ^ (u64::from(std::process::id()) << 32),
    };
    format!(".matte-sweep-{nonce:016x}.tmp")
}

/// The local clock in ms since the epoch: informational in the journal only.
fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// Appends `line` and a newline to `path`, durably.
fn append(path: &Path, line: &Value) -> std::io::Result<()> {
    let (mut f, created) = fs::open_append(path)?;
    let mut bytes = serde_json::to_vec(line)?;
    bytes.push(b'\n');
    f.write_all(&bytes)?;
    fin_store::fsio::sync_file(&f)?;
    if created && let Some(Some(parent)) = path.parent().map(Dir::open).transpose()? {
        parent.sync()?;
    }
    Ok(())
}

fn io_error(path: &Path) -> impl FnOnce(std::io::Error) -> CoreError + '_ {
    move |e| {
        CoreError::new("IO_ERROR", e.to_string())
            .with_details(json!({ "path": path.to_string_lossy() }))
    }
}
