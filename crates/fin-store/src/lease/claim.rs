//! Claim files (spec §3.5 "Claims and epochs"): `lease.claim-<epoch:08>`, created with
//! `create_new` and holding the claimant's server id. A branch's claims (spec 4 §4.9.3) are
//! `leases/<branch>.claim-<epoch:08>` ([`Claims::Branch`]), holding the claimant's device hash
//! ([`super::names::own_id`]); names are [`super::names`]'s. The exclusivity of the name is what
//! makes epochs unique: `create_new` is decided by the file server, and had exactly one
//! winner in 100/100 races even from the Windows SMB client (parent spec §27.9).
//!
//! The epoch is always written with 8 digits, as in segment names, and only that spelling
//! parses: `lease.claim-12` and `lease.claim-00000012` would otherwise be two names for one
//! epoch, and both could be created.
//!
//! Claim files are a secondary signal: a new one can stay invisible to Windows `stat`/readdir
//! for up to 9.9 s. The record's epoch is authoritative.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

use super::clock::unix_ms;
use super::names;
use crate::fsio;
use crate::names::MAX_EPOCH;

pub use super::names::Claims;

/// A project claim's name ([`super::names::project_claim`]).
pub fn claim_name(epoch: u64) -> String {
    super::names::project_claim(epoch)
}

/// The epoch of a canonical project claim name.
pub fn parse_claim(name: &str) -> Option<u64> {
    super::names::parse_project_claim(name)
}

/// A claim file found in the folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaimFile {
    pub epoch: u64,
    /// Its mtime in server time, `None` if it could not be read. A claim is never modified
    /// after it is written, but a client's cached stat need not be the server's: a Linux cifs
    /// deferred close can stamp the client's own clock on a file it wrote (spec §3.13 item
    /// 4), so on Linux the mtime is asked of the server ([`fsio::modified_on_server`]).
    /// Elsewhere it comes from the directory listing (Windows: without opening the file,
    /// which a pending deletion would refuse).
    pub server_ms: Option<i64>,
}

/// The claim files in `dir`, by epoch. Transient errors ([`fsio::is_transient`]) are
/// retried as [`super::record`] reads are, for up to [`fsio::RETRIES`] × [`fsio::RETRY_DELAY`].
pub fn list(dir: &Path) -> io::Result<Vec<ClaimFile>> {
    list_in(dir, Claims::Project)
}

/// [`list`] of `claims` in `dir` (`leases/` for a branch's: only that branch's claims).
pub fn list_in(dir: &Path, claims: Claims) -> io::Result<Vec<ClaimFile>> {
    let found = retried(|| list_once(dir, &|n| claims.parse(n).map(|e| ((), e))))?;
    Ok(found.into_iter().map(|((), c)| c).collect())
}

/// Every branch's claims in `leases/` `dir`, by branch, from one listing (the shared fence
/// pass, spec 4 §4.9.3 step 2), each branch's by epoch.
pub fn list_branches(dir: &Path) -> io::Result<BTreeMap<String, Vec<ClaimFile>>> {
    let found = retried(|| {
        list_once(dir, &|n| match names::parse_leases_entry(n) {
            Some(names::LeaseFile::Claim(b, e)) => Some((b, e)),
            _ => None,
        })
    })?;
    let mut out: BTreeMap<String, Vec<ClaimFile>> = BTreeMap::new();
    for (b, c) in found {
        out.entry(b).or_default().push(c);
    }
    Ok(out)
}

/// `list` retrying transient errors ([`list`]'s docs).
fn retried<T>(list: impl Fn() -> io::Result<T>) -> io::Result<T> {
    let mut attempt = 0;
    loop {
        match list() {
            Err(e) if attempt < fsio::RETRIES && fsio::is_transient(&e) => {
                attempt += 1;
                std::thread::sleep(fsio::RETRY_DELAY);
            }
            result => return result,
        }
    }
}

