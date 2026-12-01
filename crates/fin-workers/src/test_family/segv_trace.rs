//! DIAG (#287): print a backtrace on SIGSEGV/SIGBUS to stderr, then die by the signal.
use std::os::raw::{c_int, c_void};
unsafe extern "C" {
    fn backtrace(buf: *mut *mut c_void, size: c_int) -> c_int;
    fn backtrace_symbols_fd(buf: *const *mut c_void, size: c_int, fd: c_int);
    fn _dyld_get_image_header(i: u32) -> *const c_void;
}
fn w(s: &[u8]) {
    unsafe { libc::write(2, s.as_ptr().cast(), s.len()) };
}
fn hex(mut v: usize) {
    let mut b = [0u8; 18];
    let mut i = 18;
    loop {
        i -= 1;
        b[i] = b"0123456789abcdef"[v & 15];
        v >>= 4;
        if v == 0 {
            break;
        }
    }
    i -= 1;
    b[i] = b'x';
    i -= 1;
    b[i] = b'0';
    w(&b[i..]);
}
extern "C" fn on_segv(sig: c_int, info: *mut libc::siginfo_t, _: *mut c_void) {
    unsafe {
        w(b"\n#287 SIGNAL ");
        hex(sig as usize);
        w(b" addr ");
        hex((*info).si_addr as usize);
        w(b" main image ");
        hex(_dyld_get_image_header(0) as usize);
        w(b" thread ");
        hex(libc::pthread_self() as usize);
        w(b"\n");
        let mut buf = [std::ptr::null_mut::<c_void>(); 128];
        let n = backtrace(buf.as_mut_ptr(), 128);
        backtrace_symbols_fd(buf.as_ptr(), n, 2);
        w(b"#287 END\n");
    }
}
pub fn install() {
    unsafe {
        let mut a: libc::sigaction = std::mem::zeroed();
        a.sa_sigaction = on_segv as usize;
        a.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK | libc::SA_RESETHAND;
        libc::sigaction(libc::SIGSEGV, &a, std::ptr::null_mut());
        libc::sigaction(libc::SIGBUS, &a, std::ptr::null_mut());
    }
}
