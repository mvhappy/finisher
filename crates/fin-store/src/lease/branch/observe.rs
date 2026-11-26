//! One observation of a branch's lease ([`BranchContender::observe`], module docs of
//! [`super`]): probe, read the record, the beat it names (or the claims beside no record), and
//! judge.

use std::io;
use std::path::Path;
use std::time::Instant;

use super::super::acquire::evidence::{self, Fingerprint, Judged};
use super::super::beat::{self, Beat};
use super::super::claim::{self, ClaimFile};
use super::super::clock::unix_ms;
use super::super::record::{self, BranchRecord, Seen};
use super::super::registry::{self, Mine};
use super::super::scheduler;
use super::super::{names, valid_server_id};
use super::{BranchContender, Expected, Verdict};
use crate::fsio;

/// What a read of the beat a record names found.
enum BeatSeen {
    Missing,
    Valid(Beat),
    /// Bytes that are not one valid beat of the server the record names: torn (a crash mid
    /// rewrite, or a rewrite in progress), damaged, or another server's. Judged like a missing
    /// beat once the same bytes have been seen unchanged long enough
    /// ([`Fingerprint::BadBeat`]): a beat being rewritten changes and starts the evidence over.
    Bad(Vec<u8>),
    /// The read failed (not "not found"): this round cannot tell.
    Unsure,
}

impl BranchContender {
    /// One observation. `Err`: the folder cannot be reached. `quiet`: a poll, which on a sync
    /// folder skips the probe while it could not change the verdict (as the project's,
    /// [`super::super::Contender`]: every probe write there is an upload).
    pub(super) fn observe(&mut self, quiet: bool) -> Result<Verdict, String> {
        self.own_lost = None;
        if !valid_server_id(&self.server_id) || !names::is_branch_id(&self.branch) {
            return Err(format!(
                "this server's id is not valid, or {:?} is not a branch id",
                self.branch
            ));
        }
        let (counts, server_now, at) = if quiet && self.probe_needless() {
            (false, None, self.clock.mono())
        } else {
            let probe = self.clock.probe().map_err(|e| {
                format!("cannot write the probe file in {}: {e}", self.dot.display())
            })?;
            let counts = probe.advanced && probe.sample.rtt <= self.params.max_rtt;
            if counts {
                self.counted = Some(probe.sample);
            }
            (
                counts,
                counts.then_some(probe.sample.server_ms),
                probe.sample.at,
            )
        };
        let unknown = |holder: String, expected| Verdict::Held {
            holder,
            epoch: 0,
            age: None,
            expected,
            why: "HELD",
        };
        let seen = match self.read_record() {
            Ok(s) => s,
            Err(e) => {
                self.evidence = None;
                return Ok(unknown(
                    format!("unknown (the branch's record is unreadable: {e})"),
                    None,
                ));
            }
        };
        let r = match seen {
            Seen::Missing => return self.no_record(false, at, counts, server_now),
            Seen::Placeholder => return self.no_record(true, at, counts, server_now),
            Seen::Corrupt(bytes) => {
                self.evidence = None;
                return Ok(unknown(
                    "unknown (the branch's record is damaged)".to_string(),
                    Some(Expected::Corrupt(bytes)),
                ));
            }
            Seen::Valid(r) => r,
        };
        if r.server_id == self.own && r.run == self.run {
            match registry::lookup(&self.key(), &r.server_id, r.epoch) {
                Mine::Live => {
                    self.evidence = None;
                    return Ok(Verdict::Held {
                        holder: r.holder.clone(),
                        epoch: r.epoch,
                        age: None,
                        expected: None,
                        why: "HELD",
                    });
                }
                Mine::Leftover => {
                    self.evidence = None;
                    return Ok(Verdict::Leftover(r));
                }
                // Not by this path: this process's lease of the folder at another path (moved
                // since), unless a table of ours still has it (as the project lease's server-data
                // lock decided, #32).
                Mine::Unknown
                    if !scheduler::held_anywhere(&self.own, &self.run, &self.branch, r.epoch) =>
                {
                    self.evidence = None;
                    return Ok(Verdict::Leftover(r));
                }
                Mine::Unknown => {}
            }
        }
        // The restart shortcut (module docs of `super`): our own record under another run while
        // this process holds `beat.lock`: that run's process is gone.
        if r.server_id == self.own && r.run != self.run && !r.released && self.shortcut {
            self.evidence = None;
            return Ok(Verdict::Leftover(r));
        }
        if r.released {
            self.evidence = None;
            let free = self.params.auto_takeover || r.server_id == self.own;
            return Ok(Verdict::Released { record: r, free });
        }
        let (holder, epoch) = (r.holder.clone(), r.epoch);
        let held = |why, age| Verdict::Held {
            holder: holder.clone(),
            epoch,
            age,
            expected: Some(Expected::Record(r.clone())),
            why,
        };
        let judged = match self.read_beat(&r.server_id) {
            // This round cannot tell; the evidence stands, and says how far it got.
            BeatSeen::Unsure => {
                let why = match &self.evidence {
                    Some(e) if e.stale_since.is_some() => "STALE_UNCONFIRMED",
                    _ => "HELD",
                };
                return Ok(held(why, None));
            }
            BeatSeen::Valid(b) if b.run != r.run => {
                let seen = Fingerprint::DeadRun(r.clone(), b.run);
                (
                    evidence::judge_dead_run(&mut self.evidence, &self.params, seen, at),
                    None,
                )
            }
            BeatSeen::Valid(b) => {
                let age = server_now.map(|n| n - b.probe_server_ms);
                let seen = Fingerprint::Branch(r.clone(), Some(b));
                let j = evidence::judge(&mut self.evidence, &self.params, seen, at, counts, age);
                (j, age)
            }
            BeatSeen::Missing => {
                let age = server_now.map(|n| n - r.stamp_server_ms);
                let seen = Fingerprint::Branch(r.clone(), None);
                let j = evidence::judge(&mut self.evidence, &self.params, seen, at, counts, age);
                (j, age)
            }
            BeatSeen::Bad(bytes) => {
                let age = server_now.map(|n| n - r.stamp_server_ms);
                let seen = Fingerprint::BadBeat(r.clone(), bytes);
                let j = evidence::judge(&mut self.evidence, &self.params, seen, at, counts, age);
                (j, age)
            }
        };
        Ok(match judged {
            (Judged::Stale, _) => Verdict::Stale {
                holder,
                epoch,
                expected: Expected::Record(r),
            },
            (Judged::Held(why), age) => held(why, age),
        })
    }

