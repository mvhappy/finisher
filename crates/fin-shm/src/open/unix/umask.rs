//! The process umask, for a public file's mode (plan 6E Decision 16).

/// `0644 & !umask`: the mode a public file lands with (Decision 16), the umask read once per
/// process. Linux reads it from `/proc/self/status`; elsewhere (or without `/proc`) it is read by
/// setting and restoring it under a lock, which a file created on another thread in between
/// could see (once).
pub(crate) fn public_mode() -> Option<u32> {
    static UMASK: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    Some(0o644 & !*UMASK.get_or_init(umask))
}

fn umask() -> u32 {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    if let Some(m) = std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find_map(|l| l.strip_prefix("Umask:"))
                .and_then(|v| u32::from_str_radix(v.trim(), 8).ok())
        })
    {
        return m;
    }
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _held = LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // SAFETY: `umask` cannot fail; the old mask is put back at once.
    let old = unsafe { libc::umask(0o077) };
    // SAFETY: as above.
    unsafe { libc::umask(old) };
    #[allow(clippy::unnecessary_cast, clippy::useless_conversion)]
    u32::from(old as u16)
}
