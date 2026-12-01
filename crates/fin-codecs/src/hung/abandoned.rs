//! A session given up as hung whose thread can still be asked about (the capability probe's
//! session count, #1018 review S2): the thread runs on, never joined, and drops the encoder
//! whenever its call returns; [`Abandoned::running`] tells, without waiting, whether it has.

use std::fmt;
use std::sync::mpsc::{Receiver, TryRecvError};

use super::{EncoderSession, Evt, Runner};

/// The event end of an abandoned session's thread ([`EncoderSession::abandon`]).
pub struct Abandoned(Receiver<Evt>);

impl fmt::Debug for Abandoned {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Abandoned")
    }
}

impl Abandoned {
    /// Whether the thread still holds the encoder: `serve` drops it before its event sender,
    /// so the channel disconnects only after. Never waits.
    pub fn running(&self) -> bool {
        loop {
            match self.0.try_recv() {
                Ok(_) => {}
                Err(TryRecvError::Empty) => return true,
                Err(TryRecvError::Disconnected) => return false,
            }
        }
    }
}

impl EncoderSession {
    /// Ends the session without waiting for its thread (a hung one): its commands end, so the
    /// thread drops the encoder once its call returns; the result tells when it has.
    pub(crate) fn abandon(self) -> Abandoned {
        let Runner { tx, rx, .. } = self.runner;
        drop(tx);
        Abandoned(rx)
    }
}
