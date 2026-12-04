//! Reading a process's output while watching its exit. EOF alone does not end a process's
//! output: a descendant can hold the pipe open after the process exits. So once the exit is
//! seen, output is read until the reader reaches EOF, for at most [`EXIT_GRACE`] while the
//! reader is still blocked, and the output is then reported ended: an exit or a crash, never a
//! deadline timeout.
//!
//! Both limits are checked on every call and before every item, queued ones included: a
//! process flooding its output cannot hold a caller past its deadline, nor a descendant hold it
//! past the grace. The deadline is a hard cutoff for the call, whether the process runs or has
//! exited: the clock is read again after the exit poll and after every receive, and once the
//! deadline has passed nothing more is delivered by that call. An item received across it is
//! kept ([`Drain`]'s one pending slot) and delivered first by the next call; whatever is queued
//! stays queued, in order, behind it. A deadline that comes after the exit reports the end
//! provisionally ([`Next::Exited`]). The grace is a cutoff in the same way: an item received
//! after it (the clock read after the receive) is not delivered while the reader is still
//! blocked; it is kept and the output reported ended. A reader that has finished has a finite
//! queue, so the grace does not cut it off: a later call drains it, a kept item first.

use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

/// How long output is still read after the process's exit was seen while the reader has not
/// finished: long enough for a descheduled reader thread to pass on a last line.
pub(crate) const EXIT_GRACE: Duration = Duration::from_millis(500);
/// How often the exit is checked while waiting.
const POLL: Duration = Duration::from_millis(10);

/// What [`Drain::next`] found.
#[derive(Debug, PartialEq)]
pub(crate) enum Next<T> {
    /// An item the reader queued.
    Item(T),
    /// The output has ended for good: the reader is gone, or the process exited and the grace
    /// passed with the reader still blocked (a descendant holds the pipe).
    Ended,
    /// The deadline came after the process exited, before its output ended (the reader had not
    /// finished, or its queue was not yet read): provisional, since a later call still reads what
    /// is queued or still to come.
    Exited,
    /// The deadline passed with the process running.
    TimedOut,
}

/// What one process's reading keeps between calls.
#[derive(Debug)]
pub(crate) struct Drain<T> {
    /// When the process's exit was first seen (the clock read right after the poll that saw
    /// it); it bounds every later call by [`EXIT_GRACE`].
    pub exit_seen: Option<Instant>,
    /// An item received after its call's deadline or after the grace, and whether it came after
    /// the grace: never delivered by that call, delivered first by the next (one received after
    /// the grace only once the reader has finished).
    pending: Option<(T, bool)>,
}

impl<T> Drain<T> {
    pub(crate) fn new() -> Drain<T> {
        Drain {
            exit_seen: None,
            pending: None,
        }
    }

    /// The next item from `rx` by `deadline`. `exited` is asked on every iteration until it
    /// first answers `true`. `reader_done` tells whether the reader has finished (its last item
    /// is queued or on its way).
    pub(crate) fn next(
        &mut self,
        rx: &Receiver<T>,
        deadline: Instant,
        exited: impl FnMut() -> bool,
        reader_done: impl Fn() -> bool,
    ) -> Next<T> {
        self.next_at(Instant::now, rx, deadline, exited, reader_done)
    }