    /// On a sync folder, whether a poll's probe could change nothing: the record is another
    /// server's, live-looking, and what this contender judges it by has been seen unchanged
    /// for less than [`super::super::Params::min_unchanged`] (as the project's,
    /// `Contender::probe_needless`).
    fn probe_needless(&mut self) -> bool {
        if self.params.auto_takeover {
            return false;
        }
        let Ok(Seen::Valid(r)) = self.read_record() else {
            return false;
        };
        if r.server_id == self.own || r.released {
            return false;
        }
        let seen = match self.read_beat(&r.server_id) {
            BeatSeen::Valid(b) if b.run != r.run => Fingerprint::DeadRun(r, b.run),
            BeatSeen::Valid(b) => Fingerprint::Branch(r, Some(b)),
            BeatSeen::Missing => Fingerprint::Branch(r, None),
            BeatSeen::Bad(bytes) => Fingerprint::BadBeat(r, bytes),
            BeatSeen::Unsure => return false,
        };
        let now = self.clock.mono();
        !self.evidence.as_ref().is_some_and(|e| {
            e.seen == seen
                && now.saturating_duration_since(e.first_seen) >= self.params.min_unchanged
        })
    }

    /// No record (missing, or `placeholder`: an empty name a publish never completed): free
    /// without claims, else held by the newest claim, aged by its mtime (and the placeholder's),
    /// as the project's (`acquire::missing`).
    fn no_record(
        &mut self,
        placeholder: bool,
        at: Instant,
        counts: bool,
        server_now: Option<i64>,
    ) -> Result<Verdict, String> {
        let claims = self.list_claims()?;
        let epochs = claims.iter().map(|c| c.epoch).collect();
        let (seen, expected, named_ms) = if placeholder {
            let ms = mtime_ms(&self.record_path());
            (Fingerprint::Placeholder(epochs), Expected::Placeholder, ms)
        } else {
            (Fingerprint::Claims(epochs), Expected::Missing, None)
        };
        let (holder, epoch, newest_ms) = match claims.last() {
            None if !placeholder => {
                self.evidence = None;
                return Ok(Verdict::Free);
            }
            None => (
                "unknown (the branch's record is empty: a publish that never completed)".into(),
                0,
                named_ms,
            ),
            Some(newest) => (
                claim::owner_in(&self.dir, self.claims(), newest.epoch)
                    .unwrap_or_else(|| "unknown".to_string()),
                newest.epoch,
                match (newest.server_ms, named_ms) {
                    (Some(c), Some(p)) => Some(c.max(p)),
                    (c, p) => c.or(p),
                },
            ),
        };
        let age = server_now.zip(newest_ms).map(|(n, m)| n - m);
        if holder == self.own {
            self.own_lost = self.own_claim_lost(epoch);
        }
        Ok(
            match evidence::judge(&mut self.evidence, &self.params, seen, at, counts, age) {
                Judged::Stale => Verdict::Stale {
                    holder,
                    epoch,
                    expected,
                },
                Judged::Held(why) => Verdict::Held {
                    holder,
                    epoch,
                    age,
                    expected: Some(expected),
                    why,
                },
            },
        )
    }

