//! Step 2 of an observation (module docs of [`super`]) when `lease.json` holds no record:
//! missing, or the empty name a publish without hard links created before it moved its
//! record in ([`Seen::Placeholder`], `super::publish`).

use std::path::Path;
use std::time::Instant;

use super::super::claim;
use super::super::clock::unix_ms;
#[cfg(doc)]
use super::super::record::Seen;
use super::{Contender, Expected, Fingerprint, Verdict};
#[cfg(target_os = "linux")]
use crate::fsio;

impl Contender {
    /// Missing (`placeholder` false): free without claims, else held, aged by the newest
    /// claim. An empty `lease.json` (`placeholder`) is a publish that never completed (its
    /// acquirer crashed, or is still at it): held, aged by the newest of the claims and the
    /// file itself, even without claims (one hidden by Windows' readdir lag must not let us
    /// step on a publish in progress), and taken over like a missing record once stale.
    pub(super) fn no_record(
        &mut self,
        placeholder: bool,
        at: Instant,
        counts: bool,
        server_now: Option<i64>,
    ) -> Result<Verdict, String> {
        let claims = claim::list(&self.dir)
            .map_err(|e| format!("cannot list {}: {e}", self.dir.display()))?;
        let epochs = claims.iter().map(|c| c.epoch).collect();
        let (seen, expected, named_ms) = if placeholder {
            let ms = placeholder_ms(&self.record_path());
            (Fingerprint::Placeholder(epochs), Expected::Placeholder, ms)
        } else {
            (Fingerprint::Claims(epochs), Expected::Missing, None)
        };
        let Some(newest) = claims.last() else {
            if !placeholder {
                self.evidence = None;
                return Ok(Verdict::Free);
            }
            let age = server_now.zip(named_ms).map(|(n, m)| n - m);
            let holder = "unknown (lease.json is empty: a publish that never completed)";
            return Ok(self.judge(seen, at, counts, age, holder.to_string(), 0, expected));
        };
        let holder = claim::owner(&self.dir, newest.epoch).unwrap_or_else(|| "unknown".to_string());
        let newest_ms = match (newest.server_ms, named_ms) {
            (Some(c), Some(p)) => Some(c.max(p)),
            (c, p) => c.or(p),
        };
        let age = server_now.zip(newest_ms).map(|(n, m)| n - m);
        if holder == self.server_id {
            self.own_lost = self.own_claim_lost(newest.epoch);
        }
        Ok(self.judge(seen, at, counts, age, holder, newest.epoch, expected))
    }
}

/// The mtime of `lease.json` in server time, as a claim's ([`claim::ClaimFile::server_ms`]).
fn placeholder_ms(path: &Path) -> Option<i64> {
    let file = std::fs::File::open(path).ok()?;
    #[cfg(target_os = "linux")]
    let mtime = fsio::modified_on_server(&file).ok()?;
    #[cfg(not(target_os = "linux"))]
    let mtime = file.metadata().and_then(|m| m.modified()).ok()?;
    Some(unix_ms(mtime))
}