/// One listing of `dir`: the claims `parse` names (a key and the epoch), sorted by key and
/// epoch.
fn list_once<K: Ord>(
    dir: &Path,
    parse: &dyn Fn(&str) -> Option<(K, u64)>,
) -> io::Result<Vec<(K, ClaimFile)>> {
    #[cfg(any(test, feature = "test-hooks"))]
    if let Some(kind) = hook(dir, |h| {
        h.listings += 1;
        h.fail_list.take()
    }) {
        return Err(io::Error::new(kind, "injected listing failure"));
    }
    let mut out = vec![];
    for e in fs::read_dir(dir)? {
        let e = e?;
        let Some((key, epoch)) = e.file_name().to_str().and_then(parse) else {
            continue;
        };
        #[cfg(target_os = "linux")]
        let mtime = fs::File::open(e.path())
            .and_then(|f| fsio::modified_on_server(&f))
            .ok();
        #[cfg(not(target_os = "linux"))]
        let mtime = e.metadata().and_then(|m| m.modified()).ok();
        #[cfg(any(test, feature = "test-hooks"))]
        if hidden(dir, mtime) {
            continue;
        }
        let claim = ClaimFile {
            epoch,
            server_ms: mtime.map(unix_ms),
        };
        out.push((key, claim));
    }
    out.sort_by(|(a, x), (b, y)| a.cmp(b).then(x.epoch.cmp(&y.epoch)));
    Ok(out)
}

/// Per-folder test hooks.
#[cfg(any(test, feature = "test-hooks"))]
#[derive(Debug, Default)]
struct Hooks {
    lag: Option<std::time::Duration>,
    fail_list: Option<io::ErrorKind>,
    keep_backed_off: bool,
    /// Listings attempted ([`listings_for_test`]).
    listings: u64,
}

#[cfg(any(test, feature = "test-hooks"))]
fn hook<T>(dir: &Path, f: impl FnOnce(&mut Hooks) -> T) -> T {
    static HOOKS: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<std::path::PathBuf, Hooks>>,
    > = std::sync::OnceLock::new();
    let mut all = super::clock::lock(HOOKS.get_or_init(Default::default));
    f(all.entry(dir.to_path_buf()).or_default())
}

/// Test hook: listings of `dir` leave out claims younger than `lag` (real time), as the
/// Windows SMB client does for up to 9.9 s. Creating a claim still finds the name taken.
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub fn hide_young_claims(dir: &Path, lag: std::time::Duration) {
    hook(dir, |h| h.lag = Some(lag));
}

/// Test hook: the next listing of `dir` fails with `kind` (once).
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub fn fail_next_list_for_test(dir: &Path, kind: io::ErrorKind) {
    hook(dir, |h| h.fail_list = Some(kind));
}

/// Test hook: the listings of `dir` attempted so far (by anyone in this process).
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub fn listings_for_test(dir: &Path) -> u64 {
    hook(dir, |h| h.listings)
}

/// Test hook: an acquisition that backs off in `dir` never gets to remove its claim (it
/// crashed, or its delete is slow).
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub fn keep_backed_off_claims_for_test(dir: &Path) {
    hook(dir, |h| h.keep_backed_off = true);
}

#[cfg(any(test, feature = "test-hooks"))]
fn hidden(dir: &Path, mtime: Option<std::time::SystemTime>) -> bool {
    let Some(lag) = hook(dir, |h| h.lag) else {
        return false;
    };
    mtime.is_none_or(|t| t.elapsed().map_or(true, |age| age < lag))
}

/// What [`claim_next`] got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Claimed {
    pub epoch: u64,
}

