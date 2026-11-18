//! Ctrl-C while `fin render` follows its job (plan 6E Decision 21): a hand-written handler that
//! only counts interrupts in an atomic, so the follow loop (which reads [`requested`] between
//! frames) cancels the job through `jobs.cancel` and exits 130. A second Ctrl-C while that runs
//! exits 130 at once from the handler itself (`_exit`, async-signal-safe; `ExitProcess` on
//! Windows, whose handler runs on its own thread). Nothing prompts: an agent's Ctrl-C must never
//! block on a question.
//!
//! - Unix: `sigaction(SIGINT)` through `libc`, `SA_RESTART` so blocked reads resume.
//! - Windows: `SetConsoleCtrlHandler` through `windows-sys`, for `CTRL_C_EVENT` and
//!   `CTRL_BREAK_EVENT`.
//!
//! [`install`] is called only by the commands that follow a job; every other command keeps the
//! default action (the process ends).

use std::sync::Once;
use std::sync::atomic::{AtomicUsize, Ordering};

/// How many interrupts arrived since [`install`].
static COUNT: AtomicUsize = AtomicUsize::new(0);

/// The exit code of an interrupted command (128 + SIGINT, as shells report it).
pub const EXIT: i32 = 130;

/// Counts one interrupt; the second ends the process. Async-signal-safe: an atomic and `_exit`.
fn on_interrupt() {
    if COUNT.fetch_add(1, Ordering::SeqCst) >= 1 {
        exit_now();
    }
}

#[cfg(unix)]
fn exit_now() {
    // SAFETY: `_exit` is async-signal-safe and never returns.
    unsafe { libc::_exit(EXIT) }
}

#[cfg(windows)]
fn exit_now() {
    // SAFETY: ends the process; the console handler runs on its own thread.
    unsafe { windows_sys::Win32::System::Threading::ExitProcess(EXIT as u32) }
}

#[cfg(not(any(unix, windows)))]
fn exit_now() {
    std::process::exit(EXIT)
}

#[cfg(unix)]
extern "C" fn handler(_: libc::c_int) {
    on_interrupt();
}

#[cfg(windows)]
unsafe extern "system" fn handler(kind: u32) -> windows_sys::core::BOOL {
    use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, CTRL_C_EVENT};
    if kind == CTRL_C_EVENT || kind == CTRL_BREAK_EVENT {
        on_interrupt();
        return 1;
    }
    0
}

/// Takes over Ctrl-C for the rest of the run, once (a second Windows registration would call the
/// handler twice per Ctrl-C). A failure to install leaves the default action, which still stops
/// `fin` (the job then keeps running: `fin job cancel` stops it).
pub fn install() {
    static ONCE: Once = Once::new();
    ONCE.call_once(install_now);
}

fn install_now() {
    #[cfg(unix)]
    // SAFETY: a zeroed `sigaction` with only the handler, an empty mask and `SA_RESTART` set;
    // the handler touches an atomic and `_exit` only.
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = handler as extern "C" fn(libc::c_int) as libc::sighandler_t;
        action.sa_flags = libc::SA_RESTART;
        libc::sigemptyset(&mut action.sa_mask);
        libc::sigaction(libc::SIGINT, &action, std::ptr::null_mut());
    }
    #[cfg(windows)]
    // SAFETY: registers a handler that touches an atomic and `ExitProcess` only.
    unsafe {
        windows_sys::Win32::System::Console::SetConsoleCtrlHandler(Some(handler), 1);
    }
}

/// Whether Ctrl-C was pressed since [`install`].
pub fn requested() -> bool {
    COUNT.load(Ordering::SeqCst) > 0
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn an_interrupt_is_counted_not_fatal() {
        install();
        assert!(!requested());
        // SAFETY: signals this process; the handler only counts the first one.
        unsafe { libc::raise(libc::SIGINT) };
        assert!(requested());
        assert_eq!(COUNT.load(Ordering::SeqCst), 1);
    }
}
