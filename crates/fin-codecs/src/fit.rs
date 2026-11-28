//! Whether an H.264 stream fits the level it signals (6E Task 33; the judge's ruling of
//! 2026-11-28: an export never signals a level its stream violates). Media Foundation's rate
//! settings steer an encoder's peaks but do not bound them (measured: peak-constrained VBR and
//! CBR both passed the level on grain), so an export's stream is measured: its access units'
//! sizes and decode times, as the mux takes them, against the level's hypothetical reference
//! decoder (ITU-T H.264 Annex C, VBR), with no decode.
//!
//! - [`hrd`]: a coded picture buffer of `cpb` bits fills at `rate` bit/s from the start and is
//!   first read when full (after `cpb / rate`), then each access unit is removed at its decode
//!   time; an access unit not wholly in the buffer when removed is an [`Underflow`].
//! - [`min_cr`]: each access unit within the level's MinCR (H.264 (06/2026) A.3.1 c and d, A.3.3
//!   i and j: access unit 0 at most 384 · Max(PicSizeInMbs, fR · MaxMBPS) ÷ MinCR bytes, access
//!   unit n at most 384 · MaxMBPS · (tr(n) − tr(n − 1)) ÷ MinCR, fR 1 ÷ 172 for a frame and 1 ÷
//!   300 at level 6 and above), for the profiles it bounds (not High 10 or High 4:2:2).
//! - [`level_fit`]: the level's own decoder (Table A-1's MaxBR and MaxCPB in the profile's
//!   `cpbBrVclFactor` units, Table A-2: 1250 for High, 1000 for Main and Baseline;
//!   `fin_media::export::fit`), the smallest level at or above it whose decoder admits the
//!   stream, and the stream's worst second.
//!
//! Integer maths: a buffer's fill is kept in bits × `timescale`, so every removal time is exact.

use fin_core::CoreError;
use fin_media::export::fit::{H264Level, h264_levels, min_cr_applies};
use fin_media::jobs::Profile;
use serde_json::json;

/// What a stream is, for its level's limits: its profile (Table A-2's `cpbBrVclFactor`: the
/// units of MaxBR and MaxCPB), its frame in macroblocks, and the ticks a second of its decode
/// times.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shape {
    pub profile: Profile,
    pub frame_mbs: u64,
    pub timescale: u64,
}

/// One access unit as the mux takes it: its decode time in `timescale` ticks and its size in
/// bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccessUnit {
    pub dts: i64,
    pub bits: u64,
}

/// The first access unit that was not wholly in the buffer when it was removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Underflow {
    /// Its index in decode order.
    pub index: usize,
    pub bits: u64,
    /// What the buffer held when it was removed, in bits (rounded down).
    pub held: u64,
}

/// The first access unit larger than its level's MinCR allows (A.3.1 c and d, A.3.3 i and j).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Oversize {
    /// Its index in decode order.
    pub index: usize,
    pub bits: u64,
    /// The most it may hold, in bits (rounded down).
    pub limit: u64,
}

/// What a stream is to a level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LevelFit {
    /// The level's decoder admits the stream.
    pub fits: bool,
    /// The smallest level at or above the one asked whose decoder admits it; `None` when none
    /// does (past 6.2).
    pub smallest: Option<H264Level>,
    /// The most bits in any one second of decode time.
    pub worst_second: u64,
    /// Where the asked level's decoder first underflowed.
    pub underflow: Option<Underflow>,
    /// The first access unit past the asked level's MinCR limit.
    pub oversize: Option<Oversize>,
}

