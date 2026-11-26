//! MP4/MOV/M4A audio through `fin-container`'s demuxer (its limits, its first audio track, the
//! only one it reads): samples in decode order with their composition time, and the track's
//! `AudioTrackInfo` (priming and padding from the edit list, Opus pre-skip) with what the track
//! presents (`fin-container`'s `AudioRun`s, which the reader trims to and pads with silence).

use std::io::{Read, Seek};

use fin_container::{AudioRun, CodecConfig, Demuxer, Limits, ParsedFile, TrackRef};
use fin_core::CoreError;
use fin_media::AudioTrackInfo;
use serde_json::json;

/// What [`open`] gives.
pub(crate) type Opened = (
    Box<dyn Packets>,
    AudioTrackInfo,
    CodecConfig,
    Vec<AudioRun>,
    u64,
    u64,
    ParsedFile,
);

/// Packets of one track, in decode order.
pub(crate) trait Packets: Send {
    /// The next packet into `buf`, with its pts in the track's timescale; `None` at the end.
    fn next(&mut self, buf: &mut Vec<u8>) -> Result<Option<i64>, CoreError>;
}

struct Track<R: Read + Seek> {
    demux: Demuxer<R>,
    track: TrackRef,
    next: u32,
}

impl<R: Read + Seek + Send> Packets for Track<R> {
    fn next(&mut self, buf: &mut Vec<u8>) -> Result<Option<i64>, CoreError> {
        let Some(a) = self.demux.audio() else {
            return Ok(None);
        };
        let Some(s) = a.sample(self.next as usize) else {
            return Ok(None);
        };
        self.demux.read_sample(self.track, self.next, buf)?;
        self.next += 1;
        Ok(Some(s.cts))
    }
}

/// The first audio track of an MP4 file: its packets, its info, its configuration record, its
/// runs, the frames it presents (its runs and the silence around them), the PCM samples its
/// packets hold (the sum of their durations in media ticks, times the sample rate over the media
/// timescale, rounded down, as `fin-container` converts priming and padding, so the three are in
/// the same unit) and the parsed file, which [`reopen`] reads another handle with.
pub(crate) fn open<R: Read + Seek + Send + 'static>(
    r: R,
    limits: &Limits,
) -> Result<Opened, CoreError> {
    // The audio track alone (#224): a source's video reader holds its video table.
    opened(Demuxer::open_audio(r, limits)?)
}

/// [`open`] of another handle `r` on the file `parsed` was read from (#788): its tables are
/// shared, not parsed again.
pub(crate) fn reopen<R: Read + Seek + Send + 'static>(
    r: R,
    parsed: &ParsedFile,
) -> Result<Opened, CoreError> {
    opened(parsed.demuxer(r))
}

fn opened<R: Read + Seek + Send + 'static>(demux: Demuxer<R>) -> Result<Opened, CoreError> {
    let (Some(info), Some(track)) = (demux.info().audio.clone(), demux.audio()) else {
        return Err(fin_container::error::invalid(
            "the file has no audio track",
            json!({ "reason": "noAudioTrack" }),
        ));
    };
    let ticks: u64 = (0..track.sample_count())
        .filter_map(|i| track.sample(i))
        .map(|s| s.duration as u64)
        .sum();
    let total = (ticks as u128 * info.sample_rate as u128 / track.timescale.max(1) as u128)
        .min(u64::MAX as u128) as u64;
    let (runs, presented) = (track.runs().to_vec(), track.presented());
    let (track, config) = (track.track, track.config.clone());
    let parsed = demux.parsed();
    Ok((
        Box::new(Track {
            demux,
            track,
            next: 0,
        }),
        info,
        config,
        runs,
        presented,
        total,
        parsed,
    ))
}
