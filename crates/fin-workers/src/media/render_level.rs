//! An H.264 export's level, measured at its mux and written into its file (6E Tasks 33 and
//! 35; owner decision 2026-11-28: an export signals the smallest H.264 level its stream fits,
//! measured after encoding, and fails only when no level up to 5.1 fits).
//!
//! - **Measured** ([`LevelTrack::sample`]): every H.264 export's and QA render's sample, whatever
//!   the encoder (Media Foundation's or VideoToolbox's), is measured as the mux writes it
//!   (`fin_codecs::fit::Measure`: each level's reference decoder and MinCR, from the level its
//!   record signals up), before it is written; one that no level up to 5.1 admits fails the
//!   export there. Each in-band SPS's `level_idc` is noted where it lies (its sample, its offset
//!   in it: `fin_codecs::fit::sps_levels`).
//! - **Written** ([`LevelTrack::write`]): before the file is finished, the level found is
//!   written over each in-band SPS's `level_idc` and into the `avcC` record (its
//!   `AVCLevelIndication` and its SPSs': `fin_codecs::fit::avcc_at_level`) that the `moov`
//!   carries; every other byte is the encoder's. A stream whose level cannot be written (a
//!   sample its NAL lengths do not walk, an SPS that cannot take the byte) fails `ENCODE_FAILED
//!   {reason: level, limit: record, unpatchable}` when the level must change.
//! - **Reported** ([`report_level`]): the report's `video.level` is the level written, with
//!   `LEVEL_RAISED {derived, written, limit}` when it is above the template's derived one.

use std::fs::File;

use fin_codecs::EncoderConfig;
use fin_codecs::fit::{self, Measure, Unpatchable};
use fin_container::{CodecConfig, Mp4Writer, TrackRef};
use fin_core::CoreError;
use fin_media::VideoCodec;
use fin_media::backend::{BackendEntry, EncodePurpose};
use fin_media::export::fit::{H264Level, level_raised_warning};
use serde_json::json;

/// The level an H.264 export's file signals, as its mux wrote it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LevelWritten {
    pub written: H264Level,
    /// The level the encoder's record signalled (the template's derived one).
    pub signalled: H264Level,
    /// The signalled level's limit the stream broke first (`hrd`, `minCr`); `None` when it fit.
    pub raised_by: Option<&'static str>,
}

/// An H.264 export's level as its samples are written (module docs).
#[derive(Debug)]
pub struct LevelTrack {
    measure: Measure,
    avcc: Vec<u8>,
    /// Each in-band SPS: its sample (decode order), the offset of its `level_idc` in it and the
    /// level it says.
    sps: Vec<(usize, u32, u8)>,
    /// The first sample whose SPSs could not be found or written, and why.
    unpatchable: Option<(usize, Unpatchable)>,
    samples: usize,
}

impl LevelTrack {
    /// The level track of an H.264 export's or QA render's stream of record `config`, whose
    /// decode times are in `timescale` ticks; `None` for anything else, an error for a record
    /// it cannot hold to a level.
    pub fn new(
        entry: &BackendEntry,
        cfg: &EncoderConfig,
        config: &CodecConfig,
        timescale: u32,
    ) -> Result<Option<LevelTrack>, CoreError> {
        let export = matches!(cfg.purpose, EncodePurpose::Export | EncodePurpose::QaRender);
        let (CodecConfig::Avc { avcc }, VideoCodec::H264, true) = (config, cfg.codec, export)
        else {
            return Ok(None);
        };
        let mbs = u64::from(cfg.size.width.div_ceil(16)) * u64::from(cfg.size.height.div_ceil(16));
        let measure = Measure::from_avcc(entry.name, avcc, mbs, u64::from(timescale))?;
        Ok(Some(LevelTrack {
            measure,
            avcc: avcc.clone(),
            sps: Vec::new(),
            unpatchable: None,
            samples: 0,
        }))
    }

    /// The next sample, at the mux's decode time `dts`, before it is written: `Err` when no
    /// level up to 5.1 admits the stream with it.
    pub fn sample(&mut self, dts: i64, data: &[u8]) -> Result<(), CoreError> {
        self.measure.sample(dts, data)?;
        match fit::sps_levels(data, self.measure.length()) {
            Ok(found) => {
                let at = self.samples;
                (self.sps).extend(found.into_iter().map(|(off, l)| (at, off as u32, l)));
            }
            Err(why) => {
                self.unpatchable.get_or_insert((self.samples, why));
            }
        }
        self.samples += 1;
        Ok(())
    }

    /// Writes the level found into the file `w` is writing, `track` its video track, before it
    /// is finished (module docs).
    pub fn write(
        self,
        w: &mut Mp4Writer<File>,
        track: TrackRef,
    ) -> Result<LevelWritten, CoreError> {
        let level = self.measure.level();
        let signalled = self.measure.signalled();
        let refuse = |why: Unpatchable, sample: Option<usize>| {
            unpatchable(self.measure.backend(), signalled, level, why, sample)
        };
        if level != signalled
            && let Some((sample, why)) = self.unpatchable
        {
            return Err(refuse(why, Some(sample)));
        }
        for &(sample, at, said) in &self.sps {
            if said != level.idc {
                w.patch(track, sample, at, &[level.idc])?;
            }
        }
        match fit::avcc_at_level(&self.avcc, level) {
            Ok(avcc) if avcc != self.avcc => w.replace_config(track, CodecConfig::Avc { avcc })?,
            Ok(_) => {}
            Err(why) if level != signalled => return Err(refuse(why, None)),
            Err(_) => {}
        }
        Ok(LevelWritten {
            written: level,
            signalled,
            raised_by: self.measure.raised_by(),
        })
    }
}

/// `ENCODE_FAILED {reason: level, limit: record, unpatchable}`: the stream fits `level` but its
/// file cannot be made to say so.
fn unpatchable(
    backend: &str,
    signalled: H264Level,
    level: H264Level,
    why: Unpatchable,
    sample: Option<usize>,
) -> CoreError {
    CoreError::new(
        "ENCODE_FAILED",
        format!(
            "the export's H.264 stream fits level {level}, not the {signalled} it signals, and \
             its level cannot be written ({})",
            why.name()
        ),
    )
    .with_details(json!({
        "backend": backend,
        "reason": "level",
        "level": signalled.to_string(),
        "fits": level.to_string(),
        "limit": "record",
        "unpatchable": why.name(),
        "sample": sample,
    }))
    .with_fix("export with `av1-web`")
}

/// The report's `video.level` and its warning: the level `written` when the mux wrote one (else
/// the template's `derived` level), and `LEVEL_RAISED` when it is above the derived one.
pub fn report_level(
    derived: Option<H264Level>,
    written: Option<&LevelWritten>,
) -> (Option<H264Level>, Option<CoreError>) {
    let Some(w) = written else {
        return (derived, None);
    };
    let warning = derived.and_then(|d| {
        // A record that signalled more than the template derived raised it itself.
        level_raised_warning(d, w.written, w.raised_by.unwrap_or("record"))
    });
    (Some(w.written), warning)
}
