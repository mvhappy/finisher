//! `lease.json` (spec §3.5 "Record"; parent spec §27.9 v3 "Record"): a fixed 512-byte record,
//! created once (published whole, never replacing) and then always rewritten **in place**,
//! never renamed over (after a Mac
//! rename-over, Windows reported the file missing for up to 5 s).
//!
//! Layout ([`frame`]): compact JSON body, `\n`, the CRC-32C of the body as 8 lowercase hex
//! digits, `\n`, then ASCII spaces up to 512 bytes. A fixed size means an in-place rewrite
//! always covers the whole previous record; the CRC catches a torn or partial read.
//!
//! Two versions: v1 ([`LeaseRecord`]) is the project lease's `lease.json`; v4
//! ([`BranchRecord`], spec 4 §4.9.3) is a branch's `leases/<branch>.json`, same framing. Each
//! decoder reads only its own version.

use std::io::{self, ErrorKind};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::fsio;

pub const RECORD_SIZE: usize = 512;
pub const MAGIC: &str = "finisher-lease";
pub const VERSION: u32 = 1;
/// A branch record's version ([`BranchRecord`]).
pub const BRANCH_VERSION: u32 = 4;
/// The project record's file name in `.finisher/`.
pub const FILE: &str = super::names::RECORD;

/// The fields of `lease.json`, serialised in this order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LeaseRecord {
    pub magic: String,
    pub version: u32,
    pub server_id: String,
    pub epoch: u64,
    /// Incremented by every heartbeat of this epoch (0 when acquired).
    pub heartbeat: u64,
    /// Who holds it, for people: machine name and app version.
    pub holder: String,
    /// The holder's server time ([`super::clock::ServerClock::now_server_ms`]) when it wrote
    /// this record. Observers judge staleness against their own server time, never their
    /// wall clock.
    pub probe_server_ms: i64,
    /// Written once by the holder's clean close ([`super::Lease::release`]), as its last
    /// write: the lease is free, and anyone may take it at once (at a fresh epoch through a
    /// claim, like a missing record). Only the holder writes it, after the same fence as a
    /// heartbeat. Omitted while held, so a held record reads as before.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub released: bool,
}

impl LeaseRecord {
    pub fn new(
        server_id: &str,
        epoch: u64,
        heartbeat: u64,
        holder: &str,
        probe_server_ms: i64,
    ) -> Self {
        LeaseRecord {
            magic: MAGIC.to_string(),
            version: VERSION,
            server_id: server_id.to_string(),
            epoch,
            heartbeat,
            holder: holder.to_string(),
            probe_server_ms,
            released: false,
        }
    }
}

/// A branch's lease record, v4 (spec 4 §4.9.3 "Layout"): `leases/<branch>.json`, framed as
/// `lease.json` ([`frame`]), written only on acquire, release and takeover. Liveness is not in
/// it: it comes from the beat of the server it names ([`super::beat`]).
///
/// **Privacy** (§4.9.2): `server_id`, `holder` and `relay_for` are device hashes
/// ([`super::names::own_id`]); [`decode_branch`] refuses anything else there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchRecord {
    pub magic: String,
    pub version: u32,
    /// The holder's device hash in the project.
    pub server_id: String,
    /// The holding process's run, a ULID minted per process: a beat naming another run means
    /// the process that took this lease is gone.
    pub run: String,
    pub epoch: u64,
    /// Who holds it: the holder's device hash (status adds the name `devices/` claims for it).
    pub holder: String,
    /// The holder's server time ([`super::clock::ServerClock::now_server_ms`]) when it wrote
    /// this record: a missing beat is judged by it, as a claim beside a missing record (§3.5).
    pub stamp_server_ms: i64,
    /// Set when the branch's effective appender is not claimed in this folder: the lease is
    /// held as a relay for that device (§4.9.4). Omitted otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay_for: Option<String>,
    /// Written by the holder's clean close or idle release, as the epoch's last write (as
    /// [`LeaseRecord::released`]). Omitted while held.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub released: bool,
}

