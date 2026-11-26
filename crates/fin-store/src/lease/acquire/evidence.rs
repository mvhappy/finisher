//! Step 3 of an observation (module docs of [`super`]): the evidence of staleness a contender
//! keeps between attempts, and the judgement over it ([`judge`]). Shared by the project
//! contender ([`super::Contender`]) and the per-branch one (`super::super::branch`).

use std::time::Instant;

use super::super::Params;
use super::super::beat::Beat;
use super::super::record::{BranchRecord, LeaseRecord};

/// What is now in the folder, since when (monotonic) it has been seen unchanged, and since
/// when it has been seen stale.
#[derive(Debug)]
pub(in crate::lease) struct Evidence {
    pub(in crate::lease) seen: Fingerprint,
    pub(in crate::lease) first_seen: Instant,
    pub(in crate::lease) stale_since: Option<Instant>,
    pub(in crate::lease) last_at: Instant,
}

/// What a contender saw, compared between observations: any change starts the evidence over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::lease) enum Fingerprint {
    Record(LeaseRecord),
    Claims(Vec<u64>),
    Placeholder(Vec<u64>),
    /// A branch's record and the beat of the server it names, if any (spec 4 §4.9.3): a live
    /// holder's beat moves every 5 s, so this changes and the evidence starts over.
    Branch(BranchRecord, Option<Beat>),
    /// A branch's record whose server beats under another run (it restarted).
    DeadRun(BranchRecord, String),
    /// A branch's record and the raw bytes of its server's beat, which are not one valid beat
    /// of that server (torn, damaged, another server's): judged by the record's stamp like a
    /// missing beat, so only bytes seen unchanged for [`Params::min_unchanged`] count; a beat
    /// mid-rewrite changes them and starts the evidence over.
    BadBeat(BranchRecord, Vec<u8>),
}

/// What [`judge`] decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::lease) enum Judged {
    /// Not (yet) stale: `HELD`, or `STALE_UNCONFIRMED` while stale rounds are still short of
    /// the confirming gap or of the unchanged time (the refusal reason).
    Held(&'static str),
    /// Confirmed stale.
    Stale,
}

/// Step 3 of an observation: updates `slot` with this round (`seen` at `at`; `counts`: the
/// probe counted; `age`: server time since the holder's stamp, if known) and judges it.
///
/// Evidence is about what is in the folder now and recent: a change, or a gap of more than
/// 2 × stale-after since the last look, starts it over. A round that does not count changes
/// nothing but the time of the last look.
pub(in crate::lease) fn judge(
    slot: &mut Option<Evidence>,
    p: &Params,
    seen: Fingerprint,
    at: Instant,
    counts: bool,
    age: Option<i64>,
) -> Judged {
    let ev = observed(slot, p, seen, at);
    if !counts {
        // Undecided this round: keep what was seen before.
        return Judged::Held(if ev.stale_since.is_some() {
            "STALE_UNCONFIRMED"
        } else {
            "HELD"
        });
    }
    let stale_ms = i64::try_from(p.stale_after.as_millis()).unwrap_or(i64::MAX);
    if !age.is_some_and(|a| a > stale_ms) {
        ev.stale_since = None;
        return Judged::Held("HELD");
    }
    let since = *ev.stale_since.get_or_insert(at);
    if at.saturating_duration_since(since) >= p.confirm_gap
        && at.saturating_duration_since(ev.first_seen) >= p.min_unchanged
    {
        Judged::Stale
    } else {
        Judged::Held("STALE_UNCONFIRMED")
    }
}

/// A branch's record whose server beats under another run (`seen` is
/// [`Fingerprint::DeadRun`]; spec 4 §4.9.3 "Liveness"): its holder restarted and has the first
/// chance to re-take it, so it is held until this contender has seen the same record and
/// the same new run for [`Params::min_unchanged`] (self-fence + beat, 25 s) on its own
/// monotonic clock, and stale from then. No server time is involved: the beat is live.
pub(in crate::lease) fn judge_dead_run(
    slot: &mut Option<Evidence>,
    p: &Params,
    seen: Fingerprint,
    at: Instant,
) -> Judged {
    let ev = observed(slot, p, seen, at);
    if at.saturating_duration_since(ev.first_seen) >= p.min_unchanged {
        Judged::Stale
    } else {
        Judged::Held("STALE_UNCONFIRMED")
    }
}

/// `slot` after this round's look: kept while `seen` is unchanged and the last look recent
/// (2 × stale-after), else started over.
fn observed<'a>(
    slot: &'a mut Option<Evidence>,
    p: &Params,
    seen: Fingerprint,
    at: Instant,
) -> &'a mut Evidence {
    let ev = match slot.take() {
        Some(e)
            if e.seen == seen && at.saturating_duration_since(e.last_at) <= p.stale_after * 2 =>
        {
            Evidence { last_at: at, ..e }
        }
        _ => Evidence {
            seen,
            first_seen: at,
            stale_since: None,
            last_at: at,
        },
    };
    slot.insert(ev)
}
