//! A session's thread: opens one candidate there and serves calls into it, one at a time, each
//! answered on a channel the session waits on under its deadline (6B-2 Decision 3a: the
//! decoder never leaves this thread; every exit drops it here).

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use fin_core::CoreError;

use super::{DecoderFactory, LocalDecoder, OpenLocal, OwnedConfig};
use crate::frame::DecodedFrame;
use crate::hung::cancel::wait;
use crate::traits::BackendId;

pub(super) enum Cmd {
    Send(Arc<[u8]>, i64),
    Receive,
    Finish,
    Flush,
}

pub(super) enum Reply {
    Opened(BackendId, Option<u64>),
    Done,
    Frame(Option<DecodedFrame>),
    Failed(CoreError),
}

/// Why a wait on the thread ended without its answer.
pub(super) enum Lost {
    /// The deadline passed: the thread is abandoned.
    Hung,
    /// The session's cancel was set.
    Cancelled,
    /// The thread ended (its decoder panicked).
    Gone,
}

pub(super) struct Runner {
    tx: Sender<Cmd>,
    rx: Receiver<Reply>,
    pub backend: BackendId,
    pub hw: bool,
    pub luid: Option<u64>,
}

fn serve(open: OpenLocal, cfg: Arc<OwnedConfig>, cmds: Receiver<Cmd>, replies: Sender<Reply>) {
    let mut dec: Box<dyn LocalDecoder> = match open(&cfg.view()) {
        Ok(d) => d,
        Err(e) => {
            let _ = replies.send(Reply::Failed(e));
            return;
        }
    };
    if replies
        .send(Reply::Opened(dec.backend(), dec.device_luid()))
        .is_err()
    {
        return;
    }
    for cmd in cmds {
        let r = match cmd {
            Cmd::Send(data, pts) => dec.send(&data, pts).map(|()| Reply::Done),
            Cmd::Receive => dec.receive().map(Reply::Frame),
            Cmd::Finish => dec.finish().map(|()| Reply::Done),
            Cmd::Flush => dec.flush().map(|()| Reply::Done),
        };
        if replies.send(r.unwrap_or_else(Reply::Failed)).is_err() {
            return;
        }
    }
}

/// How starting a candidate went.
pub(super) enum Start {
    Ready(Runner),
    Failed(CoreError),
    Lost(Lost),
}

impl Runner {
    pub fn start(
        f: DecoderFactory,
        cfg: &Arc<OwnedConfig>,
        deadline: Duration,
        cancel: Option<&AtomicBool>,
    ) -> Start {
        let (tx, cmds) = channel::<Cmd>();
        let (replies, rx) = channel::<Reply>();
        let (open, c) = (f.open, cfg.clone());
        let spawned = std::thread::Builder::new()
            .name("fin-decoder".into())
            .spawn(move || serve(open, c, cmds, replies));
        if spawned.is_err() {
            return Start::Failed(CoreError::new(
                "DECODE_FAILED",
                "could not start a decoder thread",
            ));
        }
        let mut r = Runner {
            tx,
            rx,
            backend: BackendId(f.backend),
            hw: f.hw,
            luid: None,
        };
        match r.answer(deadline, cancel) {
            Ok(Reply::Opened(backend, luid)) => {
                r.backend = backend;
                r.luid = luid;
                Start::Ready(r)
            }
            Ok(Reply::Failed(e)) => Start::Failed(e),
            Ok(_) | Err(Lost::Gone) => {
                Start::Failed(CoreError::new("DECODE_FAILED", "the decoder did not open"))
            }
            Err(lost) => Start::Lost(lost),
        }
    }

    fn answer(&self, deadline: Duration, cancel: Option<&AtomicBool>) -> Result<Reply, Lost> {
        match wait(&self.rx, deadline, cancel) {
            Ok(r) => Ok(r),
            Err(None) => Err(Lost::Cancelled),
            Err(Some(RecvTimeoutError::Timeout)) => Err(Lost::Hung),
            Err(Some(RecvTimeoutError::Disconnected)) => Err(Lost::Gone),
        }
    }

    /// One call, answered within `deadline`.
    pub fn call(
        &self,
        cmd: Cmd,
        deadline: Duration,
        cancel: Option<&AtomicBool>,
    ) -> Result<Reply, Lost> {
        self.tx.send(cmd).map_err(|_| Lost::Gone)?;
        self.answer(deadline, cancel)
    }
}
