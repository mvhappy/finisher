//! The remote-ingest cleanup worker (`src/ingest/cleanup.rs`, re-review of plan
//! 2026-11-28-remote-ingest Task 2, item 6): what the JS side drops is dropped on one worker,
//! never on the caller's thread, and when no worker can be started it waits for a later call.

#[path = "../src/ingest/cleanup.rs"]
mod cleanup;

use std::sync::mpsc;
use std::thread::{self, ThreadId};
use std::time::Duration;

use cleanup::Cleanup;

/// Says which thread dropped it.
struct Probe(mpsc::Sender<ThreadId>);

impl Drop for Probe {
    fn drop(&mut self) {
        let _ = self.0.send(thread::current().id());
    }
}

fn dropped_on(rx: &mpsc::Receiver<ThreadId>) -> ThreadId {
    rx.recv_timeout(Duration::from_secs(10)).expect("dropped")
}

#[test]
fn dropped_items_go_on_one_worker_off_the_callers_thread() {
    static C: Cleanup<Probe> = Cleanup::new("ingest-cleanup-test");
    let (tx, rx) = mpsc::channel();
    for _ in 0..3 {
        C.later(Probe(tx.clone()));
    }
    let me = thread::current().id();
    let threads: Vec<_> = (0..3).map(|_| dropped_on(&rx)).collect();
    assert!(threads.iter().all(|t| *t != me), "{threads:?}");
    assert!(threads.windows(2).all(|w| w[0] == w[1]), "{threads:?}");
}

#[test]
fn without_a_worker_an_item_waits_for_a_later_call() {
    static C: Cleanup<Probe> = Cleanup::new("ingest-cleanup-test");
    let (tx, rx) = mpsc::channel();
    C.fail_next_start_for_test();
    C.later(Probe(tx.clone()));
    // Not dropped inline on the caller's (the JS) thread.
    assert!(rx.try_recv().is_err());
    // A later call off the JS thread (the libuv pool) drops it there.
    let pool = thread::spawn(|| C.here());
    let pool_id = pool.thread().id();
    pool.join().unwrap();
    assert_eq!(dropped_on(&rx), pool_id);
    // The next drop starts the worker.
    C.later(Probe(tx));
    assert_ne!(dropped_on(&rx), thread::current().id());
}
