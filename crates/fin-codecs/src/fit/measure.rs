//! An H.264 export's stream measured as the mux writes it (6E Task 33; review finding 2 of
//! c172d230a: every encoder's, Media Foundation's and VideoToolbox's alike), against every level
//! from the one its own `avcC` record signals up to [`H264_EXPORT_CEILING`] (6E Task 35, owner
//! decision 2026-11-28: an export signals the smallest level its stream fits). Each level keeps
//! its own reference decoder and MinCR limits, sample by sample; a level an access unit breaks
//! is dropped for good, so [`Measure::level`] is the smallest level every access unit so far
//! fits. The export fails at the sample that breaks the last one (review of e9887ebe5, finding
//! 2: it stops there instead of encoding to the end).
//!
//! What is counted is each access unit's NumBytesInNALunit summed over its NAL units (7.4.1, the
//! quantity of A.3.1 c and d): the sample's bytes less its length prefixes, SEI and parameter
//! sets included (review finding 4), against the VCL `cpbBrVclFactor` limits. That is a little
//! more than the VCL bits a Type I decoder holds, so the check errs on the side of refusing.

use fin_core::CoreError;
use fin_media::export::fit::{H264_EXPORT_CEILING, H264Level, h264_levels};
use serde_json::{Value, json};

use super::{AccessUnit, Hrd, MinCr, Oversize, Shape, Underflow, h264_profile, sps, worst_second};

/// A stream's measure from the level its record signals ([`Self::from_avcc`]), fed each sample
/// as it is written ([`Self::sample`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Measure {
    backend: String,
    /// The level the record signals.
    signalled: H264Level,
    shape: Shape,
    /// The bytes of each NAL unit's length prefix (`lengthSizeMinusOne` + 1).
    length: usize,
    /// The levels that still admit the stream, lowest first, from the signalled one to the
    /// ceiling (5.1, or the signalled level when it is higher).
    open: Vec<Candidate>,
    /// The signalled level's limit the stream broke first.
    raised_by: Option<&'static str>,
    /// Every access unit so far, for the worst second of a failure.
    aus: Vec<AccessUnit>,
}

/// One level and its limits, as the stream so far left them.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Candidate {
    level: H264Level,
    hrd: Hrd,
    min_cr: MinCr,
}

/// What an access unit broke at one level.
#[derive(Debug, Clone, Copy)]
enum Broke {
    Hrd(Underflow),
    MinCr(Oversize),
}

impl Broke {
    fn limit(self) -> &'static str {
        match self {
            Broke::Hrd(_) => "hrd",
            Broke::MinCr(_) => "minCr",
        }
    }
}

impl Candidate {
    /// The next access unit at this level: the reference decoder's underflow before MinCR.
    fn push(&mut self, au: AccessUnit) -> Result<(), Broke> {
        let underflow = self.hrd.push(au).err();
        let oversize = self.min_cr.push(au).err();
        match (underflow, oversize) {
            (Some(u), _) => Err(Broke::Hrd(u)),
            (None, Some(o)) => Err(Broke::MinCr(o)),
            (None, None) => Ok(()),
        }
    }
}

