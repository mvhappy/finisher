//! Drops off the JS thread: what a finalizer hands over ([`Cleanup::later`], an unended chunk
//! the JS side dropped, whose drop cuts the staging file back) is dropped on one worker thread,
//! started on first use and again after it died. When none can be started the item is parked,
//! never dropped on the caller's thread, until a later drop starts the worker or a later call
//! off the JS thread drops it there ([`Cleanup::here`], each ingest call on the libuv pool).

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{self, SendError, Sender};
use std::sync::{Mutex, MutexGuard};

pub struct Cleanup<T: Send + 'static> {
    name: &'static str,
    state: Mutex<State<T>>,
    #[cfg(test)]
    fail_start: std::sync::atomic::AtomicBool,
}

struct State<T> {
    worker: Option<Sender<T>>,
    parked: Vec<T>,
}

impl<T: Send + 'static> Cleanup<T> {
    pub const fn new(name: &'static str) -> Self {
        Cleanup {
            name,
            state: Mutex::new(State {
                worker: None,
                parked: Vec::new(),
            }),
            #[cfg(test)]
            fail_start: std::sync::atomic::AtomicBool::new(false),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State<T>> {
        // Nothing is dropped under the lock, so a poisoned state is still whole.
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Hands `item` to the worker (with whatever was parked), starting it if need be; parks it
    /// when no worker can be had.
    pub fn later(&self, item: T) {
        let mut st = self.lock();
        st.parked.push(item);
        if st.worker.is_none() {
            st.worker = self.start();
        }
        let Some(worker) = st.worker.clone() else {
            return;
        };
        let mut parked = std::mem::take(&mut st.parked).into_iter();
        while let Some(item) = parked.next() {
            if let Err(SendError(item)) = worker.send(item) {
                // The worker died: keep the rest for the next one.
                st.worker = None;
                st.parked.push(item);
                st.parked.extend(parked);
                return;
            }
        }
    }

    /// Drops what is parked on this thread (never call it on the JS thread).
    pub fn here(&self) {
        let parked = std::mem::take(&mut self.lock().parked);
        for item in parked {
            let _ = catch_unwind(AssertUnwindSafe(|| drop(item)));
        }
    }

    fn start(&self) -> Option<Sender<T>> {
        #[cfg(test)]
        if self
            .fail_start
            .swap(false, std::sync::atomic::Ordering::SeqCst)
        {
            return None;
        }
        let (tx, rx) = mpsc::channel::<T>();
        let spawned = std::thread::Builder::new()
            .name(self.name.into())
            .spawn(move || {
                for item in rx {
                    // One item's panic does not take the others' cut back with it.
                    let _ = catch_unwind(AssertUnwindSafe(|| drop(item)));
                }
            });
        spawned.ok().map(|_| tx)
    }

    /// The next worker start fails.
    #[cfg(test)]
    #[allow(dead_code)]
    pub fn fail_next_start_for_test(&self) {
        self.fail_start
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }
}
