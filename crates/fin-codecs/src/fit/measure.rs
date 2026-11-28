//! An H.264 export's stream held to the level its own `avcC` record signals as the mux writes it
//! (6E Task 33; review finding 2 of c172d230a: every encoder's, Media Foundation's and
//! VideoToolbox's alike), failing at the first sample that breaks it (review of e9887ebe5,
//! finding 2: an export past its level stops there instead of encoding to the end).
//!
//! What is counted is each access unit's NumBytesInNALunit summed over its NAL units (7.4.1, the
//! quantity of A.3.1 c and d): the sample's bytes less its length prefixes, SEI and parameter
//! sets included (review finding 4), against the VCL `cpbBrVclFactor` limits. That is a little
//! more than the VCL bits a Type I decoder holds, so the check errs on the side of refusing.

use fin_core::CoreError;
use fin_media::export::fit::H264Level;
use fin_media::jobs::Profile;
use serde_json::{Value, json};

use super::{AccessUnit, Hrd, LevelFit, MinCr, Oversize, Shape, h264_profile, level_fit, sps};

/// A stream's measure against the level its record signals ([`Self::from_avcc`]), fed each
/// sample as it is written ([`Self::sample`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Measure {
    backend: String,
    level: H264Level,
    shape: Shape,
    /// The bytes of each NAL unit's length prefix (`lengthSizeMinusOne` + 1).
    length: usize,
    hrd: Hrd,
    min_cr: MinCr,
    /// Every access unit so far, for the smallest level that fits once one breaks the level.
    aus: Vec<AccessUnit>,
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
        Ok(Measure {
            backend: backend.to_string(),
            level,
            shape,
            length: usize::from(lengths & 3) + 1,
            hrd: Hrd::new(timescale, rate, cpb),
            min_cr: MinCr::new(shape, level),
            aus: Vec::new(),
        })
    }

    /// The sample written at `dts` (length-prefixed NAL units): `Err` ([`level_error`]) when
    /// its access unit breaks the level, its MinCR or the level's reference decoder.
    pub fn sample(&mut self, dts: i64, sample: &[u8]) -> Result<(), CoreError> {
        let au = AccessUnit {
            dts,
            bits: 8 * nal_bytes(sample, self.length),
        };
        self.aus.push(au);
        let broke = self.hrd.push(au).is_err();
        if self.min_cr.push(au).is_ok() && !broke {
            return Ok(());
        }
        let f = level_fit(&self.aus, self.shape, self.level);
        Err(level_error(
            &self.backend,
            self.level,
            self.shape.profile,
            &f,
            self.aus.len(),
        ))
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

/// `ENCODE_FAILED {reason: level}` for a stream that breaks the `level` it signals (6E Task 33;
/// the judge's ruling of 2026-11-28; failing is the interim until the owner decides whether
/// such a stream is re-signalled at the smallest level that fits): `level`, `fits` (that level,
/// or null past 6.2; the stream measured up to the access unit that broke the level, where the
/// export stopped), `limit` (`hrd`: its reference decoder underflowed; `minCr`: an access unit
/// past its compression ratio), `accessUnit` (where), `worstSecondBits` and
/// `measuredAccessUnits` (the `measured` access units `f` covers; the message says so too).
pub fn level_error(
    backend: &str,
    level: H264Level,
    profile: Profile,
    f: &LevelFit,
    measured: usize,
) -> CoreError {
    let mbit = |bits: u64| bits as f64 / 1e6;
    let (limit, at, why) = match (f.underflow, f.oversize) {
        (Some(u), _) => (
            "hrd",
            u.index,
            format!(
                "its worst second holds {:.1} Mbit and level {level} reads {:.1} Mbit a second",
                mbit(f.worst_second),
                mbit(level.max_bitrate(profile).unwrap_or(0))
            ),
        ),
        (None, o) => {
            let o = o.unwrap_or(Oversize {
                index: 0,
                bits: 0,
                limit: 0,
            });
            (
                "minCr",
                o.index,
                format!(
                    "access unit {} holds {:.2} Mbit, past level {level}'s {:.2}",
                    o.index,
                    mbit(o.bits),
                    mbit(o.limit)
                ),
            )
        }
    };
    CoreError::new(
        "ENCODE_FAILED",
        format!(
            "the export's H.264 stream breaks level {level}, which it signals: {why} (measured \
             up to access unit {})",
            measured.saturating_sub(1)
        ),
    )
    .with_details(json!({
        "backend": backend,
        "reason": "level",
        "level": level.to_string(),
        "fits": f.smallest.map(|l| l.to_string()),
        "limit": limit,
        "accessUnit": at,
        "worstSecondBits": f.worst_second,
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