    /// [`Drain::next`] reading the time from `clock` (tests: a receive that crosses the
    /// deadline, made deterministic).
    fn next_at(
        &mut self,
        mut clock: impl FnMut() -> Instant,
        rx: &Receiver<T>,
        deadline: Instant,
        mut exited: impl FnMut() -> bool,
        reader_done: impl Fn() -> bool,
    ) -> Next<T> {
        loop {
            if self.exit_seen.is_none() && exited() {
                self.exit_seen = Some(clock());
            }
            // Read after the exit poll, which can itself take a while.
            let now = clock();
            let done = reader_done();
            let grace_end = self.exit_seen.filter(|_| !done).map(|t| t + EXIT_GRACE);
            // A pending item received within the grace is delivered before the end, so it is
            // never lost to it; one received after the grace is past the end.
            let pending_in_grace = self.pending.as_ref().is_some_and(|(_, late)| !late);
            if !pending_in_grace && grace_end.is_some_and(|g| now >= g) {
                return Next::Ended;
            }
            if now >= deadline {
                // A hard cutoff: nothing is delivered past it, in either state.
                return if self.exit_seen.is_some() {
                    Next::Exited
                } else {
                    Next::TimedOut
                };
            }
            if let Some((item, _)) = self.pending.take() {
                return Next::Item(item);
            }
            let mut until = deadline.min(now + POLL);
            if let Some(g) = grace_end {
                until = until.min(g);
            }
            match rx.recv_timeout(until.saturating_duration_since(now)) {
                Ok(item) => {
                    let at = clock();
                    let late = grace_end.is_some_and(|g| at >= g);
                    if late || at >= deadline {
                        // Received across a cutoff: kept for the next call, ahead of the queue;
                        // the loop's top then answers the grace or the deadline.
                        self.pending = Some((item, late));
                        continue;
                    }
                    return Next::Item(item);
                }
                Err(RecvTimeoutError::Disconnected) => return Next::Ended,
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;

    use super::*;

    fn far() -> Instant {
        Instant::now() + Duration::from_secs(30)
    }

    fn not_done() -> bool {
        false
    }

    /// What `PluginProcess::recv` does with `next`: skips every item (as it skips `alive`)
    /// until something else comes.
    fn skip_items<T>(
        rx: &Receiver<T>,
        deadline: Instant,
        d: &mut Drain<T>,
        exited: impl Fn() -> bool,
    ) -> Next<T> {
        loop {
            match d.next(rx, deadline, &exited, not_done) {
                Next::Item(_) => {}
                other => return other,
            }
        }
    }

    /// A sender that queues items as fast as it can for up to 5 s (or until the receiver is
    /// gone), as a flooding process does.
    fn flood(stop: Arc<AtomicBool>) -> (Receiver<u32>, std::thread::JoinHandle<()>) {
        let (tx, rx) = mpsc::channel();
        let t = std::thread::spawn(move || {
            let until = Instant::now() + Duration::from_secs(5);
            while !stop.load(Ordering::Relaxed) && Instant::now() < until {
                if tx.send(0).is_err() {
                    return;
                }
            }
        });
        (rx, t)
    }

    /// The pipe stays open (the sender is held, as a descendant holds a write end) and the
    /// process exits: the output is reported ended within the grace, long before the deadline.
    #[test]
    fn an_exit_ends_output_a_held_pipe_keeps_open() {
        let (tx, rx) = mpsc::channel::<u32>();
        let t = Instant::now();
        let exits_at = t + Duration::from_millis(50);
        let mut d = Drain::new();
        assert_eq!(
            d.next(&rx, far(), || Instant::now() >= exits_at, not_done),
            Next::Ended
        );
        let took = t.elapsed();
        assert!(took >= Duration::from_millis(50) + EXIT_GRACE, "{took:?}");
        assert!(took < Duration::from_secs(3), "{took:?}");
        drop(tx);
    }

    /// What was buffered at the exit is still delivered, then the end; a later call ends at
    /// once (the grace is counted from the first exit seen).
    #[test]
    fn buffered_items_are_delivered_after_the_exit() {
        let (tx, rx) = mpsc::channel();
        tx.send(1).unwrap();
        tx.send(2).unwrap();
        let mut d = Drain::new();
        assert_eq!(d.next(&rx, far(), || true, not_done), Next::Item(1));
        assert_eq!(d.next(&rx, far(), || true, not_done), Next::Item(2));
        let late = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            tx.send(3).unwrap();
            tx
        });
        assert_eq!(d.next(&rx, far(), || true, not_done), Next::Item(3));
        let _tx = late.join().unwrap();
        assert_eq!(d.next(&rx, far(), || true, not_done), Next::Ended);
        let t = Instant::now();
        assert_eq!(d.next(&rx, far(), || true, not_done), Next::Ended);
        assert!(t.elapsed() < Duration::from_millis(50));
    }

    /// A reader descheduled for longer than the old 200 ms grace still delivers the line the
    /// process wrote before it exited.
    #[test]
    fn a_slow_readers_last_line_is_still_read() {
        let (tx, rx) = mpsc::channel();
        let slow = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            tx.send("result").unwrap();
            tx
        });
        let mut d = Drain::new();
        assert_eq!(d.next(&rx, far(), || true, not_done), Next::Item("result"));
        drop(slow.join().unwrap());
        assert_eq!(d.next(&rx, far(), || true, not_done), Next::Ended);
    }

    /// A finished reader is drained past the grace: only a reader still blocked is cut off.
    #[test]
    fn a_finished_reader_is_drained_past_the_grace() {
        let (tx, rx) = mpsc::channel();
        tx.send(1).unwrap();
        tx.send(2).unwrap();
        let long_ago = Instant::now().checked_sub(EXIT_GRACE * 4);
        let mut d = Drain::new();
        d.exit_seen = long_ago;
        assert!(
            d.exit_seen.is_some(),
            "the clock starts too late for this test"
        );
        assert_eq!(d.next(&rx, far(), || true, || true), Next::Item(1));
        assert_eq!(d.next(&rx, far(), || true, || true), Next::Item(2));
        drop(tx);
        assert_eq!(d.next(&rx, far(), || true, || true), Next::Ended);
        // A reader still blocked is cut off at once once the grace has passed.
        let (tx, rx) = mpsc::channel();
        tx.send(1).unwrap();
        let mut d = Drain::new();
        d.exit_seen = long_ago;
        assert_eq!(d.next(&rx, far(), || true, not_done), Next::Ended);
    }

    /// A running process with nothing to say times out at the deadline; one that exited by
    /// then is reported ended for now (`Exited`), and what its reader delivers later is still
    /// read, past the deadline too.
    #[test]
    fn the_deadline_times_out_only_a_running_process() {
        let (tx, rx) = mpsc::channel::<u32>();
        let mut d = Drain::new();
        let t = Instant::now();
        let deadline = t + Duration::from_millis(40);
        assert_eq!(d.next(&rx, deadline, || false, not_done), Next::TimedOut);
        assert!(t.elapsed() >= Duration::from_millis(40));
        assert!(d.exit_seen.is_none());
        let deadline = Instant::now() + Duration::from_millis(20);
        assert_eq!(d.next(&rx, deadline, || true, not_done), Next::Exited);
        tx.send(7).unwrap();
        assert_eq!(d.next(&rx, far(), || true, not_done), Next::Item(7));
        tx.send(8).unwrap();
        // Past the deadline the queued item is not delivered; a later call gets it.
        assert_eq!(d.next(&rx, Instant::now(), || true, not_done), Next::Exited);
        assert_eq!(d.next(&rx, far(), || true, not_done), Next::Item(8));
    }

    /// A reader that is gone (EOF) ends the output at once, exit or not.
    #[test]
    fn a_gone_reader_ends_at_once() {
        let (tx, rx) = mpsc::channel::<u32>();
        drop(tx);
        let mut d = Drain::new();
        assert_eq!(d.next(&rx, far(), || false, not_done), Next::Ended);
    }

    /// A running process flooding its output (as with `alive`) times out at the deadline: the
    /// queued items do not hold the caller past it.
    #[test]
    fn a_flood_does_not_extend_the_deadline() {
        let stop = Arc::new(AtomicBool::new(false));
        let (rx, sender) = flood(Arc::clone(&stop));
        let mut d = Drain::new();
        let t = Instant::now();
        let r = skip_items(&rx, t + Duration::from_millis(100), &mut d, || false);
        let took = t.elapsed();
        stop.store(true, Ordering::Relaxed);
        drop(rx);
        sender.join().unwrap();
        assert_eq!(r, Next::TimedOut);
        assert!(
            took < Duration::from_secs(1),
            "the flood held the caller {took:?}"
        );
    }

    /// A descendant flooding the output after the process exited does not hold the caller past
    /// the grace (the deadline is far).
    #[test]
    fn a_flood_after_the_exit_does_not_extend_the_grace() {
        let stop = Arc::new(AtomicBool::new(false));
        let (rx, sender) = flood(Arc::clone(&stop));
        let mut d = Drain::new();
        let t = Instant::now();
        let r = skip_items(&rx, far(), &mut d, || true);
        let took = t.elapsed();
        stop.store(true, Ordering::Relaxed);
        drop(rx);
        sender.join().unwrap();
        assert_eq!(r, Next::Ended);
        assert!(took >= EXIT_GRACE, "{took:?}");
        assert!(
            took < EXIT_GRACE + Duration::from_secs(1),
            "the flood held the caller {took:?}"
        );
    }

    /// The leader has exited and a descendant keeps the output busy: a deadline that passes
    /// returns at once (provisionally), not after the grace.
    #[test]
    fn an_exited_leaders_busy_descendant_does_not_extend_the_deadline() {
        let stop = Arc::new(AtomicBool::new(false));
        let (rx, sender) = flood(Arc::clone(&stop));
        let mut d = Drain::new();
        let t = Instant::now();
        let r = skip_items(&rx, t + Duration::from_millis(50), &mut d, || true);
        let took = t.elapsed();
        stop.store(true, Ordering::Relaxed);
        drop(rx);
        sender.join().unwrap();
        assert_eq!(r, Next::Exited);
        assert!(took < EXIT_GRACE, "the descendant held the caller {took:?}");
    }

    /// A finished reader with a large backlog past the deadline: the call returns at once, and
    /// the next call still gets every queued item, in order, then the end.
    #[test]
    fn a_finished_readers_backlog_waits_past_the_deadline() {
        let (tx, rx) = mpsc::channel();
        for i in 0..100_000u32 {
            tx.send(i).unwrap();
        }
        drop(tx);
        let mut d = Drain::new();
        let past = Instant::now();
        let t = Instant::now();
        assert_eq!(d.next(&rx, past, || true, || true), Next::Exited);
        assert!(t.elapsed() < Duration::from_millis(50), "{:?}", t.elapsed());
        for i in 0..100_000u32 {
            assert_eq!(d.next(&rx, far(), || true, || true), Next::Item(i));
        }
        assert_eq!(d.next(&rx, far(), || true, || true), Next::Ended);
    }

    /// Codex's repro: the exit poll itself crosses the deadline (5 ms, the poll takes 20 ms)
    /// with an item queued. The call answers the deadline, not the item, and the item is still
    /// delivered by the next call.
    #[test]
    fn an_exit_poll_that_crosses_the_deadline_delivers_nothing() {
        let (tx, rx) = mpsc::channel();
        tx.send(1u32).unwrap();
        let mut d = Drain::new();
        let deadline = Instant::now() + Duration::from_millis(5);
        let slow_exit = || {
            std::thread::sleep(Duration::from_millis(20));
            true
        };
        assert_eq!(d.next(&rx, deadline, slow_exit, not_done), Next::Exited);
        assert!(d.exit_seen.is_some_and(|t| t >= deadline));
        assert_eq!(d.next(&rx, far(), || true, not_done), Next::Item(1));
    }

    /// A clock that reads `base` until the receive, then `later`: the receive returns an item
    /// at `later`, deterministically.
    fn stepped_clock(base: Instant, later: Instant) -> impl FnMut() -> Instant {
        let mut calls = 0;
        move || {
            calls += 1;
            // Call 1: the loop's top; call 2: right after the receive.
            if calls == 1 { base } else { later }
        }
    }

    /// A clock that reads `base` until the receive, then just past `deadline`.
    fn crossing_clock(base: Instant, deadline: Instant) -> impl FnMut() -> Instant {
        stepped_clock(base, deadline + Duration::from_millis(1))
    }

    /// An item received across the deadline is not delivered by that call: it is kept and
    /// delivered first by the next call, ahead of what is queued behind it, in order.
    #[test]
    fn an_item_received_across_the_deadline_is_delivered_first_next_call() {
        let (tx, rx) = mpsc::channel();
        for i in 1..=3u32 {
            tx.send(i).unwrap();
        }
        let mut d = Drain::new();
        let base = Instant::now();
        let deadline = base + Duration::from_secs(30);
        let clock = crossing_clock(base, deadline);
        assert_eq!(
            d.next_at(clock, &rx, deadline, || false, not_done),
            Next::TimedOut
        );
        assert!(d.pending.is_some(), "the crossing item was not kept");
        // Past the deadline it stays pending; the next call with time left delivers it first.
        assert_eq!(
            d.next(&rx, Instant::now(), || false, not_done),
            Next::TimedOut
        );
        for i in 1..=3u32 {
            assert_eq!(d.next(&rx, far(), || false, not_done), Next::Item(i));
        }
        drop(tx);
        assert_eq!(d.next(&rx, far(), || false, not_done), Next::Ended);
    }

    /// After the exit, an item received across the deadline (within the grace) answers
    /// `Exited`; once the grace has passed the pending item is still delivered (in order)
    /// before the end.
    #[test]
    fn a_pending_item_comes_before_the_end() {
        let (tx, rx) = mpsc::channel();
        tx.send(1u32).unwrap();
        tx.send(2u32).unwrap();
        let mut d = Drain::new();
        let base = Instant::now();
        let deadline = base + Duration::from_millis(100);
        d.exit_seen = Some(base);
        let clock = crossing_clock(base, deadline);
        assert_eq!(
            d.next_at(clock, &rx, deadline, || true, not_done),
            Next::Exited
        );
        // The grace has long passed for this call's clock; the kept item still comes first.
        d.exit_seen = base.checked_sub(EXIT_GRACE * 4);
        assert!(
            d.exit_seen.is_some(),
            "the clock starts too late for this test"
        );
        assert_eq!(d.next(&rx, far(), || true, not_done), Next::Item(1));
        // The reader is blocked and the grace has passed: queued items are cut off.
        assert_eq!(d.next(&rx, far(), || true, not_done), Next::Ended);
        drop(tx);
    }

    /// Codex's repro: the exit was seen at `base`, the reader is still blocked, one item is
    /// queued, the deadline is 2 s away and the receive returns at `base` + 501 ms, past the
    /// 500 ms grace. The item is not delivered: the call answers the end and keeps it, and it
    /// comes first only once the reader has finished.
    #[test]
    fn an_item_received_after_the_grace_is_not_delivered() {
        let (tx, rx) = mpsc::channel();
        tx.send(1u32).unwrap();
        let mut d = Drain::new();
        let base = Instant::now();
        d.exit_seen = Some(base);
        let deadline = base + Duration::from_secs(2);
        let clock = stepped_clock(base, base + EXIT_GRACE + Duration::from_millis(1));
        assert_eq!(
            d.next_at(clock, &rx, deadline, || true, not_done),
            Next::Ended
        );
        assert!(d.pending.is_some(), "the late item was not kept");
        // Still past the grace (on the real clock too) with the reader blocked: still the end.
        d.exit_seen = base.checked_sub(EXIT_GRACE * 4);
        assert!(
            d.exit_seen.is_some(),
            "the clock starts too late for this test"
        );
        assert_eq!(d.next(&rx, far(), || true, not_done), Next::Ended);
        // The reader has finished: its queue, the kept item first, is drained.
        drop(tx);
        assert_eq!(d.next(&rx, far(), || true, || true), Next::Item(1));
        assert_eq!(d.next(&rx, far(), || true, || true), Next::Ended);
    }
}