/// The access-unit size limits of `level`'s MinCR for `shape` (module docs): `Ok` when every
/// access unit is within them, or the profile has none.
pub fn min_cr(aus: &[AccessUnit], shape: Shape, level: H264Level) -> Result<(), Oversize> {
    if !min_cr_applies(shape.profile) {
        return Ok(());
    }
    let (Some(mbps), Some(cr)) = (level.max_mbps(), level.min_cr()) else {
        // A level the table does not know admits nothing.
        return Err(Oversize {
            index: 0,
            bits: aus.first().map_or(0, |a| a.bits),
            limit: 0,
        });
    };
    let (mbps, cr) = (u128::from(mbps), u128::from(cr));
    let (fr, ts) = (
        u128::from(level.fr_frames_per_second()),
        u128::from(shape.timescale.max(1)),
    );
    // Bits over a limit in bytes: `bits ≤ 8 · limit`, every side multiplied out so it is exact.
    for (index, a) in aus.iter().enumerate() {
        let bits = u128::from(a.bits);
        // Access unit 0: 384 · Max(PicSizeInMbs, fR · MaxMBPS) ÷ MinCR bytes (its removal is
        // its nominal one: the second term is 0); access unit n: 384 · MaxMBPS · Δt ÷ MinCR.
        let (num, den) = if index == 0 {
            (
                8 * 384 * (u128::from(shape.frame_mbs) * fr).max(mbps),
                cr * fr,
            )
        } else {
            let dt = u128::try_from(a.dts.saturating_sub(aus[index - 1].dts)).unwrap_or(0);
            (8 * 384 * mbps * dt, cr * ts)
        };
        if bits * den > num {
            let limit = u64::try_from(num / den).unwrap_or(u64::MAX);
            return Err(Oversize {
                index,
                bits: a.bits,
                limit,
            });
        }
    }
    Ok(())
}

/// The VBR reference decoder of `cpb` bits filling at `rate` bit/s over `aus` (decode order,
/// times in `timescale` ticks a second): the lowest fill after any removal, in bits, or the first
/// [`Underflow`].
pub fn hrd(aus: &[AccessUnit], timescale: u64, rate: u64, cpb: u64) -> Result<u64, Underflow> {
    let ts = u128::from(timescale.max(1));
    let full = u128::from(cpb) * ts;
    // Full at the first removal: it filled at `rate` for `cpb / rate` seconds.
    let (mut fill, mut low) = (full, full);
    let mut last = aus.first().map_or(0, |a| a.dts);
    for (index, a) in aus.iter().enumerate() {
        let elapsed = u128::try_from(a.dts.saturating_sub(last)).unwrap_or(0);
        last = a.dts;
        fill = fill.saturating_add(u128::from(rate) * elapsed).min(full);
        let need = u128::from(a.bits) * ts;
        if fill < need {
            let held = u64::try_from(fill / ts).unwrap_or(u64::MAX);
            return Err(Underflow {
                index,
                bits: a.bits,
                held,
            });
        }
        fill -= need;
        low = low.min(fill);
    }
    Ok(u64::try_from(low / ts).unwrap_or(u64::MAX))
}

/// The most bits of `aus` whose decode times fall within any one second.
pub fn worst_second(aus: &[AccessUnit], timescale: u64) -> u64 {
    let second = i64::try_from(timescale).unwrap_or(i64::MAX);
    let (mut start, mut sum, mut worst) = (0usize, 0u64, 0u64);
    for a in aus {
        sum += a.bits;
        while aus[start].dts.saturating_add(second) <= a.dts {
            sum -= aus[start].bits;
            start += 1;
        }
        worst = worst.max(sum);
    }
    worst
}

/// `aus` against `level`'s decoder and every level above it (module docs).
pub fn level_fit(aus: &[AccessUnit], shape: Shape, level: H264Level) -> LevelFit {
    let timescale = shape.timescale;
    let at = |l: H264Level| match (l.max_bitrate(shape.profile), l.max_cpb(shape.profile)) {
        (Some(rate), Some(cpb)) => hrd(aus, timescale, rate, cpb).map(|_| ()),
        // A level the table does not know admits nothing.
        _ => Err(Underflow {
            index: 0,
            bits: 0,
            held: 0,
        }),
    };
    let underflow = at(level).err();
    let oversize = min_cr(aus, shape, level).err();
    let smallest = h264_levels()
        .filter(|l| *l >= level)
        .find(|l| at(*l).is_ok() && min_cr(aus, shape, *l).is_ok());
    LevelFit {
        fits: underflow.is_none() && oversize.is_none(),
        smallest,
        worst_second: worst_second(aus, timescale),
        underflow,
        oversize,
    }
}

