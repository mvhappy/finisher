//! A test worker's backtrace on a fatal signal (macOS, test-hooks builds only; #287).
//!
//! Media workers died with signal 11 under load on macOS without a crash report, and the tests
//! drop a worker's stderr unless `FIN_TEST_WORKER_STDERR_DIR` keeps it (`tests/support/mod.rs`).
//! [`install`] makes `SIGSEGV` and `SIGBUS` write `fin-workers: fatal signal <n>`, the fault
//! address and the faulting thread's frames to stderr, then die by the same signal: the handler
//! is reset on entry (`SA_RESETHAND`) and raises the signal again, delivered once it returns.
//!
//! The frames start at the saved context (the faulting instruction; on arm64 the link register is
//! printed apart, as `lr`, since after a call returns it points back into the faulting function)
//! and follow the frame-pointer chain, which macOS code keeps, between the saved stack pointer and
//! the thread's stack top. Return addresses lose their pointer-authentication bits first. Each
//! frame is printed as `<pc> <image path> +<offset>`, for `atos -o <image> -l <pc - offset> <pc>`.
//!
//! The images come from a table filled as dyld adds them ([`on_add_image`], outside any signal):
//! each slot holds a copy of the image's text range and path, written once and never reused, and
//! a removed image's range is emptied ([`on_remove_image`]). The handler reads only that table,
//! its own stack and the interrupted thread's stack; it calls nothing that takes a lock (no
//! `dladdr`, `backtrace_symbols` or dyld query) and allocates nothing.
//!
//! Limits: a deliberate test crash (`test.crash`, `raise_default`) resets the disposition first
//! and prints nothing. It replaces std's stack-overflow handler, so an overflow on a std thread
//! prints frames and dies by `SIGSEGV` or `SIGBUS` instead of std's message and `SIGABRT`. On a
//! thread without an alternate stack (a Metal or dispatch thread) whose stack is exhausted, the
//! kernel cannot deliver the signal and kills the process (possibly with another signal). The
//! output is plain `write(2)` to stderr: a pipe whose reader stopped draining blocks the handler
//! (the tests' `FIN_TEST_WORKER_STDERR_DIR` writes regular files). A thread on a custom stack
//! smaller than the size pthread reports, with a frame pointer corrupted into the gap, faults the
//! walk itself: the handler is already reset, so the process dies by that signal with the frames
//! printed so far.

use std::cell::UnsafeCell;
use std::os::raw::{c_char, c_int, c_void};
use std::sync::atomic::{AtomicUsize, Ordering};

