//! The compositor's clock (6F Decision 3): microseconds on a monotonic clock, for the timings
//! diagnostics report (`last_readback_micros`). `std::time::Instant::now` panics on
//! `wasm32-unknown-unknown`, so the browser build reads `performance.now()` (the window's or the
//! worker's) instead; clippy's `disallowed-methods` (`clippy.toml`) keeps `Instant::now` out of
//! every other file of the crate.

/// A monotonic clock; only differences of its readings mean anything.
pub struct Clock;

impl Clock {
    /// Microseconds since the first reading in this process (natively), or since the page or
    /// worker started (`performance.now()`, on wasm32). 0 where neither is available.
    #[cfg(not(all(target_arch = "wasm32", not(target_os = "wasi"))))]
    #[allow(clippy::disallowed_methods)]
    pub fn now_micros() -> u64 {
        use std::sync::OnceLock;
        use std::time::Instant;
        static START: OnceLock<Instant> = OnceLock::new();
        let start = *START.get_or_init(Instant::now);
        u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX)
    }

    /// Microseconds since the page or worker started (`performance.now()`, on wasm32). 0 where
    /// the global scope has no `performance`.
    #[cfg(all(target_arch = "wasm32", not(target_os = "wasi")))]
    pub fn now_micros() -> u64 {
        use wasm_bindgen::JsCast;
        let Ok(perf) = js_sys::Reflect::get(&js_sys::global(), &"performance".into()) else {
            return 0;
        };
        if perf.is_undefined() || perf.is_null() {
            return 0;
        }
        let ms = perf.unchecked_into::<web_sys::Performance>().now();
        // `performance.now()` is non-negative milliseconds, well inside u64 microseconds.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let us = (ms * 1000.0).max(0.0) as u64;
        us
    }

    /// Microseconds from `started` (a [`Clock::now_micros`] reading) to now.
    pub fn since(started: u64) -> u64 {
        Clock::now_micros().saturating_sub(started)
    }
}

#[cfg(test)]
mod tests {
    use super::Clock;

    #[test]
    fn the_clock_never_runs_backwards() {
        let a = Clock::now_micros();
        let b = Clock::now_micros();
        assert!(b >= a);
        assert!(Clock::since(a) >= b - a);
        assert_eq!(Clock::since(u64::MAX), 0);
    }
}