/// The H.264 profile a record's `profile_idc` names (Annex A): Baseline 66, Main 77 (Extended
/// 88 as Main: the same `cpbBrVclFactor`), High 100, High 10 110, High 4:2:2 122; High 4:4:4
/// (244) and CAVLC 4:4:4 Intra (44) as High 4:2:2 (factor 4000, no MinCR); anything else High.
pub fn h264_profile(profile_idc: u8) -> Profile {
    match profile_idc {
        66 => Profile::Baseline,
        77 | 88 => Profile::Main,
        110 => Profile::High10,
        122 | 244 | 44 => Profile::High422,
        _ => Profile::High,
    }
}

/// An H.264 export's stream as the mux writes it, held to the level its own `avcC` record
/// signals (review finding 2: every encoder's, Media Foundation's and VideoToolbox's alike).
///
/// What is counted is each whole sample as written, its 4-byte NAL lengths and any SEI
/// included, against the VCL `cpbBrVclFactor` limits: a little more than the VCL bits the level
/// holds, so the check errs on the side of refusing (review finding 3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Measure {
    level: H264Level,
    shape: Shape,
    aus: Vec<AccessUnit>,
}

impl Measure {
    /// The measure of a stream whose record is `avcc` (ISO/IEC 14496-15: `profile_idc` at byte 1,
    /// `level_idc` at byte 3), of frames of `frame_mbs` macroblocks, decode times in `timescale`
    /// ticks; `None` for a record too short to name them.
    pub fn from_avcc(avcc: &[u8], frame_mbs: u64, timescale: u64) -> Option<Measure> {
        let (&profile_idc, &level_idc) = (avcc.get(1)?, avcc.get(3)?);
        Some(Measure {
            level: H264Level { idc: level_idc },
            shape: Shape {
                profile: h264_profile(profile_idc),
                frame_mbs,
                timescale,
            },
            aus: Vec::new(),
        })
    }

    /// One sample written at `dts` of `bytes`.
    pub fn sample(&mut self, dts: i64, bytes: usize) {
        self.aus.push(AccessUnit {
            dts,
            bits: 8 * bytes as u64,
        });
    }

    /// `Ok` when the stream fits the level it signals, else [`level_error`].
    pub fn check(&self, backend: &str) -> Result<(), CoreError> {
        let f = level_fit(&self.aus, self.shape, self.level);
        if f.fits {
            return Ok(());
        }
        Err(level_error(backend, self.level, self.shape.profile, &f))
    }
}

/// `ENCODE_FAILED {reason: level}` for a stream that breaks the `level` it signals (6E Task 33;
/// the judge's ruling of 2026-11-28; failing is the interim until the owner decides whether
/// such a stream is re-signalled at the smallest level that fits): `level`, `fits` (that level,
/// or null past 6.2), `limit` (`hrd`: its reference decoder underflowed; `minCr`: an access unit
/// past its compression ratio), `accessUnit` (where) and `worstSecondBits`.
pub fn level_error(backend: &str, level: H264Level, profile: Profile, f: &LevelFit) -> CoreError {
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
        format!("the export's H.264 stream breaks level {level}, which it signals: {why}"),
    )
    .with_details(json!({
        "backend": backend,
        "reason": "level",
        "level": level.to_string(),
        "fits": f.smallest.map(|l| l.to_string()),
        "limit": limit,
        "accessUnit": at,
        "worstSecondBits": f.worst_second,
    }))
    .with_fix("export with `av1-web`, or at a lower bitrate or from less grainy footage")
}

#[cfg(test)]
mod tests {
    use super::*;

    const L40: H264Level = H264Level { idc: 40 };

    /// A High-profile stream of 30 fps ticks and a small frame.
    fn high() -> Shape {
        Shape {
            profile: Profile::High,
            frame_mbs: 99,
            timescale: 30,
        }
    }

    /// The social template's 1080 × 1920 frame (68 × 120 = 8,160 macroblocks), High.
    fn social() -> Shape {
        Shape {
            frame_mbs: 8_160,
            ..high()
        }
    }