impl Measure {
    /// The measure of `backend`'s stream whose record is `avcc` (ISO/IEC 14496-15 §5.3.3.1:
    /// `profile_idc` at byte 1, `level_idc` at byte 3, the length size at byte 4, then the
    /// SPSs), of frames of `frame_mbs` macroblocks, decode times in `timescale` ticks.
    ///
    /// A record the check cannot hold the stream to is refused (`ENCODE_FAILED {reason: level}`):
    /// `limit: record` for one too short, with no SPS, an SPS it cannot read or a level H.264's
    /// Table A-1 has no row for; `limit: fields` for an SPS that may code fields
    /// (`frame_mbs_only_flag` 0: Finisher's exports are progressive; review finding 3).
    pub fn from_avcc(
        backend: &str,
        avcc: &[u8],
        frame_mbs: u64,
        timescale: u64,
    ) -> Result<Measure, CoreError> {
        let refuse = |limit, level: Option<u8>, why: &str| unmeasured(backend, limit, level, why);
        let (Some(&profile_idc), Some(&level_idc), Some(&lengths), Some(&count)) =
            (avcc.get(1), avcc.get(3), avcc.get(4), avcc.get(5))
        else {
            return Err(refuse("record", None, "its avcC record is too short"));
        };
        let level = H264Level { idc: level_idc };
        let profile = h264_profile(profile_idc);
        let (Some(rate), Some(cpb)) = (level.max_bitrate(profile), level.max_cpb(profile)) else {
            return Err(refuse(
                "record",
                Some(level_idc),
                "H.264 Table A-1 has no row for its level_idc",
            ));
        };
        let sps = (avcc.get(6..8))
            .map(|n| usize::from(u16::from_be_bytes([n[0], n[1]])))
            .and_then(|n| avcc.get(8..8 + n))
            .filter(|_| count & 0x1f > 0);
        match sps.and_then(sps::frame_mbs_only) {
            Some(true) => {}
            Some(false) => {
                return Err(refuse(
                    "fields",
                    Some(level_idc),
                    "its SPS may code fields (frame_mbs_only_flag 0), which the level check does not measure",
                ));
            }
            None => {
                return Err(refuse(
                    "record",
                    Some(level_idc),
                    "its avcC record has no SPS the level check can read",
                ));
            }
        }
        let shape = Shape {
            profile,
            frame_mbs,
            timescale,
        };
        let ceiling = level.max(H264_EXPORT_CEILING);
        let mut open = vec![Candidate {
            level,
            hrd: Hrd::new(timescale, rate, cpb),
            min_cr: MinCr::new(shape, level),
        }];
        for l in h264_levels().filter(|l| *l > level && *l <= ceiling) {
            if let (Some(rate), Some(cpb)) = (l.max_bitrate(profile), l.max_cpb(profile)) {
                open.push(Candidate {
                    level: l,
                    hrd: Hrd::new(timescale, rate, cpb),
                    min_cr: MinCr::new(shape, l),
                });
            }
        }
        Ok(Measure {
            backend: backend.to_string(),
            signalled: level,
            shape,
            length: usize::from(lengths & 3) + 1,
            open,
            raised_by: None,
            aus: Vec::new(),
        })
    }

    /// The smallest level every access unit so far fits (the signalled one when it fits).
    pub fn level(&self) -> H264Level {
        self.open.first().map_or(self.signalled, |c| c.level)
    }

    /// The level the record signals.
    pub fn signalled(&self) -> H264Level {
        self.signalled
    }

    /// The signalled level's limit the stream broke first (`hrd`, `minCr`); `None` while it fits.
    pub fn raised_by(&self) -> Option<&'static str> {
        self.raised_by
    }

    /// The bytes of each NAL unit's length prefix.
    pub fn length(&self) -> usize {
        self.length
    }

    /// The encoder's backend.
    pub fn backend(&self) -> &str {
        &self.backend
    }

    /// The sample written at `dts` (length-prefixed NAL units): every level that admits the
    /// stream with it stays; `Err` ([`past_ceiling`]) when none is left.
    pub fn sample(&mut self, dts: i64, sample: &[u8]) -> Result<(), CoreError> {
        let au = AccessUnit {
            dts,
            bits: 8 * nal_bytes(sample, self.length),
        };
        self.aus.push(au);
        let (mut last, signalled) = (None, self.signalled);
        let raised_by = &mut self.raised_by;
        self.open.retain_mut(|c| match c.push(au) {
            Ok(()) => true,
            Err(b) => {
                if c.level == signalled {
                    raised_by.get_or_insert(b.limit());
                }
                last = Some((c.level, b));
                false
            }
        });
        match (self.open.is_empty(), last) {
            (true, Some((last, broke))) => Err(past_ceiling(self, last, broke)),
            _ => Ok(()),
        }
    }
}

