//! [`LeaseTops`]: the highest epoch the lease files back, per branch, for rewind condition (c)
//! (`crate::import::rewind`: a winner's epoch must be backed by a lease record or claim at or
//! above it, else it looks like a hand copy or a bug, not a takeover).
//!
//! - A folder with `leases/` (U2 stage 3) backs branch `b` by `leases/<b>.json` and the
//!   `leases/<b>.claim-*` only: a higher epoch in another branch's files does not back it
//!   (the store holds a lease per branch and writes each at its own epoch, Task 6).
//! - A folder without `leases/` (an `OLD_LAYOUT` folder, or one only older builds wrote)
//!   backs every branch by `lease.json` and the `lease.claim-*` in `.finisher/`.
//!
//! Folder I/O: read before an import pass takes the database lock.

use std::collections::BTreeMap;
use std::path::Path;

use fin_core::branch::MAIN;

use super::record::{self, Seen};
use super::{claim, names};
use crate::fsio;

/// The highest epoch the lease files name, by scope (module docs).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LeaseTops {
    /// `lease.json` and the project's claims (`None`: neither could be read).
    project: Option<u64>,
    /// `leases/` exists: each branch's highest record or claim epoch found there.
    branches: Option<BTreeMap<String, u64>>,
}

impl LeaseTops {
    /// Reads the lease files of `.finisher/` `dot` (uncached).
    pub fn read(dot: &Path) -> LeaseTops {
        let rec = match record::read(&dot.join(names::RECORD)) {
            Ok(Seen::Valid(r)) => Some(r.epoch),
            _ => None,
        };
        let claims = claim::list(dot)
            .ok()
            .and_then(|c| c.iter().map(|c| c.epoch).max());
        let dir = dot.join(names::LEASES_DIR);
        LeaseTops {
            project: rec.max(claims),
            branches: dir.is_dir().then(|| branches(&dir)),
        }
    }

    /// A folder whose `leases/` holds these tops, by branch (tests).
    pub fn of_branches(tops: &[(&str, u64)]) -> LeaseTops {
        LeaseTops {
            project: None,
            branches: Some(tops.iter().map(|(b, e)| (b.to_string(), *e)).collect()),
        }
    }

    /// A folder with only the project's files, at `top` (tests).
    pub fn of_project(top: Option<u64>) -> LeaseTops {
        LeaseTops {
            project: top,
            branches: None,
        }
    }

    /// The highest epoch backing a winner on `branch` (`None`: nothing backs one).
    pub fn top_for(&self, branch: &str) -> Option<u64> {
        match &self.branches {
            Some(tops) => tops.get(branch).copied(),
            None => self.project,
        }
    }
}

/// Each branch's highest epoch in `leases/` `dir`: its claims (one listing) and its record (the
/// branches with claims or a record, and `main`).
fn branches(dir: &Path) -> BTreeMap<String, u64> {
    let mut tops: BTreeMap<String, u64> = claim::list_branches(dir)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(b, c)| Some((b, c.iter().map(|c| c.epoch).max()?)))
        .collect();
    let mut wanted: std::collections::BTreeSet<String> = tops.keys().cloned().collect();
    wanted.insert(MAIN.to_string());
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if let Some(names::LeaseFile::Record(b)) =
            e.file_name().to_str().and_then(names::parse_leases_entry)
        {
            wanted.insert(b);
        }
    }
    for b in wanted {
        let path = dir.join(names::branch_record(&b));
        let read = record::read_as(&|| fsio::read_uncached_once(&path), record::decode_branch);
        if let Ok(Seen::Valid(r)) = read {
            let top = tops.entry(b).or_default();
            *top = (*top).max(r.epoch);
        }
    }
    tops
}

/// Whether `leases/` in `dot` holds a record of a server other than `own` (a device hash),
/// or one that cannot be read (any doubt counts): another server held a branch's lease.
pub(crate) fn another_holder(dot: &Path, own: &str) -> bool {
    let dir = dot.join(names::LEASES_DIR);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return false;
    };
    entries.flatten().any(|e| {
        let Some(names::LeaseFile::Record(b)) =
            e.file_name().to_str().and_then(names::parse_leases_entry)
        else {
            return false;
        };
        let path = dir.join(names::branch_record(&b));
        !matches!(
            record::read_as(&|| fsio::read_uncached_once(&path), record::decode_branch),
            Ok(Seen::Valid(r)) if r.server_id == own
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rewind condition (c) per branch (U2 stage 3 Task 5a): with `leases/`, branch `b` is
    /// backed by its own files, never by another branch's (`main`'s too, since Task 6).
    #[test]
    fn a_branch_is_backed_by_its_own_lease_files() {
        let t = LeaseTops::of_branches(&[(MAIN, 2), ("br1", 5), ("br2", 9)]);
        assert_eq!(t.top_for(MAIN), Some(2));
        assert_eq!(t.top_for("br1"), Some(5));
        assert_eq!(t.top_for("br2"), Some(9));
        assert_eq!(t.top_for("br3"), None, "main's lease backs only main");
        let t = LeaseTops::of_branches(&[("br2", 9)]);
        assert_eq!(t.top_for("br1"), None, "br2's claims do not back br1");
        assert_eq!(LeaseTops::of_project(Some(4)).top_for("br1"), Some(4));
    }

    #[test]
    fn the_files_are_read_per_branch() {
        let tmp = tempfile::tempdir().unwrap();
        let dot = tmp.path();
        assert_eq!(LeaseTops::read(dot), LeaseTops::of_project(None));
        std::fs::write(dot.join(names::project_claim(7)), b"x").unwrap();
        assert_eq!(LeaseTops::read(dot).top_for(MAIN), Some(7));
        let dir = dot.join(names::LEASES_DIR);
        std::fs::create_dir(&dir).unwrap();
        // With `leases/`, the project's files no longer back anything.
        assert_eq!(LeaseTops::read(dot).top_for(MAIN), None);
        std::fs::write(dir.join(names::branch_claim("br1", 3)), b"x").unwrap();
        std::fs::write(dir.join(names::branch_claim("br2", 8)), b"x").unwrap();
        let own = names::own_id("p", "s");
        let rec = record::BranchRecord::new(&own, "r", 4, &own, 0);
        std::fs::write(dir.join("main.json"), record::encode_branch(&rec)).unwrap();
        let t = LeaseTops::read(dot);
        assert_eq!(t.top_for(MAIN), Some(4));
        assert_eq!(
            t.top_for("br1"),
            Some(3),
            "its own claim, not main's record"
        );
        assert_eq!(t.top_for("br2"), Some(8));
    }
}