    /// Review finding 1 (H.264 (06/2026) A.3.3 i): an oversized IDR followed by small P-frames
    /// is within High 4.0's decoder (7 Mbit in a 31.25 Mbit buffer) but past its MinCR: access
    /// unit 0 may hold 384 × Max(8,160, 245,760 ÷ 172) ÷ 4 = 783,360 bytes (6,266,880 bits).
    /// 4.1 (MinCR 2) admits it.
    #[test]
    fn an_oversized_idr_passes_the_hrd_but_breaks_min_cr() {
        let mut aus = steady(60, 50_000);
        aus[0].bits = 7_000_000;
        assert!(hrd(&aus, 30, 25_000_000, 31_250_000).is_ok());
        let f = level_fit(&aus, social(), L40);
        assert!(!f.fits && f.underflow.is_none(), "{f:?}");
        let o = f.oversize.unwrap();
        assert_eq!((o.index, o.bits, o.limit), (0, 7_000_000, 6_266_880));
        assert_eq!(f.smallest, Some(H264Level { idc: 41 }));
        // A later one: access unit n may hold 384 × 245,760 × (1 ÷ 30) ÷ 4 = 786,432 bytes.
        let mut aus = steady(60, 50_000);
        aus[30].bits = 7_000_000;
        let o = level_fit(&aus, social(), L40).oversize.unwrap();
        assert_eq!((o.index, o.limit), (30, 6_291_456));
        // High 10 has no MinCR limit (A.3.3 note 3).
        let high10 = Shape {
            profile: Profile::High10,
            ..social()
        };
        assert!(level_fit(&aus, high10, L40).fits);
    }

    /// Review finding 2: the mux's measure takes the level and the profile from the stream's own
    /// `avcC` record (`profile_idc` at byte 1, `level_idc` at byte 3), so a Main 4.0 record is
    /// held to Main's limits; its error names the limit broken and where.
    #[test]
    fn the_measure_reads_the_record() {
        assert_eq!(h264_profile(66), Profile::Baseline);
        assert_eq!(h264_profile(77), Profile::Main);
        assert_eq!(h264_profile(100), Profile::High);
        assert_eq!(h264_profile(110), Profile::High10);
        assert_eq!(h264_profile(122), Profile::High422);
        assert!(
            Measure::from_avcc(&[1, 100, 0], 99, 30).is_none(),
            "too short"
        );
        // 23 Mb/s for 15 s: High 4.0 admits it, Main 4.0 does not (the B2 stream).
        let measure = |profile_idc| {
            let mut m = Measure::from_avcc(&[1, profile_idc, 0, 40, 0xff], 99, 30).unwrap();
            for (i, a) in steady(450, 23_000_000 / 30).iter().enumerate() {
                m.sample(i as i64, (a.bits / 8) as usize);
            }
            m
        };
        assert!(measure(100).check("mf-ms").is_ok());
        let e = measure(77).check("mf-ms").unwrap_err();
        assert_eq!(e.code, "ENCODE_FAILED");
        assert_eq!(
            (
                &e.details["reason"],
                &e.details["level"],
                &e.details["fits"],
                &e.details["limit"]
            ),
            (&json!("level"), &json!("4.0"), &json!("4.1"), &json!("hrd"))
        );
        assert!(e.fix.unwrap().contains("av1-web"));
    }

    /// Review B2: the same stream, steady at 23 Mb/s for 15 s, against level 4.0 of two
    /// profiles: High's decoder (25 Mb/s through 31.25 Mbit, `cpbBrVclFactor` 1250) admits it,
    /// Main's (20 Mb/s through 25 Mbit, factor 1000) does not, so a Main export needs 4.1.
    #[test]
    fn main_and_high_at_the_same_level() {
        let stream = steady(450, 23_000_000 / 30);
        let main = Shape {
            profile: Profile::Main,
            ..high()
        };
        let f = level_fit(&stream, high(), L40);
        assert_eq!((f.fits, f.smallest), (true, Some(L40)), "High: {f:?}");
        let f = level_fit(&stream, main, L40);
        assert!(!f.fits, "Main: {f:?}");
        assert_eq!(f.smallest, Some(H264Level { idc: 41 }), "Main: {f:?}");
        let baseline = Shape {
            profile: Profile::Baseline,
            ..high()
        };
        assert_eq!(level_fit(&stream, baseline, L40), f, "Baseline as Main");
    }

