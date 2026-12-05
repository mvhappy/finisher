//! AudioToolbox's AAC decoder on a thread of its own (#1114).
//!
//! The decoder's output depends on where the caller's stack is: at one 64-byte phase of the
//! stack pointer it rounds differently. On an iPhone clip, 631,833 of 752,000 samples moved by
//! at most 1.5e-8. So one stream decoded from two call sites (an export's two mixing passes,
//! which must hear the same samples) or from builds that lay their frames out differently gave
//! different samples. Here the decoder is made and driven on a thread that does nothing else,
//! always through the same calls, so the converter is always called at the same stack depth.
//! The decode is then the same for every caller. Each command waits for its answer: the
//! decoder behaves exactly as when it ran on the caller's thread, errors included.

use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;

use fin_core::CoreError;
use serde_json::json;

use crate::audio::traits::{AudioDecoder, DecodedAudio};
use crate::traits::BackendId;

enum Command {
    Send(Vec<u8>, i64),
    Finish,
    Flush,
}

/// What a command answers: the frames it made ready, in order.
type Answer = Result<Vec<DecodedAudio>, CoreError>;

/// A decoder that lives on its own thread (module docs).
pub(super) struct OnThread {
    backend: BackendId,
    commands: Option<Sender<Command>>,
    answers: Receiver<Answer>,
    ready: VecDeque<DecodedAudio>,
    thread: Option<JoinHandle<()>>,
}

/// The thread ended without answering: it panicked.
fn gone(backend: BackendId) -> CoreError {
    CoreError::new(
        "DECODE_FAILED",
        format!("the {} decoder's thread ended", backend.0),
    )
    .with_details(json!({ "backend": backend.0 }))
}

/// Everything `d` has ready.
fn drain<D: AudioDecoder>(d: &mut D) -> Answer {
    let mut out = Vec::new();
    while let Some(a) = d.receive()? {
        out.push(a);
    }
    Ok(out)
}

/// The thread's whole life: make the decoder, then run each command as it comes. Every call
/// into the decoder is made from here, so always at the same depth of this thread's stack.
fn serve<D: AudioDecoder>(
    open: impl FnOnce() -> Result<D, CoreError>,
    commands: &Receiver<Command>,
    answers: &Sender<Answer>,
) {
    let mut d = match open() {
        Ok(d) => d,
        Err(e) => {
            let _ = answers.send(Err(e));
            return;
        }
    };
    if answers.send(Ok(Vec::new())).is_err() {
        return;
    }
    while let Ok(c) = commands.recv() {
        let answer = match c {
            Command::Send(packet, pts) => d.send(&packet, pts).and_then(|()| drain(&mut d)),
            Command::Finish => d.finish().and_then(|()| drain(&mut d)),
            Command::Flush => d.flush().map(|()| Vec::new()),
        };
        if answers.send(answer).is_err() {
            return;
        }
    }
}

impl OnThread {
    /// The decoder `open` makes, made and driven on a new thread; `open`'s error is answered
    /// as it is.
    pub(super) fn open<D: AudioDecoder + 'static>(
        backend: BackendId,
        open: impl FnOnce() -> Result<D, CoreError> + Send + 'static,
    ) -> Result<OnThread, CoreError> {
        let (commands, inbox) = channel();
        let (outbox, answers) = channel();
        let thread = std::thread::Builder::new()
            .name(format!("{}-decode", backend.0))
            .spawn(move || serve(open, &inbox, &outbox))
            .map_err(|e| {
                CoreError::new(
                    "DECODE_FAILED",
                    format!("could not start the {} decoder's thread", backend.0),
                )
                .with_details(json!({ "backend": backend.0, "detail": e.to_string() }))
            })?;
        let mut t = OnThread {
            backend,
            commands: Some(commands),
            answers,
            ready: VecDeque::new(),
            thread: Some(thread),
        };
        // The decoder opened, or its error.
        t.answer()?;
        Ok(t)
    }

    /// The thread's answer to the last command; its frames join the ready ones.
    fn answer(&mut self) -> Result<(), CoreError> {
        let frames = self.answers.recv().map_err(|_| gone(self.backend))??;
        self.ready.extend(frames);
        Ok(())
    }

    fn ask(&mut self, c: Command) -> Result<(), CoreError> {
        let sent = self.commands.as_ref().map(|s| s.send(c));
        if !matches!(sent, Some(Ok(()))) {
            return Err(gone(self.backend));
        }
        self.answer()
    }
}

impl AudioDecoder for OnThread {
    fn send(&mut self, packet: &[u8], pts: i64) -> Result<(), CoreError> {
        self.ask(Command::Send(packet.to_vec(), pts))
    }

    fn receive(&mut self) -> Result<Option<DecodedAudio>, CoreError> {
        Ok(self.ready.pop_front())
    }

    fn finish(&mut self) -> Result<(), CoreError> {
        self.ask(Command::Finish)
    }

    fn flush(&mut self) -> Result<(), CoreError> {
        self.ready.clear();
        self.ask(Command::Flush)
    }

    fn backend(&self) -> BackendId {
        self.backend
    }
}

impl Drop for OnThread {
    fn drop(&mut self) {
        // Closing the channel ends the thread's loop; the decoder is disposed of there.
        self.commands = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
