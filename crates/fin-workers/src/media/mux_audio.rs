//! The audio track muxed beside a video track (6B-1 Task 14's proxy pipeline; moved here
//! unchanged by 6E plan Task 11, Decision 13, so an export's encode thread interleaves the same
//! way): the packets, already encoded and spilled (`proxy_audio::AudioPackets`), are written in
//! order, each once the video has reached its start time, so the file interleaves the two by
//! time; the caller writes the rest after the last frame. A restarted video encode makes a new
//! [`AudioMux`] over the same packets, read again from the first.

use std::fs::File;

use fin_container::{Mp4Writer, TrackRef};
use fin_core::CoreError;
use serde_json::json;

use super::encode_pipeline::Track;
use super::proxy_audio::{AudioPackets, PacketReader};

/// The audio track being muxed beside the video: its packets and the next one due.
pub struct AudioMux<'a> {
    a: &'a AudioPackets,
    r: PacketReader<'a>,
    track: TrackRef,
    next: usize,
}

impl<'a> AudioMux<'a> {
    /// Adds `a`'s track to `w` (after the video track) and starts at its first packet.
    pub fn new(a: &'a AudioPackets, w: &mut Mp4Writer<File>) -> Result<AudioMux<'a>, CoreError> {
        Ok(AudioMux {
            a,
            r: a.reader()?,
            track: w.add_audio(a.track.clone())?,
            next: 0,
        })
    }

    /// Writes the packets that start before video frame `frames` (`frames × tick` in the video
    /// timescale), or all of them (`None`).
    pub fn up_to(
        &mut self,
        w: &mut Mp4Writer<File>,
        t: &Track,
        frames: Option<u64>,
    ) -> Result<(), CoreError> {
        let rate = self.a.track.sample_rate as u128;
        while self.next < self.a.len() {
            let start = self.next as u64 * self.a.frame as u64;
            // start / rate < frames × tick / timescale, exactly.
            if let Some(f) = frames
                && start as u128 * t.timescale as u128 >= f as u128 * t.tick as u128 * rate
            {
                break;
            }
            let at = i64::try_from(start).map_err(|_| {
                CoreError::new("ENCODE_FAILED", "the audio track's time overflows")
                    .with_details(json!({ "backend": "libopus" }))
            })?;
            let packet = self.r.next(self.next)?;
            w.write(self.track, packet, at, at, self.a.frame, true)?;
            self.next += 1;
        }
        Ok(())
    }
}
