//! What holds an analysis cache entry and what evicts it (plan 8C Task 14; split from
//! `store.rs`): pins, the status, the cap and eviction.
//!
//! - **Pins:** `job:<id>` (a running job's input), `project:<id>` (an artifact an open
//!   project's captions cite) and `refresh:<branch>:<key>` (every artifact made from an automatically
//!   refreshed asset's old content, kept while the refresh can be undone: 6E Task 29,
//!   [`Cache::pin_fingerprint`]) hold an entry against eviction; none outlives a server run.
//! - **Eviction:** least recently used first, unpinned only, down to the cap
//!   (`analysis.cacheMaxGiB`, default 2 GiB). Artifacts are regenerable.

use std::collections::BTreeMap;

use fin_core::CoreError;
use fin_core::analysis::ArtifactRef;

use super::store::{Cache, DEFAULT_CAP, GcResult, Status, bad, remove_any, valid_id};

/// A pin holder: `job:<id>`, `project:<id>` or `refresh:<branch>:<key>` (`refresh:<txId>`,
/// as before branches, too); each part an id (finisherd's `<key>`: the SHA-256 of the refresh's
/// txId, its first 32 hex digits).
pub fn check_holder(holder: &str) -> Result<(), CoreError> {
    let refresh = holder.strip_prefix("refresh:").is_some_and(|r| {
        r.split_once(':')
            .map_or(valid_id(r), |(b, t)| valid_id(b) && valid_id(t))
    });
    let ok = refresh
        || ["job:", "project:"]
            .iter()
            .find_map(|p| holder.strip_prefix(p))
            .is_some_and(valid_id);
    if ok {
        Ok(())
    } else {
        Err(bad(
            "holder",
            "a pin holder is job:<id>, project:<id> or refresh:<branch>:<key>",
        ))
    }
}

impl Cache {
    /// Pins `artifact` for `holder`; false when there is no such entry.
    pub fn pin(&mut self, artifact: &str, holder: &str) -> Result<bool, CoreError> {
        check_holder(holder)?;
        match ArtifactRef::parse(artifact) {
            Ok(r) => self.index.pin(&r.to_string(), holder),
            Err(_) => Ok(false),
        }
    }

    /// Pins every entry made from the source with `fingerprint` for `holder` (`refresh:<branch>:<key>`,
    /// 6E Task 29: an automatically refreshed asset's old content, while the refresh can be
    /// undone); how many it newly pinned.
    pub fn pin_fingerprint(&mut self, fingerprint: &str, holder: &str) -> Result<u64, CoreError> {
        check_holder(holder)?;
        self.index.pin_fingerprint(fingerprint, holder)
    }

    /// Removes `holder`'s pin of `artifact`; whether there was one.
    pub fn unpin(&mut self, artifact: &str, holder: &str) -> Result<bool, CoreError> {
        check_holder(holder)?;
        Ok(self.index.unpin(Some(artifact), holder)? > 0)
    }

    /// Removes every pin of `holder` (a job's end, a project's close); how many.
    pub fn release(&mut self, holder: &str) -> Result<u64, CoreError> {
        check_holder(holder)?;
        self.index.unpin(None, holder)
    }

    pub fn pins_of(&self, artifact: &str) -> Result<Vec<String>, CoreError> {
        self.index.pinned(artifact)
    }

    pub fn status(&self) -> Result<Status, CoreError> {
        let (entries, bytes, pinned) = self.index.usage()?;
        // Every kind with an entry, by its full name: a pack's whether or not it is installed.
        let by_kind: BTreeMap<String, u64> = self.index.count_by_kind()?.into_iter().collect();
        Ok(Status {
            entries,
            bytes,
            cap_bytes: self.cap,
            pinned,
            by_kind,
        })
    }

    /// Sets the cap (`None`: 2 GiB) and evicts down to it.
    pub fn set_cap(&mut self, cap: Option<u64>) -> Result<GcResult, CoreError> {
        self.cap = cap.unwrap_or(DEFAULT_CAP);
        self.evict(self.cap, None)
    }

    /// Evicts down to `target` bytes (at most the cap; the cap without one).
    pub fn gc(&mut self, target: Option<u64>) -> Result<GcResult, CoreError> {
        let target = target.map_or(self.cap, |t| t.min(self.cap));
        self.evict(target, None)
    }

    /// Unpinned entries, least recently used first, until at most `target` bytes are held;
    /// `keep` is never evicted (the entry a commit has just put in place). An artifact that
    /// cannot be removed now (Windows: a file still open) stays for the next pass.
    pub(super) fn evict(&mut self, target: u64, keep: Option<&str>) -> Result<GcResult, CoreError> {
        let (_, mut bytes, _) = self.index.usage()?;
        let mut out = GcResult::default();
        if bytes > target {
            for row in self.index.eviction_order()? {
                if bytes <= target {
                    break;
                }
                if Some(row.artifact.as_str()) == keep {
                    continue;
                }
                if let Ok(r) = ArtifactRef::parse(&row.artifact) {
                    // The artifact first: a crash after it leaves a row without a file (dropped
                    // at the next open) and a lone meta (deleted by the adoption).
                    if remove_any(&self.file_of(&r)).is_err() {
                        continue;
                    }
                    let _ = remove_any(&self.meta_of(&r));
                }
                self.index.delete(&row.artifact)?;
                bytes = bytes.saturating_sub(row.bytes);
                out.evicted += 1;
                out.freed_bytes += row.bytes;
            }
        }
        out.bytes = bytes;
        Ok(out)
    }
}