/// Claims epoch `base + 1` for `server_id`, and only that one. `AlreadyExists` if it is
/// taken: someone else is acquiring (or acquired) from the same view, possibly with a claim
/// our listing cannot see yet. The caller backs off **without creating anything**: a claim
/// at `base + 2` could never lead to an acquisition (the winner's record changes what it
/// judged), but it would fence the winner, since a claim above a holder's epoch loses it the
/// lease.
///
/// Transient errors ([`fsio::is_transient`]) are retried as listings are. On Windows that
/// covers a name still pending deletion (a claimant that backed off, or `remove_below`,
/// deleting it while a handle is open), whose `create_new` fails with `ERROR_ACCESS_DENIED`
/// rather than `AlreadyExists`. Every attempt is a `create_new` of that one name, which the
/// file server decides, so retrying never gives the name two owners: once the delete is done
/// one claimant creates it and any other gets `AlreadyExists`. Still failing after the
/// retries is an error, and the caller tries again on its next attempt.
///
/// Never adopts a claim it finds taken ([`claim_next_with`] does, under the server-data lock).
pub fn claim_next(dir: &Path, base: u64, server_id: &str) -> io::Result<Claimed> {
    claim_next_in(dir, Claims::Project, base, server_id)
}

/// [`claim_next`] among `claims` in `dir` (`leases/` for a branch's), writing `server_id` (a
/// branch claim's is the device hash). Never adopts a claim it finds taken.
pub fn claim_next_in(
    dir: &Path,
    claims: Claims,
    base: u64,
    server_id: &str,
) -> io::Result<Claimed> {
    claim_next_with(dir, claims, base, server_id, false)
}

/// [`claim_next_in`]. A `create_new` can land and still report a transient error (a lost reply,
/// #57): the retry then finds the name taken. With `adopt_own`, a name holding our server id
/// is that earlier attempt's claim, and it is ours: kept, not backed off from (an orphan claim
/// of ours would hold every acquisition off for 45 s). The caller passes `adopt_own` only while
/// the server-data lock proves no other acquisition under our id runs (`super::server_lock`:
/// held, on local server data), in this process or another of this server data (the lease
/// registry does not serialise acquisitions in progress; the lock does). Two live servers
/// sharing an id are refused as `SERVER_ID_SHARED` (`authority` docs, the invariant stage 3
/// keeps).
pub(crate) fn claim_next_with(
    dir: &Path,
    claims: Claims,
    base: u64,
    server_id: &str,
    adopt_own: bool,
) -> io::Result<Claimed> {
    let epoch = base + 1;
    if epoch > MAX_EPOCH {
        return Err(io::Error::other(format!(
            "lease epoch {epoch} is above {MAX_EPOCH}"
        )));
    }
    let path = dir.join(claims.name(epoch));
    let mut attempt = 0;
    loop {
        match create(dir, &path, server_id) {
            Err(e) if attempt < fsio::RETRIES && fsio::is_transient(&e) => {
                attempt += 1;
                std::thread::sleep(fsio::RETRY_DELAY);
            }
            Err(e)
                if adopt_own
                    && attempt > 0
                    && e.kind() == io::ErrorKind::AlreadyExists
                    && owner_in(dir, claims, epoch).as_deref() == Some(server_id) =>
            {
                return Ok(Claimed { epoch });
            }
            result => return result.map(|()| Claimed { epoch }),
        }
    }
}

fn create(dir: &Path, path: &Path, server_id: &str) -> io::Result<()> {
    #[cfg(any(test, feature = "test-hooks"))]
    if super::hooks::faults(dir, |f| {
        let deny = f.deny_claims > 0;
        f.deny_claims = f.deny_claims.saturating_sub(1);
        deny
    }) {
        return Err(super::hooks::delete_pending());
    }
    // Never through a link (`crate::reserved`).
    crate::reserved::no_links(dir)?;
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    let result = file
        .write_all(server_id.as_bytes())
        .and_then(|()| fsio::sync_file(&file));
    if result.is_err() {
        // The name is ours either way; a claim without content is still a claim.
        let _ = fs::remove_file(path);
    }
    #[cfg(any(test, feature = "test-hooks"))]
    if result.is_ok() && super::hooks::faults(dir, |f| std::mem::take(&mut f.claim_lands_failing)) {
        return Err(super::hooks::delete_pending());
    }
    result
}

