//! A test worker's backtrace on a fatal signal (macOS, test-hooks builds only; #287).
//!
//! Media workers died with signal 11 under load on macOS without a crash report, and the tests
//! drop a worker's stderr unless `FIN_TEST_WORKER_STDERR_DIR` keeps it (`tests/support/mod.rs`).
//! [`install`] makes `SIGSEGV` and `SIGBUS` write `fin-workers: fatal signal <n>`, the fault
//! address and the faulting thread's frames to stderr, then die by the same signal: the handler
//! is reset on entry (`SA_RESETHAND`) and raises the signal again, delivered once it returns.
//!
//! The frames start at the saved context (the faulting instruction, then the link register on
//! arm64) and follow the frame-pointer chain, which macOS code keeps. Each is printed as
//! `<pc> <image> +<offset>`, for `atos -o <image> -l <pc - offset> <pc>`: the images are recorded as dyld
//! adds them ([`on_add_image`]), and the handler only reads that table and the images' load
//! commands. It calls nothing that takes a lock (no `dladdr`, `backtrace_symbols` or dyld query),
//! so a thread holding the loader lock cannot stall it; it allocates nothing and writes with
//! `write(2)` alone.
//!
//! Limits: a deliberate test crash (`test.crash`, `raise_default`) resets the disposition first
//! and prints nothing. It replaces std's stack-overflow handler, so an overflow on a std thread
//! prints frames and dies by `SIGSEGV` or `SIGBUS` instead of std's message and `SIGABRT`. On a
//! thread without an alternate stack (a Metal or dispatch thread) whose stack is exhausted, the
//! kernel cannot deliver the signal and kills the process (possibly with another signal). A frame
//! chain corrupted into unmapped memory faults the walk itself: the handler is already reset, so
//! the process dies by that signal with the frames printed so far.

use std::os::raw::{c_char, c_int, c_void};
use std::sync::atomic::{AtomicUsize, Ordering};

unsafe extern "C" {
    fn _dyld_register_func_for_add_image(cb: extern "C" fn(header: *const c_void, slide: isize));
}

/// `mach_header_64` (`<mach-o/loader.h>`).
#[repr(C)]
struct MachHeader64 {
    magic: u32,
    cputype: i32,
    cpusubtype: i32,
    filetype: u32,
    ncmds: u32,
    sizeofcmds: u32,
    flags: u32,
    reserved: u32,
}

/// `load_command`.
#[repr(C)]
struct LoadCommand {
    cmd: u32,
    cmdsize: u32,
}

/// The head of `segment_command_64`.
#[repr(C)]
struct SegmentCommand64 {
    cmd: u32,
    cmdsize: u32,
    segname: [u8; 16],
    vmaddr: u64,
    vmsize: u64,
}

const MAX_IMAGES: usize = 4096;
const MAX_FRAMES: usize = 128;
const LC_SEGMENT_64: u32 = 0x19;
const LC_ID_DYLIB: u32 = 0xd;
const MH_EXECUTE: u32 = 0x2;

/// The load address (Mach-O header) of every image dyld added, in order; [`COUNT`] are set.
static IMAGES: [AtomicUsize; MAX_IMAGES] = [const { AtomicUsize::new(0) }; MAX_IMAGES];
static COUNT: AtomicUsize = AtomicUsize::new(0);

/// Records an image as dyld adds it (also called at registration for those already loaded).
extern "C" fn on_add_image(header: *const c_void, _slide: isize) {
    let i = COUNT.load(Ordering::Relaxed);
    if i < MAX_IMAGES {
        IMAGES[i].store(header as usize, Ordering::Relaxed);
        COUNT.store(i + 1, Ordering::Release);
    }
}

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

/// A NUL-terminated string at `p` (at most 1024 bytes of it).
///
/// # Safety
/// `p` points at a NUL-terminated string in mapped memory.
unsafe fn put_cstr(p: *const c_char) {
    let mut n = 0;
    // SAFETY: the caller's contract; stops at the NUL or the cap.
    while n < 1024 && unsafe { *p.add(n) } != 0 {
        n += 1;
    }
    // SAFETY: the `n` bytes just read.
    put(unsafe { std::slice::from_raw_parts(p.cast(), n) });
}

/// Of the image whose `__TEXT` segment holds `pc`: its load address, its install name (null
/// without an `LC_ID_DYLIB`) and whether it is the main executable.
fn image_of(pc: usize) -> Option<(usize, *const c_char, bool)> {
    let count = COUNT.load(Ordering::Acquire).min(MAX_IMAGES);
    for slot in &IMAGES[..count] {
        let base = slot.load(Ordering::Relaxed);
        // SAFETY: `base` is a loaded 64-bit image's header, as dyld passed it; its load commands
        // follow it and are mapped while it is loaded.
        unsafe {
            let header = &*(base as *const MachHeader64);
            let mut cmd = base + std::mem::size_of::<MachHeader64>();
            let (mut text, mut name) = (0usize, std::ptr::null::<c_char>());
            for _ in 0..header.ncmds {
                let lc = &*(cmd as *const LoadCommand);
                if lc.cmd == LC_SEGMENT_64 {
                    let seg = &*(cmd as *const SegmentCommand64);
                    if seg.segname[..7] == *b"__TEXT\0" {
                        text = seg.vmsize as usize;
                    }
                } else if lc.cmd == LC_ID_DYLIB {
                    let offset = *((cmd + 8) as *const u32) as usize;
                    name = (cmd + offset) as *const c_char;
                }
                cmd += lc.cmdsize as usize;
            }
            if (base..base + text).contains(&pc) {
                return Some((base, name, header.filetype == MH_EXECUTE));
            }
        }
    }
    None
}