impl BranchRecord {
    pub fn new(server_id: &str, run: &str, epoch: u64, holder: &str, stamp_server_ms: i64) -> Self {
        BranchRecord {
            magic: MAGIC.to_string(),
            version: BRANCH_VERSION,
            server_id: server_id.to_string(),
            run: run.to_string(),
            epoch,
            holder: holder.to_string(),
            stamp_server_ms,
            relay_for: None,
            released: false,
        }
    }
}

/// The 512 bytes of `r`. Its ids are device hashes and its run a server-id-shaped ULID, so the
/// body always fits.
pub fn encode_branch(r: &BranchRecord) -> [u8; RECORD_SIZE] {
    use super::names::is_device_hash;
    debug_assert!(
        is_device_hash(&r.server_id)
            && is_device_hash(&r.holder)
            && r.relay_for.as_deref().is_none_or(is_device_hash),
        "a v4 record's ids are device hashes"
    );
    let body = serde_json::to_vec(r).unwrap_or_default();
    debug_assert!(body.len() + 10 <= RECORD_SIZE, "{} bytes", body.len());
    frame_cut(&body)
}

/// The v4 record in `bytes`, or `None` unless they are exactly one well-formed record of our
/// magic and version 4 with every field present and its ids device hashes. A v1 record, a
/// newer version, a beat or a torn read is `None`: the caller treats it as unreadable.
pub fn decode_branch(bytes: &[u8]) -> Option<BranchRecord> {
    use super::names::is_device_hash;
    let r: BranchRecord = serde_json::from_slice(unframe(bytes)?).ok()?;
    (r.magic == MAGIC
        && r.version == BRANCH_VERSION
        && is_device_hash(&r.server_id)
        && is_device_hash(&r.holder)
        && r.relay_for.as_deref().is_none_or(is_device_hash)
        && super::valid_server_id(&r.run))
    .then_some(r)
}

/// The 512 bytes of `r`. A holder description too long to fit is cut at a character
/// boundary (server ids are checked by [`super::valid_server_id`], so the rest always fits).
pub fn encode(r: &LeaseRecord) -> [u8; RECORD_SIZE] {
    let mut r = r.clone();
    loop {
        let body = serde_json::to_vec(&r).unwrap_or_default();
        if let Some(out) = frame(&body) {
            return out;
        }
        if r.holder.is_empty() {
            return frame_cut(&body);
        }
        let keep = r.holder.chars().count().saturating_sub(1);
        r.holder = r.holder.chars().take(keep).collect();
    }
}

/// The record in `bytes`, or `None` unless they are exactly one well-formed record: 512 bytes,
/// a matching CRC, space padding, our magic and version 1. A newer version is `None` too:
/// the caller treats it as unreadable (held when acquiring, lost when fencing).
pub fn decode(bytes: &[u8]) -> Option<LeaseRecord> {
    let r: LeaseRecord = serde_json::from_slice(unframe(bytes)?).ok()?;
    (r.magic == MAGIC && r.version == VERSION).then_some(r)
}

/// `body` framed as §3.5 says, or `None` if it does not fit in [`RECORD_SIZE`].
pub fn frame(body: &[u8]) -> Option<[u8; RECORD_SIZE]> {
    (body.len() + 10 <= RECORD_SIZE).then(|| frame_cut(body))
}

/// [`frame`], cutting a body too long to fit: what is kept is no JSON, so it never decodes
/// (only a body that does not fit even without its holder gets here).
pub(crate) fn frame_cut(body: &[u8]) -> [u8; RECORD_SIZE] {
    let mut out = [b' '; RECORD_SIZE];
    let n = body.len().min(RECORD_SIZE - 10);
    out[..n].copy_from_slice(&body[..n]);
    out[n] = b'\n';
    out[n + 1..n + 9].copy_from_slice(format!("{:08x}", crc32c::crc32c(&body[..n])).as_bytes());
    out[n + 9] = b'\n';
    out
}

/// The body of one framed record (512 bytes, a matching CRC, space padding), if `bytes` are.
pub(crate) fn unframe(bytes: &[u8]) -> Option<&[u8]> {
    if bytes.len() != RECORD_SIZE {
        return None;
    }
    let n = bytes.iter().position(|b| *b == b'\n')?;
    let (body, rest) = (&bytes[..n], &bytes[n + 1..]);
    let crc = rest.get(..8)?;
    if rest.get(8) != Some(&b'\n') || !rest[9..].iter().all(|b| *b == b' ') {
        return None;
    }
    let hex = crc
        .iter()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b));
    (hex && std::str::from_utf8(crc).ok()? == format!("{:08x}", crc32c::crc32c(body)))
        .then_some(body)
}

