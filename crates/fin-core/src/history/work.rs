//! Counters of history planning work, for tests that bound it (CORE-6): how many records were
//! decoded to [`CommittedTx`](crate::tx::CommittedTx)s and how many engine steps were prepared
//! (their maps and footprints worked out). They count only with the `test-work` feature, which
//! no shipped build enables; otherwise they read 0. Per thread: a test plans on its own thread.

/// The work counted since [`reset`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub decodes: usize,
    pub prepares: usize,
}

#[cfg(feature = "test-work")]
thread_local! {
    static COUNTS: std::cell::Cell<Counts> = const {
        std::cell::Cell::new(Counts { decodes: 0, prepares: 0 })
    };
}

/// Sets the counters of this thread to 0.
pub fn reset() {
    #[cfg(feature = "test-work")]
    COUNTS.with(|c| c.set(Counts::default()));
}

/// The counters of this thread.
pub fn counts() -> Counts {
    #[cfg(feature = "test-work")]
    return COUNTS.with(std::cell::Cell::get);
    #[cfg(not(feature = "test-work"))]
    Counts::default()
}

/// Counts one record decoded.
pub(crate) fn decoded() {
    #[cfg(feature = "test-work")]
    COUNTS.with(|c| {
        let mut n = c.get();
        n.decodes += 1;
        c.set(n);
    });
}

/// Counts one step prepared.
pub(crate) fn prepared() {
    #[cfg(feature = "test-work")]
    COUNTS.with(|c| {
        let mut n = c.get();
        n.prepares += 1;
        c.set(n);
    });
}
