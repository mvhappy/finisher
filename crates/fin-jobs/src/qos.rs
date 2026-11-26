//! A process's QoS class and the deadlines that scale with it (5C-1 Decision 21; spec 5 §6.2,
//! Gitea #84).
//!
//! The background QoS class starves a process under load (`taskpolicy -b echo` was measured
//! above 100 s), so a healthy worker spawned at `background` would miss `hello_ms` and
//! `hung_ms`. The host therefore spawns it at `utility` with `FIN_QOS=background`, and the
//! worker and helper runtimes call [`lower_after_hello`] once their `hello` is out: a loaded
//! machine delays the jobs, never the handshake. Elsewhere the host sets the nice value at
//! spawn (CFS weights do not starve) and the variable is never set.
//!
//! **Deadlines scale with the class (owner, 2026-11-18).** At macOS background QoS, timed
//! sleeps were measured running 13–18× long under load (timer coalescing), so every deadline
//! that times such a process (the host's `hung_ms`, the encoder's `ENCODER_HUNG`) is multiplied
//! by [`BACKGROUND_DEADLINE_SCALE`] while it runs there; elsewhere the scale is 1.
//!
//! **Promotion on join.** An interactive request that joins a running background job sends
//! its processes `promote`; each calls [`raise_to_utility`], and from then its deadlines are
//! the utility ones. A host cannot clear another process's background state by pid on macOS
//! (`setpriority(PRIO_DARWIN_PROCESS, pid, 0)` returns 0 and changes nothing: a process's own
//! setting is its internal policy, another's the external one), so the process does it itself.

use std::sync::atomic::{AtomicU8, Ordering};

/// The variable naming the class to lower to (`background`).
pub const ENV: &str = "FIN_QOS";

/// The deadline multiplier at macOS background QoS: above the 13–18× measured, with margin.
pub const BACKGROUND_DEADLINE_SCALE: u32 = 20;

/// The QoS class a process runs at, as far as its deadlines are concerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QosClass {
    /// As spawned without `FIN_QOS` (normal, or utility).
    Default,
    /// Raised to utility after running at background (`promote`).
    Utility,
    /// Lowered to background after `hello`.
    Background,
}

impl QosClass {
    /// The wire name (`default`, `utility`, `background`).
    pub fn name(self) -> &'static str {
        match self {
            QosClass::Default => "default",
            QosClass::Utility => "utility",
            QosClass::Background => "background",
        }
    }

    /// The multiplier for deadlines that time a process of this class on this OS.
    pub fn deadline_scale(self) -> u32 {
        scale_on(cfg!(target_os = "macos"), self)
    }
}

/// The multiplier on macOS (`macos`) or elsewhere: only macOS background QoS starves timers.
pub fn scale_on(macos: bool, class: QosClass) -> u32 {
    if macos && class == QosClass::Background {
        BACKGROUND_DEADLINE_SCALE
    } else {
        1
    }
}

const DEFAULT: u8 = 0;
const UTILITY: u8 = 1;
const BACKGROUND: u8 = 2;

static CLASS: AtomicU8 = AtomicU8::new(DEFAULT);

/// This process's class.
pub fn current() -> QosClass {
    match CLASS.load(Ordering::Acquire) {
        BACKGROUND => QosClass::Background,
        UTILITY => QosClass::Utility,
        _ => QosClass::Default,
    }
}

/// The multiplier for deadlines timed in this process now.
pub fn current_deadline_scale() -> u32 {
    current().deadline_scale()
}

/// Lowers this process to the class `FIN_QOS` names, if any (best effort).
pub fn lower_after_hello() {
    if std::env::var_os(ENV).is_some_and(|v| v == "background") {
        set_darwin_bg(true);
        CLASS.store(BACKGROUND, Ordering::Release);
    }
}

/// Raises this process to utility (`promote`): on macOS it leaves background QoS (it was
/// spawned at utility); elsewhere only the class is recorded (a nice value cannot be lowered
/// back without privilege, and nothing starves there). Idempotent.
pub fn raise_to_utility() {
    if CLASS.swap(UTILITY, Ordering::AcqRel) == BACKGROUND {
        set_darwin_bg(false);
    }
}

#[cfg(target_os = "macos")]
fn set_darwin_bg(on: bool) {
    use std::ffi::{c_int, c_uint};
    unsafe extern "C" {
        // <sys/resource.h> (libSystem).
        fn setpriority(which: c_int, who: c_uint, prio: c_int) -> c_int;
    }
    const PRIO_DARWIN_PROCESS: c_int = 4;
    const PRIO_DARWIN_BG: c_int = 0x1000;
    // SAFETY: changes this process's own scheduling policy; no memory is passed.
    unsafe { setpriority(PRIO_DARWIN_PROCESS, 0, if on { PRIO_DARWIN_BG } else { 0 }) };
}

#[cfg(not(target_os = "macos"))]
fn set_darwin_bg(_on: bool) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_scales_on_macos_only() {
        assert_eq!(scale_on(true, QosClass::Background), 20);
        assert_eq!(scale_on(true, QosClass::Utility), 1);
        assert_eq!(scale_on(true, QosClass::Default), 1);
        for c in [QosClass::Background, QosClass::Utility, QosClass::Default] {
            assert_eq!(scale_on(false, c), 1, "{c:?} elsewhere");
        }
        assert_eq!(
            QosClass::Background.deadline_scale(),
            if cfg!(target_os = "macos") { 20 } else { 1 }
        );
    }

    /// One test drives the process-wide class (tests run in parallel threads).
    #[test]
    fn raise_after_lower_is_utility_and_unscaled() {
        assert_eq!(current(), QosClass::Default);
        raise_to_utility();
        assert_eq!(current(), QosClass::Utility);
        CLASS.store(BACKGROUND, Ordering::Release);
        set_darwin_bg(true);
        assert_eq!(
            current_deadline_scale(),
            QosClass::Background.deadline_scale()
        );
        raise_to_utility();
        assert_eq!(current(), QosClass::Utility);
        assert_eq!(current_deadline_scale(), 1);
        #[cfg(target_os = "macos")]
        {
            use std::ffi::{c_int, c_uint};
            unsafe extern "C" {
                fn getpriority(which: c_int, who: c_uint) -> c_int;
            }
            // SAFETY: reads this process's own policy.
            assert_eq!(unsafe { getpriority(4, 0) }, 0, "left background QoS");
        }
    }
}