/// Whether `seen` (a record read that does not decode) is provably a write of `tried` over
/// `prev` landed in part (#55 review): no longer than `tried`, at least as long as `prev`, and
/// every byte that of `tried` or `prev` at its place. Another server's record differs from
/// both in its server id, epoch or holder, so it never passes.
pub(crate) fn provably_ours(seen: &[u8], prev: &[u8], tried: &[u8]) -> bool {
    seen.len() <= tried.len()
        && seen.len() >= prev.len()
        && seen
            .iter()
            .enumerate()
            .all(|(i, b)| *b == tried[i] || prev.get(i) == Some(b))
}

/// What a read of `lease.json` (or, as `Seen<BranchRecord>`, of a branch's record) found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Seen<R = LeaseRecord> {
    Missing,
    /// Present and empty: the name a publish without hard links created before it moved its
    /// record in (`acquire::publish`). No record; a crash between the two leaves it.
    Placeholder,
    /// Present, but not one valid record (bad CRC, torn, newer version): the raw bytes.
    Corrupt(Vec<u8>),
    Valid(R),
}

/// Reads `path` uncached ([`fsio::read_uncached_once`], with delete sharing on Windows), retrying
/// transient errors ([`fsio::is_transient`]) for up to [`fsio::RETRIES`] × [`fsio::RETRY_DELAY`].
/// `Err` is "unreadable": held when acquiring; when fencing, that look cannot tell (`fence`).
pub(crate) fn read(path: &Path) -> io::Result<Seen> {
    read_with(path, &|| fsio::read_uncached_once(path))
}

/// [`read`], the bytes read by `bytes` (the release reads through the folder's handle,
/// `super::folder`). `path` names the record, for test faults.
pub(crate) fn read_with(path: &Path, bytes: &dyn Fn() -> io::Result<Vec<u8>>) -> io::Result<Seen> {
    // Read only by the test faults: a build without them still takes it (#649).
    #[cfg(not(any(test, feature = "test-hooks")))]
    let _ = path;
    #[cfg(any(test, feature = "test-hooks"))]
    let faults = || injected(path);
    #[cfg(not(any(test, feature = "test-hooks")))]
    let faults = || None;
    read_faulted(bytes, decode, &faults)
}

/// One read of the record `bytes` gives, decoded by `decode`, retrying transient errors as
/// [`read`] does (a branch's record: [`decode_branch`]).
pub(crate) fn read_as<R>(
    bytes: &dyn Fn() -> io::Result<Vec<u8>>,
    decode: fn(&[u8]) -> Option<R>,
) -> io::Result<Seen<R>> {
    read_faulted(bytes, decode, &|| None)
}

/// [`read_as`], asking `faults` before every attempt for a scripted outcome (test hooks).
fn read_faulted<R>(
    bytes: &dyn Fn() -> io::Result<Vec<u8>>,
    decode: fn(&[u8]) -> Option<R>,
    faults: &dyn Fn() -> Option<io::Result<Seen<R>>>,
) -> io::Result<Seen<R>> {
    let mut attempt = 0;
    loop {
        if let Some(seen) = faults() {
            return seen;
        }
        match bytes() {
            Ok(bytes) if bytes.is_empty() => return Ok(Seen::Placeholder),
            Ok(bytes) => {
                return Ok(match decode(&bytes) {
                    Some(r) => Seen::Valid(r),
                    None => Seen::Corrupt(bytes),
                });
            }
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Seen::Missing),
            Err(e) if attempt < fsio::RETRIES && fsio::is_transient(&e) => {
                attempt += 1;
                std::thread::sleep(fsio::RETRY_DELAY);
            }
            Err(e) => return Err(e),
        }
    }
}

/// A holder's look at its own record re-reads one that does not decode this many more
/// times…
const SETTLE_READS: u32 = 10;
/// …this far apart (the S10 spike's values): a torn or short SMB read, or another server's
/// in-place write caught halfway, settles into one valid record.
const SETTLE_DELAY: std::time::Duration = std::time::Duration::from_millis(20);

