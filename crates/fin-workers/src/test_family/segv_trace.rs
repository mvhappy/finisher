//! A test worker's backtrace on a fatal signal (macOS, test-hooks builds only; #287).
//!
//! Media workers died with signal 11 under load on macOS without a crash report, and the tests
//! send a worker's stderr to `/dev/null` unless `FIN_TEST_WORKER_STDERR_DIR` keeps it
//! (`tests/support/mod.rs`). [`install`] makes `SIGSEGV` and `SIGBUS` write
//! `fin-workers: fatal signal <n>`, the fault address, the main image's load address (for `atos
//! -l`) and the faulting thread's frames to stderr, then die by the same signal: the handler is
//! reset on entry (`SA_RESETHAND`) and raises the signal again, which is delivered once it returns
//! (a signal another process sent faults nothing on return; a fault would run again). A
//! deliberate test crash (`test.crash`, `raise_default`) resets the disposition first and prints
//! nothing. It replaces std's stack-overflow message: an overflow prints frames instead.
//!
//! `backtrace` and `backtrace_symbols_fd` are not on POSIX's async-signal-safe list; on macOS they
//! walk frame pointers and write straight to the descriptor without allocating, and the process
//! is dying anyway. Only test builds install it.

use std::os::raw::{c_int, c_void};

unsafe extern "C" {
    fn backtrace(buf: *mut *mut c_void, size: c_int) -> c_int;
    fn backtrace_symbols_fd(buf: *const *mut c_void, size: c_int, fd: c_int);
    fn _dyld_get_image_header(index: u32) -> *const c_void;
}

const FRAMES: usize = 128;

/// Writes `bytes` to stderr with one `write` (async-signal-safe).
fn put(bytes: &[u8]) {
    // SAFETY: writes a live buffer of its own length to fd 2.
    unsafe { libc::write(2, bytes.as_ptr().cast(), bytes.len()) };
}

/// `v` in decimal (`base` 10) or `0x` hex (`base` 16), without allocating.
fn put_num(mut v: usize, base: usize) {
    let mut b = [0u8; 24];
    let mut i = b.len();
    loop {
        i -= 1;
        b[i] = b"0123456789abcdef"[v % base];
        v /= base;
        if v == 0 {
            break;
        }
    }
    if base == 16 {
        i -= 2;
        b[i..i + 2].copy_from_slice(b"0x");
    }
    put(&b[i..]);
}

extern "C" fn on_fatal_signal(sig: c_int, info: *mut libc::siginfo_t, _: *mut c_void) {
    put(b"\nfin-workers: fatal signal ");
    put_num(sig as usize, 10);
    put(b"\nfault address ");
    // SAFETY: the kernel passes a valid `siginfo_t` to an `SA_SIGINFO` handler.
    put_num(unsafe { (*info).si_addr } as usize, 16);
    put(b", main image at ");
    // SAFETY: image 0 (the main executable) is always loaded.
    put_num(unsafe { _dyld_get_image_header(0) } as usize, 16);
    put(b"\n");
    let mut frames = [std::ptr::null_mut::<c_void>(); FRAMES];
    // SAFETY: `frames` holds `FRAMES` entries; `backtrace` fills at most that many and
    // `backtrace_symbols_fd` reads the `n` it filled.
    unsafe {
        let n = backtrace(frames.as_mut_ptr(), FRAMES as c_int);
        backtrace_symbols_fd(frames.as_ptr(), n, 2);
    }
    put(b"fin-workers: end of backtrace\n");
    // SAFETY: `raise` is async-signal-safe; the disposition is the default again.
    unsafe { libc::raise(sig) };
}

/// Installs the handler for `SIGSEGV` and `SIGBUS` (on the thread's alternate stack when it has
/// one, as std's threads do).
pub fn install() {
    // SAFETY: a zeroed `sigaction` with a valid handler and flags; no other state is touched.
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = on_fatal_signal as *const () as libc::sighandler_t;
        action.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK | libc::SA_RESETHAND;
        libc::sigemptyset(&mut action.sa_mask);
        for sig in [libc::SIGSEGV, libc::SIGBUS] {
            libc::sigaction(sig, &action, std::ptr::null_mut());
        }
    }
}
