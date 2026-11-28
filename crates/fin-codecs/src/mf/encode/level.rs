//! An export's measured level (6E Task 33; the judge's ruling of 2026-11-28: an export never
//! signals a level its stream violates). Media Foundation's peak-constrained VBR and CBR steer an
//! MFT's peaks but do not bound them (measured on grain), so a session that signals a level (an
//! export's or a QA render's VBR H.264, `codecapi::export_limits`) keeps each packet's size, in
//! decode order at the configured rate, and its end holds them to that level's reference decoder
//! (`fin_codecs::fit`). A stream that breaks it fails the session: `ENCODE_FAILED {reason:
//! level}` with the level signalled, the smallest level that fits (`fits`, `null` past 6.2) and
//! the worst second in bits, so the export writes and reports no file that claims the level.
//! Whether such a stream is re-signalled at the smallest level that fits instead is the owner's
//! open question; failing is the interim.

use fin_core::CoreError;
use fin_media::export::fit::H264Level;
use fin_media::jobs::Profile;
use serde_json::json;

use super::MfEncoder;
use crate::fit::{self, AccessUnit, LevelFit};

/// The level a session signals and the bits of each packet it gave, in decode order.
pub(super) struct Measured {
    level: H264Level,
    shape: fit::Shape,
    bits: Vec<u64>,
}

/// The stream `cfg` makes: its profile (High when none is named), its frame in macroblocks, a
/// tick of `1 / rate.num` s.
pub(super) fn shape(cfg: &crate::EncoderConfig) -> fit::Shape {
    fit::Shape {
        profile: cfg.profile.unwrap_or(Profile::High),
        frame_mbs: u64::from(cfg.size.width.div_ceil(16)) * u64::from(cfg.size.height.div_ceil(16)),
        timescale: u64::try_from(cfg.rate.num()).unwrap_or(1).max(1),
    }
}

impl Measured {
    pub(super) fn new(level_idc: u8, shape: fit::Shape) -> Measured {
        Measured {
            level: H264Level { idc: level_idc },
            shape,
            bits: Vec::new(),
        }
    }

    /// One packet of `bytes` (the access unit as the mux writes it).
    pub(super) fn packet(&mut self, bytes: usize) {
        self.bits.push(8 * bytes as u64);
    }
}

impl MfEncoder {
    /// The session's stream against the level it signals (module docs); `Ok` for a session that
    /// signals none.
    pub(super) fn check_level(&self) -> Result<(), CoreError> {
        let Some(m) = &self.measured else {
            return Ok(());
        };
        // Frame `i` is decoded at `i · den / num` seconds: ticks of `1 / num` s.
        let den = self.rate.1;
        let aus: Vec<AccessUnit> = (m.bits.iter().enumerate())
            .map(|(i, &bits)| AccessUnit {
                dts: i64::try_from(i as i128 * den).unwrap_or(i64::MAX),
                bits,
            })
            .collect();
        let f = fit::level_fit(&aus, m.shape, m.level);
        if f.fits {
            return Ok(());
        }
        Err(breaks(self.name(), m.level, m.shape.profile, &f))
    }
}

/// `ENCODE_FAILED {reason: level}` for a stream that breaks `level` (module docs).
pub(super) fn breaks(backend: &str, level: H264Level, profile: Profile, f: &LevelFit) -> CoreError {
    let mbit = |bits: u64| bits as f64 / 1e6;
    let peak = level.max_bitrate(profile).unwrap_or(0);
    CoreError::new(
        "ENCODE_FAILED",
        format!(
            "the export's H.264 stream breaks level {level}, which it signals: its worst second \
             holds {:.1} Mbit, and level {level} reads {:.1} Mbit a second",
            mbit(f.worst_second),
            mbit(peak)
        ),
    )
    .with_details(json!({
        "backend": backend,
        "reason": "level",
        "level": level.to_string(),
        "fits": f.smallest.map(|l| l.to_string()),
        "worstSecondBits": f.worst_second,
    }))
    .with_fix("export with `av1-web`, or at a lower bitrate or from less grainy footage")
}
