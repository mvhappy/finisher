//! The primer of a hardware H.264 encoder MFT whose sequence header is not its stream's (6E Task
//! 33): Microsoft's AVC DX12 encoder (`mf-dx12`) gives one whose SPS lacks the VUI colour the
//! stream's carries, and AMD's on the RX 9070 XT (`mf-hw`, driver 32.0.32029) gives none once it
//! has a device of ours (both measured on Windows 11 build 26300). The record is then taken from
//! the stream itself, as VideoToolbox's is (`apple/encode.rs`): `open` encodes grey pictures
//! until one's access unit carries the SPS and PPS, which become the record, their packets are
//! dropped, and the first real picture is an IDR. (A drain after one primer picture never
//! completed on the DX12 encoder: measured, `ENCODER_HUNG`.) Every later in-band set must equal the record
//! (the equality check in `take` is not loosened).
//!
//! The test hook ([`log_sets`]) keeps every in-band parameter set the stream carried after the
//! primer, so a test can hold the record against the stream's own sets byte for byte.

#[cfg(feature = "testing")]
use std::sync::{Mutex, PoisonError};

use super::super::avc;
use super::{MfEncoder, failed};
use fin_core::CoreError;

/// The in-band parameter sets seen while the hook is on (`None`: off). Test builds only: a
/// production session takes no lock per packet (review finding 4).
#[cfg(feature = "testing")]
static LOG: Mutex<Option<Vec<Vec<u8>>>> = Mutex::new(None);

/// Starts (`true`) or stops the log of in-band parameter sets; stopping returns them, in
/// stream order.
#[cfg(feature = "testing")]
pub(crate) fn log_sets(on: bool) -> Vec<Vec<u8>> {
    let mut l = LOG.lock().unwrap_or_else(PoisonError::into_inner);
    let seen = l.take().unwrap_or_default();
    if on {
        *l = Some(Vec::new());
    }
    seen
}

/// Keeps `sets` in the log when it is on (test builds; nothing otherwise).
#[cfg(feature = "testing")]
pub(super) fn logged(sets: &[Vec<u8>]) {
    if let Some(l) = LOG.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
        l.extend(sets.iter().cloned());
    }
}

#[cfg(not(feature = "testing"))]
pub(super) fn logged(_sets: &[Vec<u8>]) {}

/// At most this many primer pictures before an MFT that has given no SPS and PPS is
/// `noConfig` (one is enough for the MFTs measured; a lookahead may hold a few).
const PRIMERS: i64 = 8;

impl MfEncoder {
    /// Encodes grey pictures until a packet carries the SPS and PPS, which become the record
    /// (`ENCODE_FAILED {reason: noConfig}` after [`PRIMERS`] without). No drain: every packet of
    /// a primer picture, one that comes out after the real pictures start included, is dropped
    /// by its picture number (`take`).
    pub(super) fn prime(&mut self) -> Result<(), CoreError> {
        let name = self.name();
        let (w, h) = (self.width as usize, self.height as usize);
        let grey = vec![128u8; w * h + 2 * w.div_ceil(2) * h.div_ceil(2)];
        while self.sets.is_empty() && self.primers < PRIMERS {
            self.primers += 1;
            self.feed(&grey, 0, true)
                .map_err(|hr| self.error("primer", hr))?;
        }
        self.queue.clear();
        if self.sets.is_empty() {
            return Err(failed(name, "noConfig", None));
        }
        self.key_next = true;
        Ok(())
    }

    /// A primer picture's access unit (Annex B): its SPS and PPS are the record when there is
    /// none yet; the packet itself is dropped.
    pub(super) fn primed(&mut self, au: &[u8]) -> Result<(), CoreError> {
        let (sps, pps) = avc::parameter_sets(au);
        if self.sets.is_empty() && !sps.is_empty() && !pps.is_empty() {
            self.adopt(sps, pps)?;
        }
        Ok(())
    }
}