fn put_frame(n: usize, pc: usize) {
    put(b"  #");
    put_num(n, 10);
    put(b" ");
    put_num(pc, 16);
    match image_of(pc) {
        Some((base, name, exe)) => {
            put(b" ");
            if exe {
                put(b"(main executable)");
            } else if name.is_null() {
                put(b"(unnamed image)");
            } else {
                // SAFETY: an `LC_ID_DYLIB` name in a loaded image.
                unsafe { put_cstr(name) };
            }
            put(b" +");
            put_num(pc - base, 16);
        }
        None => put(b" (no image)"),
    }
    put(b"\n");
}

/// The faulting instruction, the link register (arm64) and the frame pointer from the context.
fn registers(uc: *mut c_void) -> (usize, Option<usize>, usize) {
    // SAFETY: the kernel passes the interrupted thread's context to an `SA_SIGINFO` handler.
    let ss = unsafe { &(*(*uc.cast::<libc::ucontext_t>()).uc_mcontext).__ss };
    #[cfg(target_arch = "aarch64")]
    return (ss.__pc as usize, Some(ss.__lr as usize), ss.__fp as usize);
    #[cfg(target_arch = "x86_64")]
    return (ss.__rip as usize, None, ss.__rbp as usize);
}

extern "C" fn on_fatal_signal(sig: c_int, info: *mut libc::siginfo_t, uc: *mut c_void) {
    put(b"\nfin-workers: fatal signal ");
    put_num(sig as usize, 10);
    put(b"\nfault address ");
    // SAFETY: the kernel passes a valid `siginfo_t` to an `SA_SIGINFO` handler.
    put_num(unsafe { (*info).si_addr } as usize, 16);
    put(b"\n");
    let (pc, lr, mut fp) = registers(uc);
    put(b"pc ");
    put_num(pc, 16);
    put(b"\n");
    put_frame(0, pc);
    let mut n = 1;
    if let Some(lr) = lr {
        put_frame(n, lr);
        n += 1;
    }
    // Each frame record is [the caller's frame pointer, the return address], higher up the
    // stack than the last; a null, misaligned or descending one ends the walk.
    while n < MAX_FRAMES && fp != 0 && fp % 8 == 0 {
        // SAFETY: a frame record of this thread's stack (see the module's limits).
        let (next, ret) = unsafe { (*(fp as *const usize), *((fp + 8) as *const usize)) };
        if ret == 0 {
            break;
        }
        put_frame(n, ret);
        n += 1;
        if next <= fp {
            break;
        }
        fp = next;
    }
    put(b"fin-workers: end of backtrace\n");
    // SAFETY: `raise` is async-signal-safe; the disposition is the default again.
    unsafe { libc::raise(sig) };
}

/// Records the loaded images and installs the handler for `SIGSEGV` and `SIGBUS` (on the
/// thread's alternate stack when it has one, as std's threads do).
pub fn install() {
    // SAFETY: registers a callback that only stores into atomics; then a zeroed `sigaction` with
    // a valid handler and flags.
    unsafe {
        _dyld_register_func_for_add_image(on_add_image);
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = on_fatal_signal as *const () as libc::sighandler_t;
        action.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK | libc::SA_RESETHAND;
        libc::sigemptyset(&mut action.sa_mask);
        for sig in [libc::SIGSEGV, libc::SIGBUS] {
            libc::sigaction(sig, &action, std::ptr::null_mut());
        }
    }
}

/// `fin-workers --test-fault`: writes `fault fn <address>` to stderr, then writes to the unmapped
/// address `0x287` from inside [`fault_here`] (a synchronous fault at a known place).
/// `--test-fault wait` writes `waiting` (the handler is installed by then) and sleeps a minute,
/// for a signal another process sends.
pub fn test_fault(args: &[String]) -> ! {
    if args.get(1).is_some_and(|a| a == "wait") {
        put(b"waiting\n");
        std::thread::sleep(std::time::Duration::from_secs(60));
        std::process::exit(0)
    }
    put(b"fault fn ");
    put_num(fault_here as *const () as usize, 16);
    put(b"\n");
    fault_here(std::hint::black_box(0x287));
    std::process::abort()
}

#[inline(never)]
fn fault_here(addr: usize) {
    // SAFETY: deliberately not: a write to an unmapped page, which faults (SIGSEGV).
    unsafe { std::ptr::write_volatile(addr as *mut u8, 1) };
}