    /// `n` access units of `bits` each at 30 fps (`timescale` 30: one tick a frame).
    fn steady(n: usize, bits: u64) -> Vec<AccessUnit> {
        (0..n)
            .map(|i| AccessUnit {
                dts: i as i64,
                bits,
            })
            .collect()
    }

    /// A stream at exactly the rate stays full; one a bit over it drains only as far as its
    /// excess, and never underflows within the buffer.
    #[test]
    fn a_stream_at_the_rate_fits() {
        // 24 Mb/s: 800 kbit a frame at 30 fps, exactly the arrival.
        let rate = 24_000_000;
        assert_eq!(
            hrd(&steady(300, rate / 30), 30, rate, 31_250_000),
            Ok(31_250_000 - rate / 30)
        );
        // 26 Mb/s against 25 for 10 s: 10 Mbit short, within the 31.25 Mbit buffer.
        let low = hrd(&steady(300, 26_000_000 / 30), 30, 25_000_000, 31_250_000).unwrap();
        assert!(low < 31_250_000 - 9_000_000, "{low}");
        let f = level_fit(&steady(300, rate / 30), high(), L40);
        assert_eq!((f.fits, f.smallest, f.underflow), (true, Some(L40), None));
        assert_eq!(f.worst_second, rate);
    }

    /// An access unit larger than the buffer underflows where it is removed; a stream that
    /// outruns the rate for long enough underflows once its excess passes the buffer.
    #[test]
    fn a_stream_past_the_buffer_underflows() {
        let mut aus = steady(30, 100_000);
        aus[10].bits = 40_000_000;
        let e = hrd(&aus, 30, 25_000_000, 31_250_000).unwrap_err();
        assert_eq!((e.index, e.bits), (10, 40_000_000));
        assert!(e.held <= 31_250_000, "{e:?}");
        // 30 Mb/s against 25: 5 Mbit a second short, so past 31.25 Mbit after about 6.25 s.
        let e = hrd(&steady(300, 1_000_000), 30, 25_000_000, 31_250_000).unwrap_err();
        assert!((180..200).contains(&e.index), "{e:?}");
    }

    /// The smallest level that admits a stream: 30 Mb/s for 10 s is past 4.0 (25 Mb/s, 31.25
    /// Mbit) and within 4.1 (62.5 Mb/s, 78.125 Mbit).
    #[test]
    fn the_smallest_level_that_fits() {
        let f = level_fit(&steady(300, 1_000_000), high(), L40);
        assert!(!f.fits);
        assert_eq!(f.smallest, Some(H264Level { idc: 41 }));
        assert_eq!(f.worst_second, 30_000_000);
        assert!(f.underflow.is_some());
        // Asked from 4.1, 4.1 itself.
        let f = level_fit(&steady(300, 1_000_000), high(), H264Level { idc: 41 });
        assert_eq!((f.fits, f.smallest), (true, Some(H264Level { idc: 41 })));
    }

    /// An access unit past every level's buffer (6.2's MaxCPB is 1 Gbit): no level fits.
    #[test]
    fn no_level_fits() {
        let mut aus = steady(30, 100_000);
        aus[3].bits = 2_000_000_000;
        let f = level_fit(&aus, high(), L40);
        assert_eq!((f.fits, f.smallest), (false, None));
        assert_eq!(f.underflow.map(|u| u.index), Some(3));
    }

    /// The worst second counts every access unit whose decode time is within a second of the
    /// first in the window, at any timescale.
    #[test]
    fn the_worst_second() {
        let mut aus = steady(90, 10);
        aus[40].bits = 1_000;
        // 30 of them in a window: 29 × 10 + 1,000.
        assert_eq!(worst_second(&aus, 30), 1_290);
        // The same times in 100 ns units.
        let hns: Vec<_> = (aus.iter())
            .map(|a| AccessUnit {
                dts: a.dts * 10_000_000 / 30,
                ..*a
            })
            .collect();
        assert_eq!(worst_second(&hns, 10_000_000), 1_290);
        assert_eq!(worst_second(&[], 30), 0);
    }
}
