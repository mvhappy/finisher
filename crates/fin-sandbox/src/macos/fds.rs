//! The descriptors a process has open, as the kernel lists them (`PROC_PIDLISTFDS`): the
//! launcher marks them close-on-exec before it confines the program, rather than walking every
//! number below a soft `RLIMIT_NOFILE` that is often a million on macOS (#190).

/// The descriptors this process has open; `None` when the kernel does not answer, and off
/// macOS. Exact only while no other thread opens one (the launcher has one thread).
#[cfg(not(target_os = "macos"))]
pub fn open_descriptors() -> Option<Vec<i32>> {
    None
}

/// The descriptors this process has open; `None` when the kernel does not answer. Exact only
/// while no other thread opens one (the launcher has one thread).
#[cfg(target_os = "macos")]
pub fn open_descriptors() -> Option<Vec<libc::c_int>> {
    const ENTRY: usize = std::mem::size_of::<libc::proc_fdinfo>();
    // SAFETY: getpid has no failure mode.
    let me = unsafe { libc::getpid() };
    // SAFETY: a NULL buffer asks for the size the list needs.
    let need = unsafe { libc::proc_pidinfo(me, libc::PROC_PIDLISTFDS, 0, std::ptr::null_mut(), 0) };
    if need < 0 {
        return None;
    }
    let mut room = need as usize / ENTRY + 16;
    loop {
        // SAFETY: plain data the call fills.
        let mut buf: Vec<libc::proc_fdinfo> = vec![unsafe { std::mem::zeroed() }; room];
        let bytes = libc::c_int::try_from(room * ENTRY).ok()?;
        // SAFETY: `buf` holds `bytes` bytes; the call returns how many it wrote.
        let got = unsafe {
            libc::proc_pidinfo(me, libc::PROC_PIDLISTFDS, 0, buf.as_mut_ptr().cast(), bytes)
        };
        if got <= 0 {
            return None;
        }
        // A full buffer may have missed some: ask again, larger.
        if (got as usize) < room * ENTRY {
            buf.truncate(got as usize / ENTRY);
            return Some(buf.into_iter().map(|f| f.proc_fd).collect());
        }
        room *= 2;
    }
}
