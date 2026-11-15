//! A VideoToolbox session's life (plan 6B-1 Task 4): made from a format description, rebuilt
//! once when the OS tears it down (a GPU change, sleep), and the errors it answers, typed. The
//! status rules here (what counts as a lost session, how a status is reported) are shared with
//! the encoder (Task 5).

use fin_core::CoreError;
use serde_json::json;

use super::sys::{Decompressor, FormatDesc, INVALID_SESSION, MALFUNCTION, Output, Status};
use crate::traits::BackendId;

pub(crate) const BACKEND: BackendId = BackendId("videotoolbox");

/// `kVTCouldNotFindVideoDecoderErr`, `kVTVideoDecoderUnsupportedDataFormatErr`,
/// `kVTVideoDecoderNotAvailableNowErr`: no decoder for this stream here.
const NO_DECODER: [Status; 3] = [-12906, -12910, -12913];

/// The OS tore the session down: rebuild it (once).
pub(crate) fn lost(status: Status) -> bool {
    status == INVALID_SESSION || status == MALFUNCTION
}

/// `DECODE_FAILED {backend: videotoolbox, frame, status}`: `frame` counts the packets sent
/// since the last flush (decode order); the OS status is a number, never its string.
pub(crate) fn decode_failed(status: Status, frame: u64) -> CoreError {
    CoreError::new(
        "DECODE_FAILED",
        format!("VideoToolbox could not decode packet {frame}"),
    )
    .with_details(json!({ "backend": BACKEND.0, "frame": frame, "status": status }))
}

/// A session that could not be made: `CODEC_UNAVAILABLE` when the OS has no decoder for the
/// stream (the next candidate is tried), else `DECODE_FAILED`.
pub(crate) fn open_failed(status: Status, codec: &str) -> CoreError {
    if NO_DECODER.contains(&status) {
        return crate::registry::unavailable(codec, "decode").with_details(json!({
            "codec": codec, "direction": "decode", "backend": BACKEND.0, "status": status,
        }));
    }
    CoreError::new("DECODE_FAILED", "VideoToolbox could not start a decoder")
        .with_details(json!({ "backend": BACKEND.0, "status": status }))
}

/// A decompression session and what remaking it takes.
pub(crate) struct Session {
    desc: FormatDesc,
    pixel_format: u32,
    live: Decompressor,
    rebuilt: bool,
    hw: bool,
}

impl Session {
    pub(crate) fn open(desc: FormatDesc, pixel_format: u32) -> Result<Session, Status> {
        let live = Decompressor::new(&desc, pixel_format)?;
        let hw = live.hardware().unwrap_or(false);
        Ok(Session {
            desc,
            pixel_format,
            live,
            rebuilt: false,
            hw,
        })
    }

    /// Makes a new session in place of a lost one; only once in a decoder's life (a second
    /// loss is a failure, not a loop).
    pub(crate) fn rebuild(&mut self) -> Result<(), Status> {
        if self.rebuilt {
            return Err(INVALID_SESSION);
        }
        self.rebuilt = true;
        self.live = Decompressor::new(&self.desc, self.pixel_format)?;
        self.hw = self.live.hardware().unwrap_or(false);
        Ok(())
    }

    pub(crate) fn decode(&mut self, bytes: &[u8], tag: u64) -> Result<(), Status> {
        self.live.decode(&self.desc, bytes, tag)
    }

    pub(crate) fn finish(&mut self) -> Result<(), Status> {
        self.live.finish()
    }

    pub(crate) fn take(&self) -> Vec<Output> {
        self.live.take()
    }

    /// The session decodes on hardware (`UsingHardwareAcceleratedVideoDecoder`).
    pub(crate) fn hw(&self) -> bool {
        self.hw
    }

    /// Tears the live session down as the OS would (tests).
    #[cfg(feature = "testing")]
    pub(crate) fn invalidate(&self) {
        self.live.invalidate()
    }
}