/// [`read`], re-reading a [`Seen::Corrupt`] (or an empty read: a holder's record is never
/// empty, so that read was short) up to [`SETTLE_READS`] times. Still corrupt
/// after that is returned as such; the holder then cannot tell, and retries (the self-fence
/// deadline bounds it).
pub(crate) fn read_settled(path: &Path) -> io::Result<Seen> {
    read_settled_with(path, &|| fsio::read_uncached_once(path))
}

/// [`read_settled`] through [`read_with`].
pub(crate) fn read_settled_with(
    path: &Path,
    bytes: &dyn Fn() -> io::Result<Vec<u8>>,
) -> io::Result<Seen> {
    settled(&|| read_with(path, bytes))
}

/// A branch's record at `path`, uncached, re-read as [`read_settled`] does.
pub(crate) fn read_branch_settled(path: &Path) -> io::Result<Seen<BranchRecord>> {
    read_branch_settled_with(path, &|| fsio::read_uncached_once(path))
}

/// [`read_branch_settled`], the bytes read by `bytes` (a release reads through the folder's
/// handle, `super::folder`). `path` names the record, for test faults.
pub(crate) fn read_branch_settled_with(
    path: &Path,
    bytes: &dyn Fn() -> io::Result<Vec<u8>>,
) -> io::Result<Seen<BranchRecord>> {
    #[cfg(not(any(test, feature = "test-hooks")))]
    let _ = path;
    #[cfg(any(test, feature = "test-hooks"))]
    let faults = || injected_branch(path);
    #[cfg(not(any(test, feature = "test-hooks")))]
    let faults = || None;
    settled(&|| read_faulted(bytes, decode_branch, &faults))
}

fn settled<R>(read: &dyn Fn() -> io::Result<Seen<R>>) -> io::Result<Seen<R>> {
    let mut seen = read();
    for _ in 0..SETTLE_READS {
        if !matches!(seen, Ok(Seen::Corrupt(_) | Seen::Placeholder)) {
            break;
        }
        std::thread::sleep(SETTLE_DELAY);
        seen = read();
    }
    seen
}

/// A branch record's read scripted by [`super::hooks::fault_branch_record_reads_for_test`], if
/// any; every attempt is counted.
#[cfg(any(test, feature = "test-hooks"))]
fn injected_branch(path: &Path) -> Option<io::Result<Seen<BranchRecord>>> {
    use super::hooks::{ReadFault, faults};
    use super::names::{LeaseFile, parse_leases_entry};
    let dir = path.parent()?;
    let Some(LeaseFile::Record(branch)) = parse_leases_entry(path.file_name()?.to_str()?) else {
        return None;
    };
    let fault = faults(dir, |f| {
        f.branch_read_count += 1;
        f.branch_reads.get_mut(&branch)?.pop_front()
    })?;
    match fault {
        ReadFault::Real | ReadFault::Stale => None,
        ReadFault::Error(kind) => Some(Err(io::Error::new(kind, "injected read failure"))),
        ReadFault::Torn => {
            let mut bytes = fsio::read_uncached_once(path).unwrap_or_default();
            bytes.truncate(bytes.len() / 2);
            Some(Ok(Seen::Corrupt(bytes)))
        }
    }
}

/// A read scripted by [`super::hooks::fault_record_reads_for_test`], if any.
#[cfg(any(test, feature = "test-hooks"))]
fn injected(path: &Path) -> Option<io::Result<Seen>> {
    use super::hooks::{ReadFault, faults};
    let dir = path.parent()?;
    match faults(dir, |f| f.reads.pop_front())? {
        ReadFault::Real => None,
        ReadFault::Error(kind) => Some(Err(io::Error::new(kind, "injected read failure"))),
        ReadFault::Torn => {
            let mut bytes = fsio::read_uncached_once(path).unwrap_or_default();
            bytes.truncate(bytes.len() / 2);
            Some(Ok(Seen::Corrupt(bytes)))
        }
        ReadFault::Stale => {
            let mut r = decode(&fsio::read_uncached_once(path).ok()?)?;
            r.heartbeat = r.heartbeat.checked_sub(1)?;
            Some(Ok(Seen::Valid(r)))
        }
    }
}