/// Who wrote claim `epoch`, if readable.
pub fn owner(dir: &Path, epoch: u64) -> Option<String> {
    owner_in(dir, Claims::Project, epoch)
}

/// Who wrote claim `epoch` among `claims` in `dir`, if readable.
pub fn owner_in(dir: &Path, claims: Claims, epoch: u64) -> Option<String> {
    let bytes = fsio::read_uncached_once(&dir.join(claims.name(epoch))).ok()?;
    let s = String::from_utf8(bytes).ok()?;
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_string())
}

/// Removes our own claim `epoch` (an acquisition that backed off). Best effort.
pub fn remove(dir: &Path, epoch: u64) {
    remove_in(dir, Claims::Project, epoch);
}

/// [`remove`] among `claims` in `dir`.
pub fn remove_in(dir: &Path, claims: Claims, epoch: u64) {
    #[cfg(any(test, feature = "test-hooks"))]
    if hook(dir, |h| h.keep_backed_off) {
        return;
    }
    if crate::reserved::no_links(dir).is_err() {
        return;
    }
    let _ = fs::remove_file(dir.join(claims.name(epoch)));
}

/// Removes every claim below `epoch`, so a missing `lease.json` beside an old claim does not
/// read as "held" forever. Best effort: what fails is retried after the next acquisition.
pub fn remove_below(dir: &Path, epoch: u64) {
    remove_below_in(dir, Claims::Project, epoch);
}

/// [`remove_below`] among `claims` in `dir`: a branch's acquisition removes only its own
/// branch's older claims.
pub fn remove_below_in(dir: &Path, claims: Claims, epoch: u64) {
    for c in list_in(dir, claims).unwrap_or_default() {
        if c.epoch < epoch && crate::reserved::no_links(dir).is_ok() {
            let _ = fs::remove_file(dir.join(claims.name(c.epoch)));
        }
    }
}

/// The highest epoch in a segment name under `<dir>/segments/*/` (0 if none or unreadable).
/// With every lease file gone (deleted, or a damaged record whose claims were removed), the
/// segments still carry the epochs used, so a new one never repeats them.
pub(super) fn highest_segment_epoch(dir: &Path) -> u64 {
    crate::reserved::subdirs(&dir.join("segments"))
        .into_iter()
        // The project lease's fallback reads what it can (unchanged until plan Task 5a).
        .map(|b| highest_in(&b).unwrap_or(0))
        .max()
        .unwrap_or(0)
}

/// [`highest_segment_epoch`] of branch `branch` alone: `<dir>/segments/<branch>/` (spec 4
/// §4.9.3: epochs are per branch), by the store's floor rules (`SegmentStore`'s
/// `highest_branch_segment_epoch`): a directory that is not there, or a link where it
/// belongs, reads 0; a listing that fails or is cut short is an error, so no claim is made
/// below an epoch the branch already used. The fallback of a branch contender asked without
/// a floor.
pub(super) fn highest_branch_segment_epoch(dir: &Path, branch: &str) -> io::Result<u64> {
    let branch_dir = dir.join("segments").join(branch);
    match crate::reserved::no_links(&branch_dir) {
        Err(e) if crate::reserved::is_linked(&e) => return Ok(0),
        other => other?,
    }
    highest_in(&branch_dir)
}

/// The highest epoch in a segment name in `branch_dir` (0 if none, or no such directory).
fn highest_in(branch_dir: &Path) -> io::Result<u64> {
    let files = match std::fs::read_dir(branch_dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(0),
        other => other?,
    };
    let mut highest = 0;
    for f in files {
        let name = f?.file_name();
        if let Some(n) = name.to_str().and_then(crate::names::SegmentName::parse) {
            highest = highest.max(n.epoch());
        }
    }
    Ok(highest)
}
