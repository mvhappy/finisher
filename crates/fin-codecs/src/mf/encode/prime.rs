//! The primer of a hardware H.264 encoder MFT whose sequence header is not its stream's (6E Task
//! 33): Microsoft's AVC DX12 encoder (`mf-dx12`) gives one whose SPS lacks the VUI colour the
//! stream's carries, and AMD's on the RX 9070 XT (`mf-hw`, driver 32.0.32029) gives none once it
//! has a device of ours (both measured on Windows 11 build 26300). The record is then taken from
//! the stream itself, as VideoToolbox's is (`apple/encode.rs`): `open` encodes one grey picture
//! and drains it, the SPS and PPS in its access unit become the record and the packet is
//! dropped, and the first real picture is an IDR. Every later in-band set must equal the record
//! (the equality check in `take` is not loosened).
//!
//! The test hook ([`log_sets`]) keeps every in-band parameter set the stream carried after the
//! primer, so a test can hold the record against the stream's own sets byte for byte.

use std::sync::{Mutex, PoisonError};

use fin_core::CoreError;
use windows::Win32::Media::MediaFoundation::MFT_MESSAGE_COMMAND_DRAIN;

use super::super::avc;
use super::super::sys::{Event, Output};
use super::{MfEncoder, failed};

/// The in-band parameter sets seen while the hook is on (`None`: off).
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

/// Keeps `sets` in the log when it is on.
pub(super) fn logged(sets: &[Vec<u8>]) {
    if let Some(l) = LOG.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
        l.extend(sets.iter().cloned());
    }
}

impl MfEncoder {
    /// Encodes and drains one grey picture; its access unit's SPS and PPS become the record.
    /// `ENCODE_FAILED {reason: noConfig}` when it carried none.
    pub(super) fn prime(&mut self) -> Result<(), CoreError> {
        let name = self.name();
        let (w, h) = (self.width as usize, self.height as usize);
        let grey = vec![128u8; w * h + 2 * w.div_ceil(2) * h.div_ceil(2)];
        self.priming = true;
        self.feed(&grey, 0, true)
            .map_err(|hr| self.error("primer", hr))?;
        self.mft
            .message(MFT_MESSAGE_COMMAND_DRAIN)
            .map_err(|hr| failed(name, "primer", Some(hr)))?;
        if self.mft.is_async() {
            loop {
                self.stall_point();
                match self
                    .mft
                    .event(true)
                    .map_err(|hr| self.error("primer", hr))?
                {
                    Some(Event::DrainComplete) | None => break,
                    Some(Event::HaveOutput) => match self.mft.output(self.mf) {
                        Ok(Output::Sample(s)) => self.take(&s)?,
                        Ok(_) => {}
                        Err(hr) => return Err(failed(name, "primer", Some(hr))),
                    },
                    Some(Event::NeedInput) => self.need += 1,
                    Some(Event::Other(_)) => {}
                }
            }
        } else {
            self.pump(false).map_err(|hr| self.error("primer", hr))?;
        }
        self.priming = false;
        self.queue.clear();
        if self.sets.is_empty() {
            return Err(failed(name, "noConfig", None));
        }
        self.key_next = true;
        Ok(())
    }

    /// The primer's access unit (Annex B): its SPS and PPS are the record.
    pub(super) fn primed(&mut self, au: &[u8]) -> Result<(), CoreError> {
        let (sps, pps) = avc::parameter_sets(au);
        if self.sets.is_empty() && !sps.is_empty() && !pps.is_empty() {
            self.adopt(sps, pps)?;
        }
        Ok(())
    }
}
