//! The codec traits every backend implements (spec §6.1, §13.5).

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use fin_core::CoreError;

use crate::frame::{DecodedFrame, EncodedPacket, RawFrame};
use fin_container::CodecConfig;

/// Which backend did the work (`dav1d`, `svt-av1`, later `videotoolbox`, `mf`, …).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BackendId(pub &'static str);

pub trait VideoDecoder: Send {
    /// One packet (an AV1 temporal unit) with the pts to give its frame.
    fn send(&mut self, data: &[u8], pts: i64) -> Result<(), CoreError>;
    /// [`Self::send`] with the container's sync flag: a hardware decoder's session
    /// ([`crate::DecoderSession`], 6B-2 Decision 9) keeps the packets since the last sync
    /// sample to replay them into a fallback after a hang. Every other decoder ignores it.
    fn send_sync(&mut self, data: &[u8], pts: i64, sync: bool) -> Result<(), CoreError> {
        let _ = sync;
        self.send(data, pts)
    }
    /// The next decoded frame in presentation order, if one is ready. A decoder may hold
    /// several frames in flight: `None` asks for the next packet, until `finish`.
    fn receive(&mut self) -> Result<Option<DecodedFrame>, CoreError>;
    /// Ends the stream (until the next `flush` or `send`): `receive` then gives every frame
    /// still buffered, waiting for those in flight, and `None` once none is left.
    fn finish(&mut self) -> Result<(), CoreError>;
    /// Drops every buffered packet and frame (a seek).
    fn flush(&mut self) -> Result<(), CoreError>;
    fn backend(&self) -> BackendId;
    /// The LUID of the adapter a hardware-accelerated session decodes on (Media Foundation's
    /// D3D11 device; plan 6B-1 Task 6), when it has one. Never recorded (it changes per boot).
    fn device_luid(&self) -> Option<u64> {
        None
    }
    /// The typed `Restart` of a hardware decoder's session (6B-2 Decision 9): after a hang
    /// past its replay buffer's caps, the session moved to another decoder and the caller
    /// sends again from the sync sample of this pts ([`crate::FrameReader`] re-seeks). Taken
    /// once; `None` from every other decoder.
    fn take_restart(&mut self) -> Option<i64> {
        None
    }
    /// Opts in to a cancel: once `token` is set, a wait on a hardware decoder's session thread
    /// ends with `JOB_CANCELLED` within milliseconds (spec §13.5: within 2 s). Decoders that
    /// run on the caller's thread ignore it.
    fn set_cancel(&mut self, token: Arc<AtomicBool>) {
        let _ = token;
    }
}

pub trait VideoEncoder: Send {
    fn send(&mut self, frame: &RawFrame, pts: i64, force_key: bool) -> Result<(), CoreError>;
    fn receive(&mut self) -> Result<Option<EncodedPacket>, CoreError>;
    /// Ends the stream: every remaining packet becomes available from `receive`.
    fn finish(&mut self) -> Result<(), CoreError>;
    /// The configuration record for the container (`av1C`).
    fn config(&self) -> CodecConfig;
    /// Whether this session encodes on hardware, when the encoder can tell (VideoToolbox asked
    /// for hardware may still give a software session); `None` leaves it to the backend's
    /// `EncoderBackend::hw`.
    fn hardware(&self) -> Option<bool> {
        None
    }
}
