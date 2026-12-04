//! Reading a process's output while watching its exit. EOF alone does not end a process's
//! output: a descendant, or a process that inherited a copy of its stdout write end (on Windows
//! any `std::process::Command` spawned while the end was inheritable), can hold the pipe open
//! after the process exits. So once the exit is seen, what is already buffered is read for at
//! most [`EXIT_GRACE`] and the output is then reported ended: an exit or a crash, never a
//! deadline timeout.

use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::time::{Duration, Instant};

/// How long output is still read after the process's exit was seen.
pub(crate) const EXIT_GRACE: Duration = Duration::from_millis(200);
/// How often the exit is checked while waiting.
const POLL: Duration = Duration::from_millis(10);

/// What [`next`] found.
#[derive(Debug, PartialEq)]
pub(crate) enum Next<T> {
    /// An item the reader queued.
    Item(T),
    /// The reader is gone, or the process exited and the grace has passed (or the deadline
    /// came after the exit).
    Ended,
    /// The deadline passed with the process running and nothing queued.
    TimedOut,
}

/// The next item from `rx` by `deadline`. `exited` is asked while waiting; the first time it
/// answers `true` its time is kept in `exit_seen`, which bounds every later call too.
pub(crate) fn next<T>(
    rx: &Receiver<T>,
    deadline: Instant,
    exit_seen: &mut Option<Instant>,
    mut exited: impl FnMut() -> bool,
) -> Next<T> {
    loop {
        match rx.try_recv() {
            Ok(item) => return Next::Item(item),
            Err(TryRecvError::Disconnected) => return Next::Ended,
            Err(TryRecvError::Empty) => {}
        }
        let now = Instant::now();
        if exit_seen.is_none() && exited() {
            *exit_seen = Some(now);
        }
        let grace_end = exit_seen.map(|t| t + EXIT_GRACE);
        if grace_end.is_some_and(|g| now >= g) {
            return Next::Ended;
        }
        if now >= deadline {
            return if exit_seen.is_some() {
                Next::Ended
            } else {
                Next::TimedOut
            };
        }
        let mut until = deadline.min(now + POLL);
        if let Some(g) = grace_end {
            until = until.min(g);
        }
        match rx.recv_timeout(until.saturating_duration_since(now)) {
            Ok(item) => return Next::Item(item),
            Err(RecvTimeoutError::Disconnected) => return Next::Ended,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    fn far() -> Instant {
        Instant::now() + Duration::from_secs(30)
    }

    /// The pipe stays open (the sender is held, as a descendant holds a write end) and the
    /// process exits: the output is reported ended within the grace, long before the deadline.
    #[test]
    fn an_exit_ends_output_a_held_pipe_keeps_open() {
        let (tx, rx) = mpsc::channel::<u32>();
        let t = Instant::now();
        let exits_at = t + Duration::from_millis(50);
        let mut seen = None;
        assert_eq!(
            next(&rx, far(), &mut seen, || Instant::now() >= exits_at),
            Next::Ended
        );
        let took = t.elapsed();
        assert!(took >= Duration::from_millis(50) + EXIT_GRACE, "{took:?}");
        assert!(took < Duration::from_secs(2), "{took:?}");
        drop(tx);
    }

    /// What was buffered at the exit is still delivered, then the end; a later call ends at
    /// once (the grace is counted from the first exit seen).
    #[test]
    fn buffered_items_are_delivered_after_the_exit() {
        let (tx, rx) = mpsc::channel();
        tx.send(1).unwrap();
        tx.send(2).unwrap();
        let mut seen = None;
        assert_eq!(next(&rx, far(), &mut seen, || true), Next::Item(1));
        assert_eq!(next(&rx, far(), &mut seen, || true), Next::Item(2));
        let late = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            tx.send(3).unwrap();
            tx
        });
        assert_eq!(next(&rx, far(), &mut seen, || true), Next::Item(3));
        let _tx = late.join().unwrap();
        assert_eq!(next(&rx, far(), &mut seen, || true), Next::Ended);
        let t = Instant::now();
        assert_eq!(next(&rx, far(), &mut seen, || true), Next::Ended);
        assert!(t.elapsed() < Duration::from_millis(50));
    }

    /// A running process with nothing to say times out at the deadline; one that exited by
    /// then has ended, even when the deadline comes before the grace does.
    #[test]
    fn the_deadline_times_out_only_a_running_process() {
        let (_tx, rx) = mpsc::channel::<u32>();
        let mut seen = None;
        let t = Instant::now();
        let deadline = t + Duration::from_millis(40);
        assert_eq!(next(&rx, deadline, &mut seen, || false), Next::TimedOut);
        assert!(t.elapsed() >= Duration::from_millis(40));
        assert!(seen.is_none());
        let deadline = Instant::now() + Duration::from_millis(20);
        assert_eq!(next(&rx, deadline, &mut seen, || true), Next::Ended);
    }

    /// A reader that is gone (EOF) ends the output at once, exit or not.
    #[test]
    fn a_gone_reader_ends_at_once() {
        let (tx, rx) = mpsc::channel::<u32>();
        drop(tx);
        let mut seen = None;
        assert_eq!(next(&rx, far(), &mut seen, || false), Next::Ended);
    }
}