    /// Our own newest claim at `epoch` beside a missing record: whether no lease of this server
    /// holds it (`acquire::own_lost`): this process held that epoch and lost it, or it holds
    /// `beat.lock` on local server data (the attempt joined its table), so no other process of
    /// this server data holds a lease. A lease of ours still running here keeps it held.
    fn own_claim_lost(&self, epoch: u64) -> Option<(u64, bool)> {
        let key = self.key();
        if registry::stopped_at(&key, epoch) {
            return Some((epoch, true));
        }
        if registry::live(&key) || !self.shortcut {
            return None;
        }
        Some((epoch, false))
    }

    /// The branch's claims; a `leases/` that does not exist yet has none.
    pub(super) fn list_claims(&self) -> Result<Vec<ClaimFile>, String> {
        match claim::list_in(&self.dir, self.claims()) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            other => other.map_err(|e| format!("cannot list {}: {e}", self.dir.display())),
        }
    }

    /// The branch's record, uncached (transient errors retried).
    pub(super) fn read_record(&self) -> io::Result<Seen<BranchRecord>> {
        let path = self.record_path();
        record::read_as(&|| fsio::read_uncached_once(&path), record::decode_branch)
    }

    /// The beat of the server whose device hash is `server` (a valid branch record's id
    /// always is one), uncached.
    fn read_beat(&self, server: &str) -> BeatSeen {
        if !names::is_device_hash(server) {
            return BeatSeen::Unsure;
        }
        match fsio::read_uncached_once(&self.dir.join(names::beat(server))) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => BeatSeen::Missing,
            Ok(bytes) => match beat::decode(&bytes) {
                Some(b) if b.server_id == server => BeatSeen::Valid(b),
                _ => BeatSeen::Bad(bytes),
            },
            Err(_) => BeatSeen::Unsure,
        }
    }

    /// This branch's key in this process's registry.
    pub(super) fn key(&self) -> registry::Key {
        registry::branch_key(&self.dot, Some(&self.branch), &self.own)
    }
}

/// The mtime of `path` in server time, as a claim's ([`ClaimFile::server_ms`]).
fn mtime_ms(path: &Path) -> Option<i64> {
    let file = std::fs::File::open(path).ok()?;
    #[cfg(target_os = "linux")]
    let mtime = fsio::modified_on_server(&file).ok()?;
    #[cfg(not(target_os = "linux"))]
    let mtime = file.metadata().and_then(|m| m.modified()).ok()?;
    Some(unix_ms(mtime))
}