unsafe extern "C" {
    fn _dyld_register_func_for_add_image(cb: extern "C" fn(header: *const c_void, slide: isize));
    fn _dyld_register_func_for_remove_image(cb: extern "C" fn(header: *const c_void, slide: isize));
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

const MH_MAGIC_64: u32 = 0xfeed_facf;
const LC_SEGMENT_64: u32 = 0x19;
const MAX_IMAGES: usize = 4096;
const NAME: usize = 240;
const MAX_FRAMES: usize = 128;

/// One image: its text range (`end` 0 once removed) and a copy of its path.
struct Image {
    base: AtomicUsize,
    end: AtomicUsize,
    len: AtomicUsize,
    name: UnsafeCell<[u8; NAME]>,
}

// SAFETY: `name` is written only by the add callback (dyld serialises them) into a slot no reader
// can see yet; it is published by `COUNT`'s release store and never written again.
unsafe impl Sync for Image {}

static IMAGES: [Image; MAX_IMAGES] = [const {
    Image {
        base: AtomicUsize::new(0),
        end: AtomicUsize::new(0),
        len: AtomicUsize::new(0),
        name: UnsafeCell::new([0; NAME]),
    }
}; MAX_IMAGES];
/// How many slots are published (append only).
static COUNT: AtomicUsize = AtomicUsize::new(0);

/// The `__TEXT` segment's size of the image at `header` (0 if it is not a 64-bit Mach-O image).
///
/// # Safety
/// `header` is a loaded image's header, as dyld passes it.
unsafe fn text_size(header: *const c_void) -> usize {
    // SAFETY: the caller's contract; the load commands follow the header in the mapped image.
    unsafe {
        let h = &*header.cast::<MachHeader64>();
        if h.magic != MH_MAGIC_64 {
            return 0;
        }
        let mut cmd = header as usize + std::mem::size_of::<MachHeader64>();
        for _ in 0..h.ncmds {
            let lc = &*(cmd as *const LoadCommand);
            if lc.cmd == LC_SEGMENT_64 {
                let seg = &*(cmd as *const SegmentCommand64);
                if seg.segname[..7] == *b"__TEXT\0" {
                    return seg.vmsize as usize;
                }
            }
            cmd += lc.cmdsize as usize;
        }
        0
    }
}

/// Records an image as dyld adds it (also called at registration for those already loaded):
/// its range and path are copied while dyld keeps it mapped.
extern "C" fn on_add_image(header: *const c_void, _slide: isize) {
    let i = COUNT.load(Ordering::Relaxed);
    if i >= MAX_IMAGES {
        return;
    }
    let slot = &IMAGES[i];
    // SAFETY: dyld passes a loaded image's header; `dladdr` runs outside any signal handler.
    let (size, path) = unsafe {
        let mut info: libc::Dl_info = std::mem::zeroed();
        let path = if libc::dladdr(header, &mut info) != 0 && !info.dli_fname.is_null() {
            std::ffi::CStr::from_ptr(info.dli_fname).to_bytes()
        } else {
            b"(unnamed image)"
        };
        (text_size(header), path)
    };
    // Keep the tail of a long path (the file name), from a UTF-8 character's start.
    let mut from = path.len().saturating_sub(NAME);
    while from < path.len() && path[from] & 0xc0 == 0x80 {
        from += 1;
    }
    let path = &path[from..];
    // SAFETY: slot `i` is not published yet, and only this (dyld-serialised) callback writes it.
    let name = unsafe { &mut *slot.name.get() };
    name[..path.len()].copy_from_slice(path);
    slot.len.store(path.len(), Ordering::Relaxed);
    slot.base.store(header as usize, Ordering::Relaxed);
    slot.end.store(header as usize + size, Ordering::Relaxed);
    COUNT.store(i + 1, Ordering::Release);
}

/// Empties a removed image's range, so no later frame is attributed to it.
extern "C" fn on_remove_image(header: *const c_void, _slide: isize) {
    let count = COUNT.load(Ordering::Acquire);
    for slot in &IMAGES[..count] {
        if slot.base.load(Ordering::Relaxed) == header as usize {
            slot.end.store(0, Ordering::Release);
        }
    }
}

/// Writes all of `bytes` to stderr, retrying an interrupted or short `write`.
fn put(mut bytes: &[u8]) {
    while !bytes.is_empty() {
        // SAFETY: writes a live buffer of its own length to fd 2.
        let n = unsafe { libc::write(2, bytes.as_ptr().cast(), bytes.len()) };
        if n > 0 {
            bytes = &bytes[n as usize..];
        } else if n < 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) {
            continue;
        } else {
            return;
        }
    }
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

/// One frame line: `  #<n> <pc> …`, or `  lr <pc> …` without `n`.
fn put_frame(n: Option<usize>, pc: usize) {
    match n {
        Some(n) => {
            put(b"  #");
            put_num(n, 10);
            put(b" ");
        }
        None => put(b"  lr "),
    }
    put_num(pc, 16);
    let count = COUNT.load(Ordering::Acquire).min(MAX_IMAGES);
    // The newest slot first: an address dyld reused after an unload belongs to the later image.
    let found = IMAGES[..count]
        .iter()
        .rev()
        .find(|s| (s.base.load(Ordering::Relaxed)..s.end.load(Ordering::Acquire)).contains(&pc));
    match found {
        Some(slot) => {
            put(b" ");
            let len = slot.len.load(Ordering::Relaxed);
            // SAFETY: a published slot's name is never written again.
            put(unsafe { &(&*slot.name.get())[..len] });
            put(b" +");
            put_num(pc - slot.base.load(Ordering::Relaxed), 16);
        }
        None => put(b" (no image)"),
    }
    put(b"\n");
}

/// A return address without its pointer-authentication bits (arm64e system code signs them).
fn strip(addr: usize) -> usize {
    #[cfg(target_arch = "aarch64")]
    {
        let mut v = addr;
        // SAFETY: `xpaclri` (a hint, a no-op without PAC) strips x30, which is declared clobbered.
        unsafe {
            std::arch::asm!("mov x30, {v}", "xpaclri", "mov {v}, x30", v = inout(reg) v, out("x30") _);
        }
        v
    }
    #[cfg(not(target_arch = "aarch64"))]
    addr
}

/// The faulting instruction, the link register (arm64), the frame pointer and the stack pointer
/// from the context.
fn registers(uc: *mut c_void) -> (usize, Option<usize>, usize, usize) {
    // SAFETY: the kernel passes the interrupted thread's context to an `SA_SIGINFO` handler.
    let ss = unsafe { &(*(*uc.cast::<libc::ucontext_t>()).uc_mcontext).__ss };
    #[cfg(target_arch = "aarch64")]
    return (
        ss.__pc as usize,
        Some(ss.__lr as usize),
        ss.__fp as usize,
        ss.__sp as usize,
    );
    #[cfg(target_arch = "x86_64")]
    return (
        ss.__rip as usize,
        None,
        ss.__rbp as usize,
        ss.__rsp as usize,
    );
}

extern "C" fn on_fatal_signal(sig: c_int, info: *mut libc::siginfo_t, uc: *mut c_void) {
    put(b"\nfin-workers: fatal signal ");
    put_num(sig as usize, 10);
    put(b"\nfault address ");
    // SAFETY: the kernel passes a valid `siginfo_t` to an `SA_SIGINFO` handler.
    put_num(unsafe { (*info).si_addr } as usize, 16);
    put(b"\n");
    let (pc, lr, mut fp, sp) = registers(uc);
    put(b"pc ");
    put_num(pc, 16);
    put(b"\n");
    put_frame(Some(0), pc);
    if let Some(lr) = lr {
        put_frame(None, strip(lr));
    }
    let mut n = 1;
    // The interrupted thread's live stack (the handler runs on that thread, maybe on its
    // alternate stack): from the saved stack pointer to the top pthread reports. Each frame record
    // is [the caller's frame pointer, the return address], wholly inside it and higher than the
    // last; anything else ends the walk.
    // SAFETY: plain reads of this thread's own pthread fields; no lock.
    let (top, size) = unsafe {
        let me = libc::pthread_self();
        (
            libc::pthread_get_stackaddr_np(me) as usize,
            libc::pthread_get_stacksize_np(me),
        )
    };
    let low = top.saturating_sub(size).max(sp);
    while n < MAX_FRAMES && fp % 8 == 0 && fp >= low && fp.saturating_add(16) <= top {
        // SAFETY: the 16-byte record lies within this thread's mapped stack.
        let (next, ret) = unsafe { (*(fp as *const usize), *((fp + 8) as *const usize)) };
        let ret = strip(ret);
        if ret == 0 {
            break;
        }
        put_frame(Some(n), ret);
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
    // SAFETY: registers callbacks that copy into the static table; then a zeroed `sigaction`
    // with a valid handler and flags.
    unsafe {
        // Removal first: an image unloaded while the add callback lists those already loaded is
        // then emptied too.
        _dyld_register_func_for_remove_image(on_remove_image);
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

/// The hidden entry `fin-workers --test-fault [libc|wait]`. Without an argument it writes
/// `fault fn <address>` to stderr, then writes to the unmapped address `0x287` from inside
/// [`fault_here`] (a fault at a known place in this binary); `libc` makes `strlen` read `0x287`
/// (a fault inside a system library); `wait` writes `waiting` (the handler is installed by then)
/// and sleeps a minute, for a signal another process sends.
pub fn test_fault(args: &[String]) -> ! {
    match args.get(1).map(String::as_str) {
        Some("wait") => {
            put(b"waiting\n");
            std::thread::sleep(std::time::Duration::from_secs(60));
            std::process::exit(0)
        }
        Some("libc") => {
            put(b"fault in libc\n");
            // SAFETY: deliberately not: `strlen` reads an unmapped page, which faults.
            std::hint::black_box(unsafe {
                libc::strlen(std::hint::black_box(0x287 as *const c_char))
            });
        }
        _ => {
            put(b"fault fn ");
            put_num(fault_here as *const () as usize, 16);
            put(b"\n");
            fault_here(std::hint::black_box(0x287));
        }
    }
    std::process::abort()
}

#[inline(never)]
fn fault_here(addr: usize) {
    // SAFETY: deliberately not: a write to an unmapped page, which faults (SIGSEGV).
    unsafe { std::ptr::write_volatile(addr as *mut u8, 1) };
}