/// The sum of NumBytesInNALunit over the NAL units of `sample`, each after a big-endian length
/// of `length` bytes: the sample's bytes less its prefixes. A sample whose lengths do not walk
/// it exactly is counted whole (never less than its NAL units hold).
pub fn nal_bytes(sample: &[u8], length: usize) -> u64 {
    let whole = sample.len() as u64;
    let (mut at, mut sum) = (0usize, 0u64);
    while at < sample.len() {
        let Some(head) = sample.get(at..at + length) else {
            return whole;
        };
        let n = head.iter().fold(0usize, |a, &b| (a << 8) | usize::from(b));
        at += length;
        if n == 0 || n > sample.len() - at {
            return whole;
        }
        at += n;
        sum += n as u64;
    }
    sum
}

/// `ENCODE_FAILED {reason: level}` for a stream no level up to the ceiling admits (6E Task 35):
/// `level` (the one its record signals), `fits` null, `ceiling` (5.1, or the signalled level
/// when higher), `broke` (the level that broke last: MinCR does not rise with the level, so it
/// need not be the ceiling), `limit` (`hrd`: that level's reference decoder underflowed;
/// `minCr`: an access unit past its compression ratio), `accessUnit` (where),
/// `worstSecondBits` and `measuredAccessUnits` (the message says so too).
fn past_ceiling(m: &Measure, last: H264Level, broke: Broke) -> CoreError {
    let ceiling = m.signalled.max(H264_EXPORT_CEILING);
    let mbit = |bits: u64| bits as f64 / 1e6;
    let worst = worst_second(&m.aus, m.shape.timescale);
    let (at, why) = match broke {
        Broke::Hrd(u) => (
            u.index,
            format!(
                "its worst second holds {:.1} Mbit and level {last} reads {:.1} Mbit a second",
                mbit(worst),
                mbit(last.max_bitrate(m.shape.profile).unwrap_or(0))
            ),
        ),
        Broke::MinCr(o) => (
            o.index,
            format!(
                "access unit {} holds {:.2} Mbit, past level {last}'s {:.2}",
                o.index,
                mbit(o.bits),
                mbit(o.limit)
            ),
        ),
    };
    let measured = m.aus.len();
    CoreError::new(
        "ENCODE_FAILED",
        format!(
            "the export's H.264 stream fits no level up to {ceiling}, the highest an export \
             signals: {why} (measured up to access unit {})",
            measured.saturating_sub(1)
        ),
    )
    .with_details(json!({
        "backend": m.backend,
        "reason": "level",
        "level": m.signalled.to_string(),
        "fits": null,
        "ceiling": ceiling.to_string(),
        "broke": last.to_string(),
        "limit": broke.limit(),
        "accessUnit": at,
        "worstSecondBits": worst,
        "measuredAccessUnits": measured,
    }))
    .with_fix(FIX)
}

const FIX: &str = "export with `av1-web`, or at a lower bitrate or from less grainy footage";

/// `ENCODE_FAILED {reason: level, limit}` for a stream the check cannot hold to its level
/// ([`Measure::from_avcc`]): `level` the one signalled when the record names it; no `fits`.
fn unmeasured(backend: &str, limit: &str, level: Option<u8>, why: &str) -> CoreError {
    let level = level.map_or(Value::Null, |idc| json!(H264Level { idc }.to_string()));
    CoreError::new(
        "ENCODE_FAILED",
        format!("the export's H.264 stream cannot be held to its level: {why}"),
    )
    .with_details(json!({
        "backend": backend,
        "reason": "level",
        "level": level,
        "limit": limit,
    }))
    .with_fix("export with `av1-web`")
}

#[cfg(test)]
#[path = "measure_tests.rs"]
mod tests;
