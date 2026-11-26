//! Every lease file name, in one place (spec §3.5 "Files", §4.9.3 "Layout").
//!
//! Project scope (§3.5; the store's until U2 stage 3's switch, Task 5a; now read only for
//! `OLD_LAYOUT`/`NEWER_FORMAT` folders, rewinds and scans of folders without `leases/`), in
//! `.finisher/`:
//! - `lease.json` ([`RECORD`]) and `lease.claim-<epoch:08>` ([`project_claim`]).
//!
//! Per branch (§4.9.3), in `.finisher/leases/` ([`LEASES_DIR`]):
//! - `<branch>.json` ([`branch_record`]), the record v4 ([`super::record::BranchRecord`]);
//! - `<branch>.claim-<epoch:08>` ([`branch_claim`]);
//! - `<deviceHash>.beat` ([`beat`]), one per server ([`super::beat`]).
//!
//! And `lease.probe-<id>` ([`probe`]) in `.finisher/`, unchanged except that stage 3 names it
//! by the device hash.
//!
//! **Privacy** (§4.9.2): the per-branch files name and identify a server only by its device
//! hash in the project ([`own_id`]), never by its server id. A branch id (`main`, or `br<n>`
//! with an optional `_<tag>`) and a device hash (64 lower-case hex) never collide: `main` and
//! `br…` hold letters outside hex, so every name in `leases/` parses to one kind
//! ([`parse_leases_entry`]).

/// The project-scope record's name in `.finisher/`.
pub const RECORD: &str = "lease.json";
/// The directory of the per-branch lease files, in `.finisher/`.
pub const LEASES_DIR: &str = "leases";
/// The prefix of every probe file's name.
pub const PROBE_PREFIX: &str = "lease.probe-";

/// The prefix of every project-scope claim's name.
pub const PROJECT_CLAIM_PREFIX: &str = "lease.claim-";
const CLAIM_INFIX: &str = ".claim-";
const RECORD_SUFFIX: &str = ".json";
const BEAT_SUFFIX: &str = ".beat";

/// This server's id in every lease file stage 3 writes: its device hash in the project
/// (`devices::device_hash`). The per-branch contender, the beat's read-back and the fence pass
/// all compare a file's `serverId` with this, and only this.
pub fn own_id(project_id: &str, server_id: &str) -> String {
    crate::devices::device_hash(project_id, server_id)
}

/// Whether `s` is a device hash: 64 lower-case hex digits.
pub fn is_device_hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Whether `s` is a branch id: `main`, or `br<n>` with an optional `_<tag>` (spec §3.3, §4.9.1).
pub fn is_branch_id(s: &str) -> bool {
    s == fin_core::branch::MAIN || fin_core::branch::id_number(s).is_some()
}

/// The probe file's name in `.finisher/` for the server named `id`: `lease.probe-<id>`. Each
/// server only ever writes its own ([`super::ServerClock`]).
pub fn probe(id: &str) -> String {
    format!("{PROBE_PREFIX}{id}")
}

/// The id a probe file's name carries, if it is one.
pub fn parse_probe(name: &str) -> Option<&str> {
    name.strip_prefix(PROBE_PREFIX).filter(|id| !id.is_empty())
}

/// A project-scope claim's name: `lease.claim-<epoch:08>`.
pub fn project_claim(epoch: u64) -> String {
    Claims::Project.name(epoch)
}

/// The epoch of a canonical project-scope claim name.
pub fn parse_project_claim(name: &str) -> Option<u64> {
    Claims::Project.parse(name)
}

/// Branch `branch`'s record in `leases/`: `<branch>.json`.
pub fn branch_record(branch: &str) -> String {
    debug_assert!(is_branch_id(branch), "{branch}");
    format!("{branch}{RECORD_SUFFIX}")
}

/// Branch `branch`'s claim `epoch` in `leases/`: `<branch>.claim-<epoch:08>`.
pub fn branch_claim(branch: &str, epoch: u64) -> String {
    Claims::Branch(branch).name(epoch)
}

/// The beat of the server whose device hash is `device`, in `leases/`: `<device>.beat`.
pub fn beat(device: &str) -> String {
    debug_assert!(is_device_hash(device), "{device}");
    format!("{device}{BEAT_SUFFIX}")
}

/// Which claims: the project's in `.finisher/`, or one branch's in `leases/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Claims<'a> {
    Project,
    Branch(&'a str),
}

impl Claims<'_> {
    /// Claim `epoch`'s name, always with 8 digits (as segment names): only that spelling
    /// parses, so one epoch never has two names that could both be created.
    pub fn name(self, epoch: u64) -> String {
        match self {
            Claims::Project => format!("{PROJECT_CLAIM_PREFIX}{epoch:08}"),
            Claims::Branch(b) => {
                debug_assert!(is_branch_id(b), "{b}");
                format!("{b}{CLAIM_INFIX}{epoch:08}")
            }
        }
    }

    /// The epoch of one of these claims' canonical names.
    pub fn parse(self, name: &str) -> Option<u64> {
        let digits = match self {
            Claims::Project => name.strip_prefix(PROJECT_CLAIM_PREFIX)?,
            Claims::Branch(b) => name.strip_prefix(b)?.strip_prefix(CLAIM_INFIX)?,
        };
        epoch_digits(digits)
    }
}

fn epoch_digits(digits: &str) -> Option<u64> {
    (digits.len() == 8 && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| digits.parse().ok())
        .flatten()
}

/// One lease file in `leases/`, by its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeaseFile {
    /// `<branch>.json`.
    Record(String),
    /// `<branch>.claim-<epoch:08>`.
    Claim(String, u64),
    /// `<deviceHash>.beat`.
    Beat(String),
}

/// What the entry `name` of `leases/` is, or `None` for anything that is not exactly one of
/// [`LeaseFile`]'s names (a temp file, a sync client's conflict copy, a foreign file).
pub fn parse_leases_entry(name: &str) -> Option<LeaseFile> {
    if let Some(device) = name.strip_suffix(BEAT_SUFFIX) {
        return is_device_hash(device).then(|| LeaseFile::Beat(device.to_string()));
    }
    if let Some(branch) = name.strip_suffix(RECORD_SUFFIX) {
        return is_branch_id(branch).then(|| LeaseFile::Record(branch.to_string()));
    }
    let (branch, digits) = name.split_once(CLAIM_INFIX)?;
    let epoch = epoch_digits(digits)?;
    is_branch_id(branch).then(|| LeaseFile::Claim(branch.to_string(), epoch))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The one function the per-branch paths compare a file's `serverId` with: pinned to the
    /// device hash, byte for byte, so it can never drift from `devices::device_hash`.
    #[test]
    fn own_id_is_pinned() {
        assert_eq!(
            own_id("p", "s"),
            "bf81d34ff50105cb4ca6e920bc56cbde847d05f58b64c801bb7381b27e02e36d"
        );
        assert_eq!(own_id("p", "s"), crate::devices::device_hash("p", "s"));
        assert!(is_device_hash(&own_id("p", "s")));
    }
}
