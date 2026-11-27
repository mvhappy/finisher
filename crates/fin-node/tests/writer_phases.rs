//! The engine's door (U2 stage 3 Task 10, (a′); `src/door.rs`): callers enter the store in
//! arrival order, one that re-enters back to back starves nobody, and an entry ends also when
//! its call panics.
//! The crate is a napi `cdylib`, so this includes the napi-free module by path. The phases
//! themselves are tested through the engine in `packages/fin-node/test/writer-phases.test.ts`
//! and in fin-store's `tests/writer_phases.rs`.

#[path = "../src/door.rs"]
mod door;

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use door::Door;

fn wait_until(what: &str, ok: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !ok() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn callers_enter_in_arrival_order() {
    let door = Arc::new(Door::default());
    let order = Arc::new(Mutex::new(Vec::new()));
    let first = door.enter();
    let mut waiters = Vec::new();
    for i in 0..6u64 {
        let (t, order) = (door.clone(), order.clone());
        waiters.push(thread::spawn(move || {
            let _t = t.enter();
            order.lock().unwrap().push(i);
        }));
        // Each asks after the one before is queued.
        wait_until("the caller to queue", || door.queued() == i + 2);
    }
    drop(first);
    for w in waiters {
        w.join().unwrap();
    }
    assert_eq!(*order.lock().unwrap(), vec![0, 1, 2, 3, 4, 5]);
}

#[test]
fn a_caller_that_enters_back_to_back_does_not_starve_another() {
    let door = Arc::new(Door::default());
    let store = Arc::new(Mutex::new(0u64));
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let busy = {
        let (door, store, stop) = (door.clone(), store.clone(), stop.clone());
        thread::spawn(move || {
            while !stop.load(std::sync::atomic::Ordering::SeqCst) {
                let _t = door.enter();
                *store.lock().unwrap() += 1;
                thread::sleep(Duration::from_micros(200));
            }
        })
    };
    wait_until("the busy writer", || *store.lock().unwrap() > 10);
    // The other writer's wait is bounded by one entry of the busy one, never by its loop.
    let mut worst = Duration::ZERO;
    for _ in 0..50 {
        let t = Instant::now();
        let _t = door.enter();
        worst = worst.max(t.elapsed());
    }
    stop.store(true, std::sync::atomic::Ordering::SeqCst);
    busy.join().unwrap();
    assert!(worst < Duration::from_millis(100), "waited {worst:?}");
}

#[test]
fn an_entry_ends_when_its_call_panics() {
    let door = Arc::new(Door::default());
    let t = door.clone();
    let r = thread::spawn(move || {
        let _turn = t.enter();
        panic!("a write panicked in its transaction");
    })
    .join();
    assert!(r.is_err());
    let (tx, rx) = std::sync::mpsc::channel();
    let t = door.clone();
    thread::spawn(move || {
        let _turn = t.enter();
        let _ = tx.send(());
    });
    rx.recv_timeout(Duration::from_secs(5))
        .expect("the next caller enters");
}
